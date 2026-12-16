// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic channel-ID hashing, volume/pitch sanitization, and deferred [`AudioScriptCommand`]
//! packet definitions decoupled cleanly from hardware `rodio` audio sinks (`Rule 17.1`).

use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Computes deterministic non-zero FNV-1a 64-bit channel key for logical channel `name`.
///
/// Returns `0` for empty or whitespace-only names.
#[must_use]
pub const fn audio_channel_hash(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if start >= end {
        return 0;
    }
    let mut hash = FNV_OFFSET;
    let mut idx = start;
    while idx < end {
        hash ^= bytes[idx] as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
        idx += 1;
    }
    if hash == 0 { 1 } else { hash }
}

/// Validates and clamps channel gain (`[0.0, 4.0]`), rejecting NaN, Inf, or negative scalars.
#[must_use]
pub fn sanitize_audio_volume(volume: f32) -> Option<f32> {
    if !volume.is_finite() || volume < 0.0 {
        return None;
    }
    Some(volume.clamp(0.0, 4.0))
}

/// Validates and clamps playback pitch/speed (`[0.05, 8.0]`), rejecting NaN, Inf, or `<= 0.0`.
#[must_use]
pub fn sanitize_audio_pitch(pitch: f32) -> Option<f32> {
    if !pitch.is_finite() || pitch <= 0.0 {
        return None;
    }
    Some(pitch.clamp(0.05, 8.0))
}

/// Deferred audio channel command queued in strict FIFO order via [`ExtensionCommandQueue`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioScriptCommand {
    /// Starts or replaces playback on `channel_id` with resolved virtual `clip_sym`.
    PlayChannel {
        /// Deterministic non-zero channel key.
        channel_id: u64,
        /// Interned virtual asset path symbol for the audio clip.
        clip_sym: SymbolId,
        /// Clamped gain `[0.0, 4.0]`.
        volume: f32,
        /// Clamped playback rate `[0.05, 8.0]`.
        pitch: f32,
        /// Whether playback repeats until stopped or replaced.
        looping: bool,
    },
    /// Stops any active playback on `channel_id`.
    StopChannel {
        /// Deterministic non-zero channel key.
        channel_id: u64,
    },
    /// Modulates active gain on `channel_id` without restarting playback.
    SetChannelVolume {
        /// Deterministic non-zero channel key.
        channel_id: u64,
        /// Clamped gain `[0.0, 4.0]`.
        volume: f32,
    },
    /// Modulates active playback pitch/speed on `channel_id` without restarting playback.
    SetChannelPitch {
        /// Deterministic non-zero channel key.
        channel_id: u64,
        /// Clamped playback rate `[0.05, 8.0]`.
        pitch: f32,
    },
}

impl ExtensionCommand for AudioScriptCommand {
    fn remap_symbols(&mut self, resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {
        if let Self::PlayChannel { clip_sym, .. } = self {
            *clip_sym = resolve(*clip_sym);
        }
    }

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
