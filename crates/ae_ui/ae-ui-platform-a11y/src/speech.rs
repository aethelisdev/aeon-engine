// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native OS text-to-speech backend implementing [`UiTtsBackend`] via the `tts` crate on desktop
//! targets (enabled automatically on Windows/macOS and via `--features linux-speechd` on Linux),
//! degrading gracefully when unavailable or headless.

use ae_ui_core::{UiLiveAnnouncement, UiLiveRegionPoliteness, UiTtsBackend};

#[cfg(any(
    target_os = "windows",
    target_os = "macos",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        feature = "linux-speechd"
    )
))]
const HAS_NATIVE_TTS: bool = true;
#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        feature = "linux-speechd"
    )
)))]
const HAS_NATIVE_TTS: bool = false;

/// Desktop speech-synthesis driver wrapping `tts::Tts` with safe availability probing.
pub struct OsTtsBackend {
    #[cfg(any(
        target_os = "windows",
        target_os = "macos",
        all(
            unix,
            not(target_os = "macos"),
            not(target_os = "android"),
            feature = "linux-speechd"
        )
    ))]
    engine: Option<tts::Tts>,
    last_error: Option<String>,
}

impl Default for OsTtsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl OsTtsBackend {
    /// Probes the platform speech service without panicking if headless or unconfigured.
    #[must_use]
    pub fn new() -> Self {
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        ))]
        match tts::Tts::default() {
            Ok(engine) => Self {
                engine: Some(engine),
                last_error: None,
            },
            Err(err) => {
                log::debug!("OS TTS unavailable: {err}");
                Self {
                    engine: None,
                    last_error: Some(err.to_string()),
                }
            }
        }
        #[cfg(not(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        )))]
        Self {
            last_error: Some(
                "Native TTS inactive on this target (enable `linux-speechd` on Linux)".to_owned(),
            ),
        }
    }

    /// Returns `true` when an underlying OS speech synthesizer was initialized successfully.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        if !HAS_NATIVE_TTS {
            return false;
        }
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        ))]
        {
            self.engine.is_some()
        }
        #[cfg(not(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        )))]
        {
            false
        }
    }

    /// Returns the most recent initialization or synthesis error message, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

impl UiTtsBackend for OsTtsBackend {
    fn speak(&mut self, announcement: &UiLiveAnnouncement) -> bool {
        if announcement.politeness == UiLiveRegionPoliteness::Off
            || announcement.text.trim().is_empty()
        {
            return false;
        }
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        ))]
        if let Some(engine) = &mut self.engine {
            let interrupt = announcement.politeness == UiLiveRegionPoliteness::Assertive;
            return match engine.speak(&announcement.text, interrupt) {
                Ok(_) => true,
                Err(err) => {
                    self.last_error = Some(err.to_string());
                    log::debug!("OS TTS speak failed: {err}");
                    false
                }
            };
        }
        false
    }

    fn stop(&mut self) {
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        ))]
        if let Some(engine) = &mut self.engine
            && let Err(err) = engine.stop()
        {
            self.last_error = Some(err.to_string());
            log::debug!("OS TTS stop failed: {err}");
        }
    }

    fn is_speaking(&self) -> bool {
        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            all(
                unix,
                not(target_os = "macos"),
                not(target_os = "android"),
                feature = "linux-speechd"
            )
        ))]
        if let Some(engine) = &self.engine {
            return engine.is_speaking().unwrap_or(false);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_os_tts_ignores_empty_and_off_politeness_safely() {
        let mut backend = OsTtsBackend::new();
        let off = UiLiveAnnouncement {
            id: 1,
            politeness: UiLiveRegionPoliteness::Off,
            text: "ignored".to_owned(),
            interrupt: false,
        };
        let blank = UiLiveAnnouncement {
            id: 2,
            politeness: UiLiveRegionPoliteness::Assertive,
            text: "   ".to_owned(),
            interrupt: true,
        };
        assert!(!backend.speak(&off));
        assert!(!backend.speak(&blank));
        assert!(!backend.is_speaking());
        backend.stop();
        if !HAS_NATIVE_TTS {
            assert!(!backend.is_available());
        }
    }
}
