// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`ScriptHostContext`] extension methods for deterministic audio channel writes and reads.

use super::cache::{AudioReadCache, AudioWriteShadow, resolve_audio_channel_playing};
use super::types::{
    AudioScriptCommand, audio_channel_hash, sanitize_audio_pitch, sanitize_audio_volume,
};
use crate::host_bridge::write_context::ScriptHostContext;
use crate::symbols::SymbolId;

impl<'a> ScriptHostContext<'a> {
    /// Starts or replaces playback on hashed channel `channel_id` using interned `clip_sym`.
    pub fn audio_play_channel(
        &mut self,
        channel_id: u64,
        clip_sym: SymbolId,
        volume: f32,
        pitch: f32,
        looping: bool,
    ) -> bool {
        let Some(clean_vol) = sanitize_audio_volume(volume) else {
            return false;
        };
        let Some(clean_pitch) = sanitize_audio_pitch(pitch) else {
            return false;
        };
        if channel_id == 0 || clip_sym.is_invalid() {
            return false;
        }
        self.push_extension_command(AudioScriptCommand::PlayChannel {
            channel_id,
            clip_sym,
            volume: clean_vol,
            pitch: clean_pitch,
            looping,
        });
        true
    }

    /// Stops any active playback bound to hashed `channel_id`.
    pub fn audio_stop_channel(&mut self, channel_id: u64) {
        if channel_id != 0 {
            self.push_extension_command(AudioScriptCommand::StopChannel { channel_id });
        }
    }

    /// Modulates active gain on hashed `channel_id` without restarting playback.
    pub fn audio_set_channel_volume(&mut self, channel_id: u64, volume: f32) -> bool {
        let Some(clean_vol) = sanitize_audio_volume(volume) else {
            return false;
        };
        if channel_id == 0 {
            return false;
        }
        self.push_extension_command(AudioScriptCommand::SetChannelVolume {
            channel_id,
            volume: clean_vol,
        });
        true
    }

    /// Modulates active speed/pitch on hashed `channel_id` without restarting playback.
    pub fn audio_set_channel_pitch(&mut self, channel_id: u64, pitch: f32) -> bool {
        let Some(clean_pitch) = sanitize_audio_pitch(pitch) else {
            return false;
        };
        if channel_id == 0 {
            return false;
        }
        self.push_extension_command(AudioScriptCommand::SetChannelPitch {
            channel_id,
            pitch: clean_pitch,
        });
        true
    }

    /// Returns `true` when `channel_id` is playing honoring intra-tick `shadow`.
    #[must_use]
    pub fn audio_is_channel_playing(
        &self,
        channel_id: u64,
        shadow: Option<&AudioWriteShadow>,
    ) -> bool {
        resolve_audio_channel_playing(channel_id, self.extension::<AudioReadCache>(), shadow)
    }

    /// Convenience helper hashing `channel_name` deterministically (`0` for empty strings).
    #[must_use]
    pub fn audio_channel_id(channel_name: &str) -> u64 {
        audio_channel_hash(channel_name)
    }
}
