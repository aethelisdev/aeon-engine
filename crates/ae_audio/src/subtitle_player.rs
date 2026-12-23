// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Real-time playback clock and reusable cue buffer synchronizing [`SubtitleTrack`] captions
//! against [`AudioManager::update`](crate::AudioManager::update) frame delta time.

use crate::subtitles::{SubtitleCue, SubtitleTrack};

/// Stateful playback synchronizer driving active subtitle cues with zero per-frame heap
/// allocations once `active_buffer` capacity is warmed.
#[derive(Debug, Default, Clone)]
pub struct SubtitleSyncPlayer {
    track: Option<SubtitleTrack>,
    elapsed_sec: f32,
    paused: bool,
    active_indices: Vec<usize>,
}

impl SubtitleSyncPlayer {
    /// Creates an idle subtitle synchronizer with no loaded track.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            track: None,
            elapsed_sec: 0.0,
            paused: false,
            active_indices: Vec::new(),
        }
    }

    /// Loads `track`, resets playback clock to `0.0`, and refreshes active cues immediately.
    pub fn load_track(&mut self, track: SubtitleTrack) {
        self.track = Some(track);
        self.elapsed_sec = 0.0;
        self.paused = false;
        self.refresh_active_indices();
    }

    /// Unloads any active track and clears buffered active cue indices.
    pub fn clear(&mut self) {
        self.track = None;
        self.elapsed_sec = 0.0;
        self.paused = false;
        self.active_indices.clear();
    }

    /// Pauses or resumes subtitle clock progression (e.g. when audio is muted/disabled).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Returns `true` when subtitle clock progression is paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Seeks playback clock to `time_sec` (clamped non-negative; non-finite values ignored).
    pub fn seek(&mut self, time_sec: f32) {
        if !time_sec.is_finite() {
            return;
        }
        self.elapsed_sec = time_sec.max(0.0);
        self.refresh_active_indices();
    }

    /// Returns current subtitle playback position in seconds.
    #[must_use]
    pub const fn elapsed_sec(&self) -> f32 {
        self.elapsed_sec
    }

    /// Advances playback clock by `dt_sec` (when unpaused) and updates active cue indices in place.
    ///
    /// Ignores non-finite or non-positive `dt_sec` safely.
    pub fn step(&mut self, dt_sec: f32) -> usize {
        if !self.paused && dt_sec.is_finite() && dt_sec > 0.0 && self.track.is_some() {
            self.elapsed_sec += dt_sec;
            self.refresh_active_indices();
        }
        self.active_indices.len()
    }

    /// Iterates currently active [`SubtitleCue`] references in deterministic sort order.
    pub fn active_cues(&self) -> impl Iterator<Item = &SubtitleCue> {
        let cues = self
            .track
            .as_ref()
            .map(|t| t.cues.as_slice())
            .unwrap_or(&[]);
        self.active_indices.iter().filter_map(|&idx| cues.get(idx))
    }

    fn refresh_active_indices(&mut self) {
        self.active_indices.clear();
        let Some(track) = &self.track else {
            return;
        };
        let t = self.elapsed_sec;
        for (idx, cue) in track.cues.iter().enumerate() {
            if cue.start_sec > t {
                break;
            }
            if t < cue.end_sec {
                self.active_indices.push(idx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subtitle_sync_player_progression_pause_seek_and_nan_guard() {
        let mut track = SubtitleTrack::new("en-US");
        track
            .add_cue(SubtitleCue {
                id: 1,
                start_sec: 1.0,
                end_sec: 3.0,
                speaker: Some("Narrator".to_string()),
                text: "Hello world".to_string(),
                sound_tag: None,
            })
            .expect("add cue");

        let mut player = SubtitleSyncPlayer::new();
        player.load_track(track);
        assert_eq!(player.active_cues().count(), 0);

        assert_eq!(player.step(1.5), 1);
        assert_eq!(
            player.active_cues().next().map(|c| c.text.as_str()),
            Some("Hello world")
        );

        // Pause freezes clock progression.
        player.set_paused(true);
        assert_eq!(player.step(5.0), 1);
        assert!((player.elapsed_sec() - 1.5).abs() < 1e-5);

        // Negative cases: NaN/negative dt or seek are ignored safely.
        player.set_paused(false);
        assert_eq!(player.step(f32::NAN), 1);
        assert_eq!(player.step(-2.0), 1);
        player.seek(f32::NAN);
        assert!((player.elapsed_sec() - 1.5).abs() < 1e-5);

        player.seek(3.5);
        assert_eq!(player.active_cues().count(), 0);
        player.clear();
        assert_eq!(player.active_cues().count(), 0);
    }
}
