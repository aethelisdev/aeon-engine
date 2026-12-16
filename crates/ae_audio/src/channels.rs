// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic channel-keyed audio playback slots (`play_channel`, `stop_channel`, runtime
//! volume/pitch modulation, and live playback status) with silent headless validation support.

use ae_world::{COOKED_AUDIO_MAGIC, CookedAudio};
use std::collections::BTreeMap;
use std::io::Cursor;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Active playback slot bound to a deterministic channel ID.
pub(crate) struct AudioChannelSlot {
    pub(crate) sink: Option<rodio::Sink>,
    pub(crate) volume: f32,
    pub(crate) pitch: f32,
    pub(crate) looping: bool,
}

/// Computes deterministic non-zero FNV-1a 64-bit channel ID for logical channel name `name`.
///
/// Empty or whitespace-only names return `0` (invalid sentinel). Leading and trailing ASCII
/// whitespace is trimmed before hashing.
#[must_use]
pub const fn audio_channel_id(name: &str) -> u64 {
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

/// Sanitizes `(volume, pitch)` bounds, rejecting non-finite, negative volume, or non-positive pitch.
#[must_use]
pub(crate) fn sanitize_channel_params(volume: f32, pitch: f32) -> Option<(f32, f32)> {
    let v = sanitize_channel_volume(volume)?;
    let p = sanitize_channel_pitch(pitch)?;
    Some((v, p))
}

/// Sanitizes channel volume (`>= 0.0`, finite, clamped to `[0.0, 4.0]`).
#[must_use]
pub(crate) fn sanitize_channel_volume(volume: f32) -> Option<f32> {
    if !volume.is_finite() || volume < 0.0 {
        return None;
    }
    Some(volume.clamp(0.0, 4.0))
}

/// Sanitizes channel pitch/playback speed (`> 0.0`, finite, clamped to `[0.05, 8.0]`).
#[must_use]
pub(crate) fn sanitize_channel_pitch(pitch: f32) -> Option<f32> {
    if !pitch.is_finite() || pitch <= 0.0 {
        return None;
    }
    Some(pitch.clamp(0.05, 8.0))
}

/// Validates encoded audio payload headers (`CookedAudio` or WAV/OGG/MP3/FLAC) even in silent mode.
pub(crate) fn validate_audio_payload(bytes: &[u8]) -> Result<(), String> {
    if bytes.starts_with(&COOKED_AUDIO_MAGIC) {
        CookedAudio::decode(bytes)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        rodio::Decoder::new(Cursor::new(bytes.to_vec()))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

pub(crate) fn pause_all_channels(channels: &BTreeMap<u64, AudioChannelSlot>) {
    for slot in channels.values() {
        if let Some(sink) = &slot.sink {
            sink.pause();
        }
    }
}

pub(crate) fn sync_and_prune_channels(
    channels: &mut BTreeMap<u64, AudioChannelSlot>,
    master_volume: f32,
) {
    channels.retain(|_, slot| {
        let Some(sink) = &slot.sink else {
            return true;
        };
        if sink.empty() {
            sink.stop();
            return false;
        }
        if sink.is_paused() {
            sink.play();
        }
        sink.set_volume(slot.volume * master_volume);
        sink.set_speed(slot.pitch);
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AudioManager;
    use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};
    use std::sync::Arc;

    #[test]
    fn channel_id_hash_is_deterministic_trimmed_and_never_zero_for_non_empty() {
        assert_eq!(audio_channel_id(""), 0);
        assert_eq!(audio_channel_id("   \t\n "), 0);
        let a = audio_channel_id("bgm");
        let b = audio_channel_id("  bgm ");
        assert_ne!(a, 0);
        assert_eq!(a, b);
        assert_ne!(a, audio_channel_id("sfx_dash"));
    }

    #[test]
    fn channel_playback_modulation_stop_and_negative_validation_in_silent_mode() {
        let cooked = CookedAudio::from_samples_i16(22_050, 1, &[0, 250, -250, 500]);
        let cooked_bytes = cooked.encode().expect("encode cooked audio");
        let mut builder = PakBuilder::new();
        builder.add_asset(
            "Content/bgm/boss.cookaud",
            AssetKind::Audio,
            PakCodec::Raw,
            cooked_bytes,
        );
        builder.add_asset(
            "Content/sfx/corrupt.ogg",
            AssetKind::Audio,
            PakCodec::Raw,
            b"NOT_AN_AUDIO_FILE".to_vec(),
        );
        let vfs = Arc::new(
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("mount"),
        );

        let mut mgr = AudioManager::new_silent();
        mgr.set_vfs_provider(Some(vfs));

        let ch_bgm = audio_channel_id("bgm");
        assert!(!mgr.is_channel_playing(ch_bgm));
        assert!(mgr.play_channel(ch_bgm, "bgm/boss.cookaud", 0.75, 1.25, true));
        assert!(mgr.is_channel_playing(ch_bgm));
        assert_eq!(mgr.channel_params(ch_bgm), Some((0.75, 1.25, true)));

        let mut active = Vec::new();
        mgr.collect_active_channel_ids(&mut active);
        assert_eq!(active, vec![ch_bgm]);

        // Clamp upper bounds and reject invalid NaN / negative inputs cleanly.
        assert!(mgr.set_channel_volume(ch_bgm, 10.0));
        assert!(mgr.set_channel_pitch(ch_bgm, 0.01));
        assert_eq!(mgr.channel_params(ch_bgm), Some((4.0, 0.05, true)));
        assert!(!mgr.set_channel_volume(ch_bgm, -0.1));
        assert!(!mgr.set_channel_volume(ch_bgm, f32::NAN));
        assert!(!mgr.set_channel_pitch(ch_bgm, 0.0));
        assert!(!mgr.set_channel_pitch(ch_bgm, f32::INFINITY));

        // Negative cases for play_channel / stop_channel.
        assert!(!mgr.play_channel(0, "bgm/boss.cookaud", 1.0, 1.0, false));
        assert!(!mgr.play_channel(ch_bgm + 1, "  ", 1.0, 1.0, false));
        assert!(!mgr.play_channel(ch_bgm + 1, "bgm/missing.cookaud", 1.0, 1.0, false));
        assert!(!mgr.play_channel(ch_bgm + 1, "sfx/corrupt.ogg", 1.0, 1.0, false));
        assert!(!mgr.play_channel(ch_bgm + 1, "bgm/boss.cookaud", f32::NAN, 1.0, false));
        assert!(!mgr.play_channel(ch_bgm + 1, "bgm/boss.cookaud", 1.0, -1.0, false));
        assert!(!mgr.is_channel_playing(ch_bgm + 1));

        assert!(mgr.stop_channel(ch_bgm));
        assert!(!mgr.is_channel_playing(ch_bgm));
        assert!(!mgr.stop_channel(ch_bgm));
    }
}
