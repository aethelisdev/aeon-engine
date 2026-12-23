// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Prioritized Live Region announcement queue and platform-agnostic text-to-speech (`TTS`)
//! backend trait mirroring [`UiClipboard`](crate::UiClipboard) host-injection boundaries.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Maximum queued announcements retained in [`UiLiveRegionQueue`] before dropping oldest polite
/// messages to prevent unbounded memory growth during rapid UI updates.
pub const MAX_LIVE_ANNOUNCEMENTS: usize = 64;

/// Politeness level governing screen-reader / TTS interruption behavior for Live Regions.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash, Serialize, Deserialize,
)]
pub enum UiLiveRegionPoliteness {
    /// Announcements disabled for this region.
    Off,
    /// Queued and spoken after current output finishes.
    #[default]
    Polite,
    /// Interrupts current speech and drains ahead of queued `Polite` items.
    Assertive,
}

/// Single queued assistive announcement targeting screen readers or platform TTS backends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiLiveAnnouncement {
    /// Monotonic sequence identifier assigned by [`UiLiveRegionQueue`].
    pub id: u64,
    /// Interruption priority level.
    pub politeness: UiLiveRegionPoliteness,
    /// Plain-text spoken content.
    pub text: String,
    /// When `true`, requests host TTS backends to cancel active speech before speaking this item.
    pub interrupt: bool,
}

/// Deterministic bounded queue storing pending Live Region announcements.
///
/// `Assertive` announcements dequeue before `Polite` announcements while preserving FIFO order
/// within each priority tier.
#[derive(Debug, Clone, Default)]
pub struct UiLiveRegionQueue {
    next_id: u64,
    assertive: VecDeque<UiLiveAnnouncement>,
    polite: VecDeque<UiLiveAnnouncement>,
    last_text: Option<String>,
}

impl UiLiveRegionQueue {
    /// Creates an empty Live Region queue.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            assertive: VecDeque::new(),
            polite: VecDeque::new(),
            last_text: None,
        }
    }

    /// Enqueues a new announcement, returning `None` if `politeness == Off`, `text` is blank,
    /// or `dedup_consecutive` suppresses an identical back-to-back message.
    pub fn announce(
        &mut self,
        politeness: UiLiveRegionPoliteness,
        text: impl Into<String>,
        dedup_consecutive: bool,
    ) -> Option<u64> {
        if politeness == UiLiveRegionPoliteness::Off {
            return None;
        }
        let body = text.into();
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return None;
        }
        if dedup_consecutive && self.last_text.as_deref() == Some(trimmed) {
            return None;
        }
        self.last_text = Some(trimmed.to_string());

        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let item = UiLiveAnnouncement {
            id,
            politeness,
            text: trimmed.to_string(),
            interrupt: politeness == UiLiveRegionPoliteness::Assertive,
        };

        if self.len() >= MAX_LIVE_ANNOUNCEMENTS && self.polite.pop_front().is_none() {
            let _ = self.assertive.pop_front();
        }
        match politeness {
            UiLiveRegionPoliteness::Assertive => self.assertive.push_back(item),
            UiLiveRegionPoliteness::Polite => self.polite.push_back(item),
            UiLiveRegionPoliteness::Off => unreachable!(),
        }
        Some(id)
    }

    /// Removes and returns the next highest-priority announcement (`Assertive` before `Polite`).
    pub fn pop_next(&mut self) -> Option<UiLiveAnnouncement> {
        self.assertive
            .pop_front()
            .or_else(|| self.polite.pop_front())
    }

    /// Flushes all pending announcements through `backend`, stopping active speech when an
    /// `Assertive` announcement requests interruption.
    ///
    /// Returns the number of announcements accepted by `backend`.
    pub fn flush_to_tts(&mut self, backend: &mut dyn UiTtsBackend) -> usize {
        let mut spoken = 0usize;
        while let Some(item) = self.pop_next() {
            if item.interrupt {
                backend.stop();
            }
            if backend.speak(&item) {
                spoken += 1;
            }
        }
        spoken
    }

    /// Clears all pending announcements and resets consecutive duplicate suppression.
    pub fn clear(&mut self) {
        self.assertive.clear();
        self.polite.clear();
        self.last_text = None;
    }

    /// Returns total number of queued announcements across both priority tiers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.assertive.len() + self.polite.len()
    }

    /// Returns `true` when zero announcements are queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.assertive.is_empty() && self.polite.is_empty()
    }
}

/// Platform-agnostic text-to-speech (`TTS`) sink injected by runtime or editor hosts.
pub trait UiTtsBackend {
    /// Queues or speaks `announcement`, returning `true` if accepted by the backend.
    fn speak(&mut self, announcement: &UiLiveAnnouncement) -> bool;
    /// Cancels any currently playing speech output immediately.
    fn stop(&mut self);
    /// Returns `true` while speech synthesis playback is active.
    fn is_speaking(&self) -> bool;
}

/// No-op TTS backend used when platform speech synthesis is unavailable or disabled.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullTtsBackend;

impl UiTtsBackend for NullTtsBackend {
    fn speak(&mut self, _announcement: &UiLiveAnnouncement) -> bool {
        false
    }

    fn stop(&mut self) {}

    fn is_speaking(&self) -> bool {
        false
    }
}

/// Headless recording TTS backend for deterministic unit and integration verification.
#[derive(Debug, Default, Clone)]
pub struct RecordingTtsBackend {
    /// Ordered announcements accepted via [`UiTtsBackend::speak`].
    pub spoken: Vec<UiLiveAnnouncement>,
    /// Number of [`UiTtsBackend::stop`] calls observed.
    pub stop_count: usize,
    speaking: bool,
}

impl UiTtsBackend for RecordingTtsBackend {
    fn speak(&mut self, announcement: &UiLiveAnnouncement) -> bool {
        self.speaking = true;
        self.spoken.push(announcement.clone());
        true
    }

    fn stop(&mut self) {
        self.speaking = false;
        self.stop_count = self.stop_count.saturating_add(1);
    }

    fn is_speaking(&self) -> bool {
        self.speaking
    }
}
