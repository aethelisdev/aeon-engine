// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining audio channel read cache and per-lane write-through shadow overlay.

use super::types::AudioScriptCommand;
use crate::host_bridge::sorted_table::{sorted_get, sorted_upsert};

/// Lock-free `Sync` cache of active audio channel IDs stored in [`crate::ExtensionReadRegistry`].
///
/// Backed by a capacity-retaining sorted `Vec<u64>` (`0` steady-state heap allocations per tick).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AudioReadCache {
    active_channels: Vec<u64>,
}

impl AudioReadCache {
    /// Creates an empty capacity-reusing audio channel cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears cached active channel IDs while preserving `Vec` capacity.
    pub fn clear(&mut self) {
        self.active_channels.clear();
    }

    /// Replaces active channel IDs directly from a pre-sorted `channel_ids` slice (`0` reallocs).
    pub fn replace_sorted(&mut self, channel_ids: &[u64]) {
        self.active_channels.clear();
        self.active_channels.extend_from_slice(channel_ids);
        self.active_channels.sort_unstable();
        self.active_channels.dedup();
    }

    /// Inserts a single active channel ID while keeping sorted order.
    pub fn insert_active(&mut self, channel_id: u64) {
        if channel_id != 0
            && let Err(idx) = self.active_channels.binary_search(&channel_id)
        {
            self.active_channels.insert(idx, channel_id);
        }
    }

    /// Returns `true` when `channel_id` is present in the frame-start active snapshot.
    #[must_use]
    pub fn is_channel_playing(&self, channel_id: u64) -> bool {
        channel_id != 0 && self.active_channels.binary_search(&channel_id).is_ok()
    }
}

/// Capacity-retaining per-lane intra-tick write-through shadow for active channel state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AudioWriteShadow {
    playing_overrides: Vec<(u64, bool)>,
}

impl AudioWriteShadow {
    /// Clears all per-tick overrides while preserving `Vec` capacity.
    pub fn clear(&mut self) {
        self.playing_overrides.clear();
    }

    /// Returns `true` when zero channel play/stop writes occurred in the active frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.playing_overrides.is_empty()
    }

    /// Records intra-tick state overrides implied by `cmd`.
    pub fn record_command(&mut self, cmd: &AudioScriptCommand) {
        match *cmd {
            AudioScriptCommand::PlayChannel { channel_id, .. } if channel_id != 0 => {
                sorted_upsert(&mut self.playing_overrides, channel_id, true);
            }
            AudioScriptCommand::StopChannel { channel_id } if channel_id != 0 => {
                sorted_upsert(&mut self.playing_overrides, channel_id, false);
            }
            AudioScriptCommand::PlayChannel { .. }
            | AudioScriptCommand::StopChannel { .. }
            | AudioScriptCommand::SetChannelVolume { .. }
            | AudioScriptCommand::SetChannelPitch { .. } => {}
        }
    }

    /// Returns intra-tick play (`Some(true)`) or stop (`Some(false)`) override for `channel_id`.
    #[must_use]
    pub fn override_playing(&self, channel_id: u64) -> Option<bool> {
        sorted_get(&self.playing_overrides, &channel_id)
    }
}

/// Resolves whether `channel_id` is currently active honoring intra-tick `shadow` over `cache`.
#[must_use]
pub fn resolve_audio_channel_playing(
    channel_id: u64,
    cache: Option<&AudioReadCache>,
    shadow: Option<&AudioWriteShadow>,
) -> bool {
    if channel_id == 0 {
        return false;
    }
    if let Some(ov) = shadow.and_then(|s| s.override_playing(channel_id)) {
        return ov;
    }
    cache.is_some_and(|c| c.is_channel_playing(channel_id))
}
