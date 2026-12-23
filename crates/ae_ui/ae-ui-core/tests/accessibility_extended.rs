// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Verification tests for Live Region announcement prioritization, TTS backend flushing,
//! heading/dyslexia typography profiles, and Switch-Access scanning behavior.

use ae_ui_core::{
    MAX_LIVE_ANNOUNCEMENTS, NullTtsBackend, RecordingTtsBackend, UiDyslexiaFontProfile,
    UiHeadingLevel, UiLiveRegionPoliteness, UiLiveRegionQueue, UiSwitchScanMode, UiSwitchScanner,
    UiTtsBackend,
};

#[test]
fn live_region_queue_prioritizes_assertive_deduplicates_and_interrupts_tts() {
    let mut queue = UiLiveRegionQueue::new();
    assert!(
        queue
            .announce(UiLiveRegionPoliteness::Off, "Ignored", false)
            .is_none()
    );
    assert!(
        queue
            .announce(UiLiveRegionPoliteness::Polite, "   ", false)
            .is_none()
    );

    let id1 = queue
        .announce(UiLiveRegionPoliteness::Polite, "Saved", true)
        .expect("polite 1");
    assert!(
        queue
            .announce(UiLiveRegionPoliteness::Polite, "Saved", true)
            .is_none()
    );
    let id2 = queue
        .announce(UiLiveRegionPoliteness::Assertive, "Low battery", true)
        .expect("assertive");
    assert!(id2 > id1);

    let mut recorder = RecordingTtsBackend::default();
    let spoken = queue.flush_to_tts(&mut recorder);
    assert_eq!(spoken, 2);
    assert_eq!(recorder.stop_count, 1);
    assert_eq!(recorder.spoken[0].text, "Low battery");
    assert!(recorder.spoken[0].interrupt);
    assert_eq!(recorder.spoken[1].text, "Saved");
    assert!(!recorder.spoken[1].interrupt);
    assert!(queue.is_empty());

    // Bounded capacity drops oldest polite item first when full.
    for i in 0..(MAX_LIVE_ANNOUNCEMENTS + 5) {
        let _ = queue.announce(UiLiveRegionPoliteness::Polite, format!("msg {i}"), false);
    }
    assert_eq!(queue.len(), MAX_LIVE_ANNOUNCEMENTS);

    let mut noop = NullTtsBackend;
    assert_eq!(queue.flush_to_tts(&mut noop), 0);
    assert!(!noop.is_speaking());
}

#[test]
fn switch_scanner_handles_auto_timer_manual_step_wrap_and_target_updates() {
    let mut scanner = UiSwitchScanner::new(UiSwitchScanMode::AutoTimer { interval_sec: 1.0 });
    assert_eq!(scanner.step_next(), None);
    assert_eq!(scanner.advance_time(5.0), None);

    scanner.set_targets(vec![10, 20, 30]);
    assert_eq!(scanner.current_target(), Some(10));
    assert_eq!(scanner.advance_time(0.4), None);
    assert_eq!(scanner.advance_time(f32::NAN), None);
    assert_eq!(scanner.advance_time(0.7), Some(20));

    // Reordering targets preserves currently highlighted ID (20).
    scanner.set_targets(vec![5, 20, 40]);
    assert_eq!(scanner.current_target(), Some(20));
    assert_eq!(scanner.step_next(), Some(40));
    assert_eq!(scanner.step_next(), Some(5));
    assert_eq!(scanner.step_prev(), Some(40));
    assert_eq!(scanner.activate_current(), Some(40));

    // Manual mode ignores elapsed time.
    scanner.mode = UiSwitchScanMode::ManualStep;
    assert_eq!(scanner.advance_time(10.0), None);
    assert_eq!(scanner.target_count(), 3);

    scanner.set_targets(Vec::new());
    assert_eq!(scanner.current_target(), None);
}

#[test]
fn heading_levels_and_dyslexia_profile_sanitize_bounds() {
    assert_eq!(UiHeadingLevel::H1.level(), 1);
    assert_eq!(UiHeadingLevel::H6.level(), 6);
    assert!(UiHeadingLevel::H1 < UiHeadingLevel::H4);

    let sanitized = UiDyslexiaFontProfile {
        enabled: true,
        letter_spacing_em: f32::NAN,
        word_spacing_em: 5.0,
        line_height_multiplier: 0.2,
        preferred_font_id: Some(42),
    }
    .sanitized();
    assert_eq!(sanitized.letter_spacing_em, 0.0);
    assert_eq!(sanitized.word_spacing_em, 1.0);
    assert_eq!(sanitized.line_height_multiplier, 1.0);
    assert_eq!(sanitized.preferred_font_id, Some(42));
}
