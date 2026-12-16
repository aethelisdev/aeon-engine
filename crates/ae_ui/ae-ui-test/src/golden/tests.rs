// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    CURRENT_GOLDEN_SNAPSHOT_VERSION, CURRENT_INPUT_RECORDING_VERSION, InputReplay,
    LayoutTreeSnapshot, UiGoldenError, UiGoldenMismatchKind, UiGoldenSnapshot, UiInputRecorder,
    UiInputRecording, UiRecordedInputKind, UiReplayError, compare_golden_snapshots,
};
use crate::test_driver::UiTestDriver;
use ae_ecs::Entity;
use ae_plugin_api::{
    EntityGuid, Parent, UiAnchor, UiButton, UiCanvas, UiCheckbox, UiElement, UiLayoutDirection,
    UiLayoutGroup, UiLayoutType, UiPanel, UiProgressBar, UiSlider, UiText,
};
use ae_ui_core::layout_solver::SafeAreaInsets;
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_reactive::draw_stream::{
    ResolvedUiDrawItem, UiDrawStreamContext, build_resolved_draw_stream,
};

const GUID_ROW: EntityGuid = EntityGuid(1001);
const GUID_BUTTON: EntityGuid = EntityGuid(1002);
const GUID_CHECKBOX: EntityGuid = EntityGuid(1003);
const GUID_SLIDER: EntityGuid = EntityGuid(1004);
const GUID_PROGRESS: EntityGuid = EntityGuid(1005);
const GUID_STATUS_TEXT: EntityGuid = EntityGuid(1006);

fn build_interactive_hud_scene(driver: &mut UiTestDriver) -> Entity {
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let row = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [500.0, 240.0])
        },
    );
    let _ = driver.world_mut().insert(
        row,
        (
            GUID_ROW,
            UiPanel::default(),
            UiLayoutGroup {
                layout_type: UiLayoutType::Vertical,
                spacing: 8.0,
                padding: [12.0, 12.0, 12.0, 12.0],
            },
        ),
    );

    let button = driver.spawn_element(
        row,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 36.0]),
    );
    let _ = driver
        .world_mut()
        .insert(button, (GUID_BUTTON, UiButton::new("Confirm")));

    let checkbox = driver.spawn_element(
        row,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [180.0, 28.0]),
    );
    let _ = driver.world_mut().insert(
        checkbox,
        (
            GUID_CHECKBOX,
            UiCheckbox {
                is_checked: false,
                label: "Auto Sync".to_string(),
                ..Default::default()
            },
        ),
    );

    let slider = driver.spawn_element(
        row,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 20.0]),
    );
    let _ = driver
        .world_mut()
        .insert(slider, (GUID_SLIDER, UiSlider::default()));

    let progress = driver.spawn_element(
        row,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 14.0]),
    );
    let _ = driver
        .world_mut()
        .insert(progress, (GUID_PROGRESS, UiProgressBar::default()));

    let status = driver.spawn_text(
        row,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 24.0]),
        UiText::new("Ready", 14.0),
        None,
    );
    let _ = driver.world_mut().insert_one(status, GUID_STATUS_TEXT);

    let _ = Parent(canvas);
    canvas
}

fn build_multi_frame_recording() -> UiInputRecording {
    let mut rec = UiInputRecorder::new("hud_flow_golden", [1280.0, 720.0]);
    rec.record(
        0,
        UiRecordedInputKind::PointerMove {
            pointer: [60.0, 44.0],
        },
    )
    .expect("record frame 0 hover");
    rec.record(
        1,
        UiRecordedInputKind::PointerDown {
            pointer: [60.0, 44.0],
            button: 0,
        },
    )
    .expect("record frame 1 button press");
    rec.record(
        2,
        UiRecordedInputKind::PointerUp {
            pointer: [60.0, 44.0],
            button: 0,
        },
    )
    .expect("record frame 2 release");
    rec.record(
        3,
        UiRecordedInputKind::PointerDown {
            pointer: [48.0, 84.0],
            button: 0,
        },
    )
    .expect("record frame 3 checkbox press");
    rec.record(
        4,
        UiRecordedInputKind::PointerUp {
            pointer: [48.0, 84.0],
            button: 0,
        },
    )
    .expect("record frame 4 checkbox toggle");
    rec.record(
        5,
        UiRecordedInputKind::SetSliderValue {
            target: GUID_SLIDER,
            value: 0.85,
        },
    )
    .expect("record frame 5 slider");
    rec.record(
        5,
        UiRecordedInputKind::SetProgressValue {
            target: GUID_PROGRESS,
            value: 92.0,
        },
    )
    .expect("record frame 5 progress");
    rec.record(
        5,
        UiRecordedInputKind::SetTextContent {
            target: GUID_STATUS_TEXT,
            text: "Synced!".to_string(),
        },
    )
    .expect("record frame 5 text");
    rec.record(
        6,
        UiRecordedInputKind::SetSafeArea {
            safe_area: SafeAreaInsets {
                left: 24.0,
                top: 12.0,
                right: 24.0,
                bottom: 8.0,
            },
        },
    )
    .expect("record frame 6 safe area");
    rec.record(
        6,
        UiRecordedInputKind::SetDirection {
            direction: UiLayoutDirection::Rtl,
        },
    )
    .expect("record frame 6 rtl");
    rec.record(
        7,
        UiRecordedInputKind::SetViewportSize {
            width: 800.0,
            height: 600.0,
        },
    )
    .expect("record frame 7 resize");
    rec.finish()
}

#[test]
fn exit_gate_input_replay_produces_bit_exact_layout_and_draw_stream_snapshots() {
    let measurer = MonospaceMockTextMeasurer::default();
    let original_recording = build_multi_frame_recording();

    // Verify recording survives canonical JSON persistence cleanly.
    let recording_json = original_recording.to_json().expect("serialize recording");
    let reloaded_recording =
        UiInputRecording::from_json(&recording_json).expect("reload recording");
    assert_eq!(original_recording, reloaded_recording);

    let run_a = InputReplay::run(&original_recording, &measurer, build_interactive_hud_scene)
        .expect("replay A");
    let run_b = InputReplay::run(&reloaded_recording, &measurer, build_interactive_hud_scene)
        .expect("replay B");

    assert_eq!(run_a.len(), 8);
    assert_eq!(run_a.len(), run_b.len());

    for (step_a, step_b) in run_a.iter().zip(run_b.iter()) {
        assert_eq!(step_a.hit_entity_bits, step_b.hit_entity_bits);
        let diff = compare_golden_snapshots(&step_a.snapshot, &step_b.snapshot, 0.0)
            .expect("bit-exact comparison");
        assert!(
            diff.is_match,
            "frame {} diverged: {:?}",
            step_a.frame, diff.mismatches
        );
        assert_eq!(
            step_a.snapshot.to_canonical_json().expect("json A"),
            step_b.snapshot.to_canonical_json().expect("json B")
        );
    }

    // Verify pointer click actually toggled checkbox in frame 4 and emitted checked inner quad.
    let frame_4_quads = run_a[4].snapshot.draw_stream.quad_count;
    let frame_0_quads = run_a[0].snapshot.draw_stream.quad_count;
    assert_eq!(frame_4_quads, frame_0_quads + 1);

    // Verify frame 1 pressed button color differs from frame 0 hover button color.
    let button_color = |frame_idx: usize| -> [f32; 4] {
        run_a[frame_idx]
            .snapshot
            .draw_stream
            .items
            .iter()
            .find_map(|item| match item {
                ResolvedUiDrawItem::Quad {
                    guid: Some(g),
                    quad,
                    ..
                } if *g == GUID_BUTTON => Some(quad.color),
                _ => None,
            })
            .expect("button quad missing")
    };
    assert_eq!(button_color(0), UiButton::default().hover_color);
    assert_eq!(button_color(1), UiButton::default().pressed_color);
    assert_eq!(button_color(2), UiButton::default().hover_color);
}

#[test]
fn golden_snapshot_json_round_trip_and_diff_diagnostics() {
    let measurer = MonospaceMockTextMeasurer::default();
    let rec = build_multi_frame_recording();
    let snap_a = InputReplay::run_final_snapshot(&rec, &measurer, build_interactive_hud_scene)
        .expect("final snapshot");

    let json = snap_a.to_canonical_json().expect("serialize golden");
    let snap_b = UiGoldenSnapshot::from_json(&json).expect("decode golden");
    assert_eq!(snap_a, snap_b);
    assert!(
        compare_golden_snapshots(&snap_a, &snap_b, 0.0)
            .expect("compare equal")
            .is_match
    );

    // Mutate one node rectangle and one draw text run to confirm targeted mismatch reporting.
    let mut mutated = snap_b.clone();
    mutated.layout_tree.nodes[1].rect.max_x += 12.0;
    if let Some(ResolvedUiDrawItem::TextRun { run, .. }) = mutated
        .draw_stream
        .items
        .iter_mut()
        .find(|item| matches!(item, ResolvedUiDrawItem::TextRun { .. }))
    {
        run.text = "Tampered Label".to_string();
    }
    let diff = compare_golden_snapshots(&snap_a, &mutated, 0.0).expect("compare mutated");
    assert!(!diff.is_match);
    assert!(diff.mismatches.iter().any(|m| matches!(
        m.kind,
        UiGoldenMismatchKind::LayoutNodeMismatch { index: 1 }
    )));
    assert!(
        diff.mismatches
            .iter()
            .any(|m| matches!(m.kind, UiGoldenMismatchKind::DrawItemMismatch { .. }))
    );

    // Float epsilon tolerance absorbs micro drift while strict 0.0 catches it.
    let mut epsilon_shifted = snap_b;
    epsilon_shifted.layout_tree.nodes[0].rect.max_x += 1e-4;
    epsilon_shifted.digest_fnv1a ^= 1;
    let strict = compare_golden_snapshots(&snap_a, &epsilon_shifted, 0.0).expect("strict");
    assert!(!strict.is_match);
    let tolerant = compare_golden_snapshots(&snap_a, &epsilon_shifted, 1e-3).expect("tolerant");
    assert!(tolerant.is_match);
}

#[test]
fn golden_and_replay_reject_corrupted_versions_digests_and_malformed_inputs() {
    let measurer = MonospaceMockTextMeasurer::default();
    let mut driver = UiTestDriver::new(640.0, 480.0);
    let canvas = build_interactive_hud_scene(&mut driver);
    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );
    let layout_tree = LayoutTreeSnapshot::from_solved(driver.world(), &solved);
    let valid_snap = UiGoldenSnapshot::seal(0, layout_tree, stream, *driver.stats());

    // Tampered digest fails validation.
    let mut bad_digest = valid_snap.clone();
    bad_digest.digest_fnv1a ^= 0xDEAD_BEEF;
    let bad_digest_json = bad_digest.to_canonical_json().expect("serialize");
    assert!(matches!(
        UiGoldenSnapshot::from_json(&bad_digest_json),
        Err(UiGoldenError::DigestMismatch { .. })
    ));

    // Version 0 and future versions fail validation.
    let mut ver_zero = valid_snap.clone();
    ver_zero.format_version = 0;
    let ver_zero_json = ver_zero.to_canonical_json().expect("serialize");
    assert!(matches!(
        UiGoldenSnapshot::from_json(&ver_zero_json),
        Err(UiGoldenError::InvalidVersionZero)
    ));

    let mut ver_future = valid_snap.clone();
    ver_future.format_version = CURRENT_GOLDEN_SNAPSHOT_VERSION + 5;
    let ver_future_json = ver_future.to_canonical_json().expect("serialize");
    assert!(matches!(
        UiGoldenSnapshot::from_json(&ver_future_json),
        Err(UiGoldenError::UnsupportedFutureVersion { .. })
    ));

    // Negative / NaN epsilon is cleanly rejected.
    assert!(matches!(
        compare_golden_snapshots(&valid_snap, &valid_snap, f32::NAN),
        Err(UiGoldenError::InvalidEpsilon)
    ));
    assert!(matches!(
        compare_golden_snapshots(&valid_snap, &valid_snap, -0.01),
        Err(UiGoldenError::InvalidEpsilon)
    ));

    // Recording rejects NaN coordinates, frame regression, and bad versions.
    let mut rec = UiInputRecorder::new("invalid_recording", [800.0, 600.0]);
    assert!(matches!(
        rec.record(
            0,
            UiRecordedInputKind::PointerMove {
                pointer: [f32::NAN, 12.0],
            }
        ),
        Err(UiReplayError::InvalidNumericPayload("pointer"))
    ));
    rec.record(
        3,
        UiRecordedInputKind::PointerMove {
            pointer: [10.0, 10.0],
        },
    )
    .expect("frame 3 valid");
    assert!(matches!(
        rec.record(
            1,
            UiRecordedInputKind::PointerMove {
                pointer: [10.0, 10.0]
            }
        ),
        Err(UiReplayError::UnsortedFrameOrder {
            previous_frame: 3,
            next_frame: 1
        })
    ));

    let mut bad_rec = rec.finish();
    bad_rec.format_version = CURRENT_INPUT_RECORDING_VERSION + 1;
    let bad_rec_json = bad_rec.to_json().expect("serialize bad rec");
    assert!(matches!(
        UiInputRecording::from_json(&bad_rec_json),
        Err(UiReplayError::UnsupportedFutureVersion { .. })
    ));

    // Unknown EntityGuid inside a valid recording safely no-ops without panicking.
    let mut unknown_guid_rec = UiInputRecorder::new("unknown_guid", [640.0, 480.0]);
    unknown_guid_rec
        .record(
            0,
            UiRecordedInputKind::SetElementVisible {
                target: EntityGuid(999_999),
                visible: false,
            },
        )
        .expect("record unknown guid");
    unknown_guid_rec
        .record(
            0,
            UiRecordedInputKind::SetTextContent {
                target: EntityGuid(999_999),
                text: "Ignored".to_string(),
            },
        )
        .expect("record unknown text");
    let unknown_snap = InputReplay::run_final_snapshot(
        &unknown_guid_rec.finish(),
        &measurer,
        build_interactive_hud_scene,
    )
    .expect("replay unknown guid safely");
    assert!(!unknown_snap.layout_tree.nodes.is_empty());
}
