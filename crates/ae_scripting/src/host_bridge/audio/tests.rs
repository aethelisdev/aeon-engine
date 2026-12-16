// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::cache::{AudioReadCache, AudioWriteShadow, resolve_audio_channel_playing};
use super::types::{
    AudioScriptCommand, audio_channel_hash, sanitize_audio_pitch, sanitize_audio_volume,
};

#[test]
fn audio_channel_shadow_and_sanitization_behave_deterministically() {
    let ch = audio_channel_hash("bgm");
    assert_ne!(ch, 0);
    assert_eq!(ch, audio_channel_hash("  bgm "));
    assert_eq!(audio_channel_hash("  "), 0);

    assert_eq!(sanitize_audio_volume(2.5), Some(2.5));
    assert_eq!(sanitize_audio_volume(9.0), Some(4.0));
    assert_eq!(sanitize_audio_volume(-0.1), None);
    assert_eq!(sanitize_audio_volume(f32::NAN), None);

    assert_eq!(sanitize_audio_pitch(0.01), Some(0.05));
    assert_eq!(sanitize_audio_pitch(12.0), Some(8.0));
    assert_eq!(sanitize_audio_pitch(0.0), None);
    assert_eq!(sanitize_audio_pitch(f32::INFINITY), None);

    let mut cache = AudioReadCache::new();
    cache.replace_sorted(&[ch]);
    let mut shadow = AudioWriteShadow::default();
    assert!(resolve_audio_channel_playing(
        ch,
        Some(&cache),
        Some(&shadow)
    ));

    shadow.record_command(&AudioScriptCommand::StopChannel { channel_id: ch });
    assert!(!resolve_audio_channel_playing(
        ch,
        Some(&cache),
        Some(&shadow)
    ));

    let sfx = audio_channel_hash("sfx_jump");
    shadow.record_command(&AudioScriptCommand::PlayChannel {
        channel_id: sfx,
        clip_sym: crate::symbols::SymbolId(1),
        volume: 1.0,
        pitch: 1.0,
        looping: false,
    });
    assert!(resolve_audio_channel_playing(
        sfx,
        Some(&cache),
        Some(&shadow)
    ));

    shadow.clear();
    assert!(shadow.is_empty());
    assert!(!resolve_audio_channel_playing(
        sfx,
        Some(&cache),
        Some(&shadow)
    ));
}
