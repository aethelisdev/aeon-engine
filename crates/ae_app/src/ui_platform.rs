// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-layer platform adapter bridging `ae_ui_core` abstract [`UiClipboard`] and
//! [`UiFeedbackQueue`] to native desktop `arboard = "3.7"` pasteboard (on non-Android builds) and
//! `ae_audio::AudioManager` one-shot playback (`U3.2b`).

#[cfg(feature = "audio")]
use ae_audio::AudioManager;
use ae_plugin_api::AssetGuid;
use ae_ui_core::{MemoryClipboard, UiClipboard, UiFeedbackEvent, UiFeedbackQueue};
#[cfg(all(feature = "ui-clipboard-os", not(target_os = "android")))]
use arboard::Clipboard;
use std::collections::BTreeMap;
use std::sync::Mutex;

const MAX_RETAINED_HAPTICS: usize = 16;

#[cfg(all(feature = "ui-clipboard-os", not(target_os = "android")))]
type NativeClipboardHandle = Option<Clipboard>;

#[cfg(not(all(feature = "ui-clipboard-os", not(target_os = "android"))))]
type NativeClipboardHandle = Option<()>;

fn open_native_clipboard() -> NativeClipboardHandle {
    #[cfg(all(feature = "ui-clipboard-os", not(target_os = "android")))]
    {
        Clipboard::new().ok()
    }
    #[cfg(not(all(feature = "ui-clipboard-os", not(target_os = "android"))))]
    {
        None
    }
}

/// Host [`UiClipboard`] implementation wrapping `arboard = "3.7"` on native desktops and
/// degrading safely to an in-memory [`MemoryClipboard`] on headless CI or Android targets.
pub struct HostUiClipboard {
    native: Mutex<NativeClipboardHandle>,
    fallback: MemoryClipboard,
}

impl Default for HostUiClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl HostUiClipboard {
    /// Initializes a host clipboard attempting native OS pasteboard connection first.
    #[must_use]
    pub fn new() -> Self {
        Self {
            native: Mutex::new(open_native_clipboard()),
            fallback: MemoryClipboard::default(),
        }
    }

    /// Initializes a deterministic in-memory clipboard bypassing OS display servers (for tests).
    #[must_use]
    pub fn new_headless() -> Self {
        Self {
            native: Mutex::new(None),
            fallback: MemoryClipboard::default(),
        }
    }

    /// Returns `true` when native `arboard` clipboard initialization succeeded.
    #[must_use]
    pub fn is_native_available(&self) -> bool {
        self.native.lock().is_ok_and(|guard| guard.is_some())
    }
}

impl UiClipboard for HostUiClipboard {
    fn get_text(&mut self) -> Option<String> {
        #[cfg(all(feature = "ui-clipboard-os", not(target_os = "android")))]
        if let Ok(mut guard) = self.native.lock()
            && let Some(clip) = guard.as_mut()
            && let Ok(text) = clip.get_text()
        {
            return Some(text);
        }
        self.fallback.get_text()
    }

    fn set_text(&mut self, text: &str) -> bool {
        #[cfg(all(feature = "ui-clipboard-os", not(target_os = "android")))]
        let wrote_native = self
            .native
            .lock()
            .ok()
            .and_then(|mut guard| guard.as_mut().map(|c| c.set_text(text.to_string()).is_ok()))
            .unwrap_or(false);
        #[cfg(not(all(feature = "ui-clipboard-os", not(target_os = "android"))))]
        let wrote_native = false;
        let wrote_fallback = self.fallback.set_text(text);
        wrote_native || wrote_fallback
    }
}

/// Recorded haptic vibration request forwarded by [`UiHostFeedbackDispatcher`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiHapticRecord {
    /// Target local player controller slot.
    pub player_index: u8,
    /// Normalized rumble intensity `[0.0, 1.0]`.
    pub intensity: f32,
    /// Vibration pulse length in milliseconds.
    pub duration_ms: u32,
}

/// Bridges drained [`UiFeedbackQueue`] events into engine audio playback and retained haptic logs.
#[derive(Debug, Clone, Default)]
pub struct UiHostFeedbackDispatcher {
    /// Maps logical UI cue names (e.g. `"ui.drag.drop"`) to engine audio clip asset paths.
    pub cue_paths: BTreeMap<String, String>,
    /// Maps [`AssetGuid`] overrides directly to engine audio clip asset paths.
    pub asset_guid_paths: BTreeMap<AssetGuid, String>,
    /// Bounded recent haptic pulses pending/observed by platform controller rumble drivers.
    recent_haptics: Vec<UiHapticRecord>,
    /// Total audio cues resolved and forwarded since initialization.
    pub dispatched_sound_count: u64,
}

impl UiHostFeedbackDispatcher {
    /// Creates an empty feedback dispatcher.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an audio clip `path` for logical UI sound `cue`.
    pub fn register_cue_path(&mut self, cue: impl Into<String>, path: impl Into<String>) {
        self.cue_paths.insert(cue.into(), path.into());
    }

    /// Returns bounded recent haptic records ready for platform controller rumble drivers.
    #[must_use]
    pub fn recent_haptics(&self) -> &[UiHapticRecord] {
        &self.recent_haptics
    }

    /// Clears drained haptic history without shrinking capacity.
    pub fn clear_haptics(&mut self) {
        self.recent_haptics.clear();
    }

    /// Drains `queue` and routes every `PlaySound` / `HapticPulse` event cleanly to engine systems.
    ///
    /// Returns number of drained feedback events.
    pub fn drain_feedback(
        &mut self,
        queue: &mut UiFeedbackQueue,
        #[cfg(feature = "audio")] mut audio: Option<&mut AudioManager>,
    ) -> usize {
        let mut count = 0_usize;
        for event in queue.drain() {
            count += 1;
            match event {
                UiFeedbackEvent::PlaySound {
                    asset_guid,
                    cue,
                    volume,
                } => {
                    let clean_vol = if volume.is_finite() {
                        volume.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let clip_path = asset_guid
                        .and_then(|g| self.asset_guid_paths.get(&g))
                        .or_else(|| self.cue_paths.get(&cue));
                    if let Some(path) = clip_path {
                        self.dispatched_sound_count = self.dispatched_sound_count.saturating_add(1);
                        #[cfg(feature = "audio")]
                        if let Some(mgr) = audio.as_deref_mut() {
                            let _ = mgr.play_one_shot(path, clean_vol, 1.0);
                        }
                        #[cfg(not(feature = "audio"))]
                        let _ = (path, clean_vol);
                    }
                }
                UiFeedbackEvent::HapticPulse {
                    player_index,
                    intensity,
                    duration_ms,
                } => {
                    let clean_intensity = if intensity.is_finite() {
                        intensity.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    if self.recent_haptics.len() >= MAX_RETAINED_HAPTICS {
                        self.recent_haptics.remove(0);
                    }
                    self.recent_haptics.push(UiHapticRecord {
                        player_index,
                        intensity: clean_intensity,
                        duration_ms,
                    });
                }
            }
        }
        count
    }
}

/// Cohesive bundle owning injected host clipboard (`arboard` on desktop, memory fallback on
/// Android/CI), queued UI feedback events, and the audio/haptic dispatcher (`U3.2b`).
#[derive(Default)]
pub struct UiPlatformServices {
    /// OS pasteboard / fallback clipboard injected into `ae_ui_core::UiTextEditState`.
    pub clipboard: HostUiClipboard,
    /// FIFO queue receiving audio and haptic feedback cues emitted by UI systems.
    pub feedback_queue: UiFeedbackQueue,
    /// Dispatcher bridging [`Self::feedback_queue`] to engine audio playback and controller rumble.
    pub feedback_dispatcher: UiHostFeedbackDispatcher,
}

impl UiPlatformServices {
    /// Initializes host clipboard (`arboard` on desktop) and empty feedback queues.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Initializes headless-safe services without opening an OS clipboard connection.
    #[must_use]
    pub fn new_headless() -> Self {
        Self {
            clipboard: HostUiClipboard::new_headless(),
            feedback_queue: UiFeedbackQueue::new(),
            feedback_dispatcher: UiHostFeedbackDispatcher::new(),
        }
    }

    /// Flushes all pending UI feedback events into engine audio/haptic channels.
    pub fn flush(&mut self, #[cfg(feature = "audio")] audio: &mut AudioManager) -> usize {
        #[cfg(feature = "audio")]
        {
            self.feedback_dispatcher
                .drain_feedback(&mut self.feedback_queue, Some(audio))
        }
        #[cfg(not(feature = "audio"))]
        {
            self.feedback_dispatcher
                .drain_feedback(&mut self.feedback_queue)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_ui_clipboard_headless_fallback_and_feedback_dispatcher_safety() {
        let mut clipboard = HostUiClipboard::new_headless();
        assert!(!clipboard.is_native_available());
        assert_eq!(clipboard.get_text(), None);
        assert!(clipboard.set_text("hello host"));
        assert_eq!(clipboard.get_text().as_deref(), Some("hello host"));

        let mut queue = UiFeedbackQueue::new();
        queue.push(UiFeedbackEvent::PlaySound {
            asset_guid: None,
            cue: "ui.drag.drop".to_string(),
            volume: 0.75,
        });
        queue.push(UiFeedbackEvent::HapticPulse {
            player_index: 1,
            intensity: f32::NAN,
            duration_ms: 40,
        });

        let mut dispatcher = UiHostFeedbackDispatcher::new();
        dispatcher.register_cue_path("ui.drag.drop", "Audio/missing_test_clip.wav");

        #[cfg(feature = "audio")]
        let mut silent_audio = AudioManager::new_silent();
        #[cfg(feature = "audio")]
        let processed = dispatcher.drain_feedback(&mut queue, Some(&mut silent_audio));
        #[cfg(not(feature = "audio"))]
        let processed = dispatcher.drain_feedback(&mut queue);

        assert_eq!(processed, 2);
        assert_eq!(dispatcher.dispatched_sound_count, 1);
        assert_eq!(dispatcher.recent_haptics().len(), 1);
        assert_eq!(dispatcher.recent_haptics()[0].intensity, 0.0);
        assert_eq!(dispatcher.recent_haptics()[0].player_index, 1);
    }
}
