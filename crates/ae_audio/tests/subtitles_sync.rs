// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Verification tests for `SubtitleTrack` time-sync lookup, overlap ordering, zero-allocation
//! buffer reuse, and SubRip (`.srt`) round-trip parsing.

use ae_audio::{SubtitleCue, SubtitleTrack};

#[test]
fn subtitle_track_syncs_overlapping_cues_and_rejects_invalid_timings() {
    let mut track = SubtitleTrack::new("en-US");
    track
        .add_cue(SubtitleCue {
            id: 2,
            start_sec: 1.5,
            end_sec: 4.0,
            speaker: Some("Guide".to_string()),
            text: "Watch out!".to_string(),
            sound_tag: None,
        })
        .expect("cue 2");
    track
        .add_cue(SubtitleCue {
            id: 1,
            start_sec: 0.5,
            end_sec: 2.0,
            speaker: None,
            text: "[door slams]".to_string(),
            sound_tag: Some("door_slam".to_string()),
        })
        .expect("cue 1");

    // Sorted order ensured regardless of insertion order.
    assert_eq!(track.cues[0].id, 1);
    assert_eq!(track.cues[1].id, 2);

    let mut active = Vec::new();
    track.active_cues_into(0.2, &mut active);
    assert!(active.is_empty());

    track.active_cues_into(1.75, &mut active);
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].id, 1);
    assert_eq!(active[1].id, 2);

    assert!(track.active_cues_at(4.0).is_empty());
    assert!(track.active_cues_at(-1.0).is_empty());
    assert!(track.active_cues_at(f32::NAN).is_empty());

    // Invalid cues rejected.
    assert!(
        track
            .add_cue(SubtitleCue {
                id: 3,
                start_sec: 2.0,
                end_sec: 1.0,
                speaker: None,
                text: "Backwards".to_string(),
                sound_tag: None,
            })
            .is_err()
    );
    assert!(
        track
            .add_cue(SubtitleCue {
                id: 4,
                start_sec: 0.0,
                end_sec: 1.0,
                speaker: None,
                text: "   ".to_string(),
                sound_tag: None,
            })
            .is_err()
    );
}

#[test]
fn subtitle_track_srt_round_trip_and_malformed_rejection() {
    let mut track = SubtitleTrack::new("tr-TR");
    track
        .add_cue(SubtitleCue {
            id: 1,
            start_sec: 1.25,
            end_sec: 3.5,
            speaker: Some("Kaptan".to_string()),
            text: "Hazır olun!".to_string(),
            sound_tag: None,
        })
        .expect("cue 1");
    track
        .add_cue(SubtitleCue {
            id: 2,
            start_sec: 61.005,
            end_sec: 64.0,
            speaker: None,
            text: "İkinci satır\nDevamı".to_string(),
            sound_tag: None,
        })
        .expect("cue 2");

    let srt = track.to_srt();
    assert!(srt.contains("00:00:01,250 --> 00:00:03,500"));
    assert!(srt.contains("00:01:01,005 --> 00:01:04,000"));

    let parsed = SubtitleTrack::from_srt("tr-TR", &srt.replace('\n', "\r\n")).expect("parse srt");
    assert_eq!(parsed.cues.len(), 2);
    assert_eq!(parsed.cues[0].text, "Kaptan: Hazır olun!");
    assert_eq!(parsed.cues[1].text, "İkinci satır\nDevamı");
    assert!((parsed.cues[1].start_sec - 61.005).abs() < 1e-3);

    assert!(SubtitleTrack::from_srt("en", "1\n00:00:01.000 --> 00:00:02,000\nBad").is_err());
    assert!(SubtitleTrack::from_srt("en", "1\n00:75:00,000 --> 00:76:00,000\nBad").is_err());
    assert!(SubtitleTrack::from_srt("en", "1\n00:00:01,000 --> 00:00:02,000").is_err());
}
