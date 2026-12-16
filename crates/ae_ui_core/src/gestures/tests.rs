// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    MultiTouchGestureRecognizer, UiGestureConfig, UiGestureEvent, UiTouchPhase,
    UiTouchPointerSample,
};
use crate::navigation::UiNavDirection;

#[test]
fn exit_gate_multi_touch_pinch_swipe_long_press_and_tap_recognition() {
    let mut rec = MultiTouchGestureRecognizer::new(UiGestureConfig::default());
    let mut events = Vec::new();

    // 1. Two-finger pinch zoom (2x scale) suppresses stray single-finger Tap/Swipe upon lift.
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 10,
            phase: UiTouchPhase::Down,
            pos: [100.0, 200.0],
        },
        &mut events,
    );
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 20,
            phase: UiTouchPhase::Down,
            pos: [200.0, 200.0],
        },
        &mut events,
    );
    assert_eq!(rec.active_count(), 2);

    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 20,
            phase: UiTouchPhase::Move,
            pos: [300.0, 200.0],
        },
        &mut events,
    );
    assert!(matches!(
        events.first(),
        Some(UiGestureEvent::PinchStart {
            pointer_ids: [10, 20],
            initial_span_px,
            ..
        }) if (*initial_span_px - 100.0).abs() < 1e-4
    ));
    assert!(matches!(
        events.get(1),
        Some(UiGestureEvent::PinchUpdate {
            scale_factor,
            ..
        }) if (*scale_factor - 2.0).abs() < 1e-4
    ));

    events.clear();
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 10,
            phase: UiTouchPhase::Up,
            pos: [100.0, 200.0],
        },
        &mut events,
    );
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 20,
            phase: UiTouchPhase::Up,
            pos: [300.0, 200.0],
        },
        &mut events,
    );
    assert!(matches!(
        events.as_slice(),
        [UiGestureEvent::PinchEnd {
            pointer_ids: [10, 20],
            final_scale_factor,
            ..
        }] if (*final_scale_factor - 2.0).abs() < 1e-4
    ));

    // 2. Fast Swipe Left on pointer_id = 33.
    events.clear();
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 33,
            phase: UiTouchPhase::Down,
            pos: [300.0, 150.0],
        },
        &mut events,
    );
    rec.advance_time(0.15, &mut events);
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 33,
            phase: UiTouchPhase::Move,
            pos: [140.0, 155.0],
        },
        &mut events,
    );
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 33,
            phase: UiTouchPhase::Up,
            pos: [140.0, 155.0],
        },
        &mut events,
    );
    assert!(matches!(
        events.as_slice(),
        [UiGestureEvent::Swipe {
            pointer_id: 33,
            direction: UiNavDirection::Left,
            ..
        }]
    ));

    // 3. LongPress vs quick Tap, plus NaN coordinate rejection.
    events.clear();
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 44,
            phase: UiTouchPhase::Down,
            pos: [50.0, 50.0],
        },
        &mut events,
    );
    rec.advance_time(0.6, &mut events);
    assert!(matches!(
        events.as_slice(),
        [UiGestureEvent::LongPress { pointer_id: 44, .. }]
    ));
    // Releasing after LongPress does not double-emit Tap.
    events.clear();
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 44,
            phase: UiTouchPhase::Up,
            pos: [50.0, 50.0],
        },
        &mut events,
    );
    assert!(events.is_empty());

    // Negative test: NaN coordinates and Cancel emit zero gestures and clean state.
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 55,
            phase: UiTouchPhase::Down,
            pos: [f32::NAN, 10.0],
        },
        &mut events,
    );
    assert_eq!(rec.active_count(), 0);

    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 56,
            phase: UiTouchPhase::Down,
            pos: [80.0, 80.0],
        },
        &mut events,
    );
    rec.process_pointer(
        UiTouchPointerSample {
            pointer_id: 56,
            phase: UiTouchPhase::Cancel,
            pos: [80.0, 80.0],
        },
        &mut events,
    );
    assert_eq!(rec.active_count(), 0);
    assert!(events.is_empty());
}
