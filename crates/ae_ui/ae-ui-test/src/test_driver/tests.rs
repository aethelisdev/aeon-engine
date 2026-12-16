// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic verification and seeded fuzz tests for [`UiTestDriver`] and `ae_ui_core`.

use super::{
    UiFuzzConfig, UiTestDriver, run_layout_fuzz_suite, run_primitives_fuzz_suite,
    run_rich_text_fuzz_suite,
};
use ae_plugin_api::{UiAnchor, UiCanvas, UiDirtyFlags, UiElement, UiLayoutDirection};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::traits::MonospaceMockTextMeasurer;

#[test]
fn test_ui_test_driver_steps_layout_traces_dirty_and_resolves_hit_tests() {
    let mut driver = UiTestDriver::new(1280.0, 720.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let panel = driver.spawn_element(
        canvas,
        UiElement {
            z_index: 1,
            ..UiElement::new(UiAnchor::TopLeft, [100.0, 60.0], [160.0, 80.0])
        },
    );

    let measurer = MonospaceMockTextMeasurer::default();
    driver.step_layout(canvas, &measurer);

    assert!(driver.verify_layout_invariants().is_ok());
    assert_eq!(driver.stats().layout_rebuilds, 1);
    assert_eq!(driver.stats().relayout_nodes_solved, 2);
    assert_eq!(
        driver.trace().dirty_reasons_for(panel),
        &[DirtyReason::InitialSpawn]
    );
    assert!(!driver.dirty_tracker().has_any_dirty());

    let rect = driver.node_rect(panel).expect("panel rect solved");
    assert!((rect.width() - 160.0).abs() < 1e-3);
    assert!((rect.height() - 80.0).abs() < 1e-3);

    // Hit inside [20..180, 20..100] should return `panel`.
    assert_eq!(driver.hit_test([100.0, 60.0]), Some(panel));
    assert_eq!(driver.trace().last_hit_entity, Some(panel));

    // Subsequent clean step without new invalidations emits empty reason snapshot.
    driver.step_layout(canvas, &measurer);
    assert!(driver.trace().dirty_reasons_for(panel).is_empty());

    // Marking TransformChanged on panel records causal dirty reason on next solve.
    driver.mark_dirty(
        panel,
        UiDirtyFlags {
            layout_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TransformChanged,
    );
    driver.step_layout(canvas, &measurer);
    assert_eq!(
        driver.trace().dirty_reasons_for(panel),
        &[DirtyReason::TransformChanged]
    );
}

#[test]
fn test_deterministic_fuzz_layout_rtl_and_malformed_inputs_never_panic_or_produce_nan() {
    let cfg = UiFuzzConfig::default();
    let run_a = run_layout_fuzz_suite(&cfg).expect("first layout fuzz pass valid");
    let run_b = run_layout_fuzz_suite(&cfg).expect("second layout fuzz pass valid");

    assert_eq!(run_a.cases_executed, cfg.tree_cases);
    assert_eq!(run_a, run_b, "seeded fuzz suite must be 100% deterministic");
    assert!(run_a.nodes_verified > cfg.tree_cases);
}

#[test]
fn test_deterministic_fuzz_malformed_rich_text_and_primitives_never_panic_or_nan() {
    let cfg = UiFuzzConfig::default();
    let text_a = run_rich_text_fuzz_suite(&cfg);
    let text_b = run_rich_text_fuzz_suite(&cfg);
    assert_eq!(text_a.cases_executed, cfg.text_cases);
    assert_eq!(text_a, text_b);

    let prim_a = run_primitives_fuzz_suite(&cfg);
    let prim_b = run_primitives_fuzz_suite(&cfg);
    assert_eq!(prim_a.cases_executed, cfg.primitive_cases);
    assert_eq!(prim_a, prim_b);
}

#[test]
fn test_negative_degenerate_driver_inputs_handle_zero_and_nan_viewports_cleanly() {
    let measurer = MonospaceMockTextMeasurer::default();

    // 0x0 viewport safely solves empty layout without panicking or reporting NaN.
    let mut zero_driver = UiTestDriver::new(0.0, 0.0);
    let zero_canvas = zero_driver.spawn_canvas(UiCanvas::default());
    zero_driver.step_layout(zero_canvas, &measurer);
    assert!(zero_driver.last_layout().is_empty());
    assert!(zero_driver.verify_layout_invariants().is_ok());

    // NaN viewport + NaN pointer hit test are rejected cleanly.
    let mut nan_driver = UiTestDriver::new(f32::NAN, -100.0);
    nan_driver.set_default_direction(UiLayoutDirection::Rtl);
    let nan_canvas = nan_driver.spawn_canvas(UiCanvas::default());
    nan_driver.step_layout(nan_canvas, &measurer);
    assert!(nan_driver.last_layout().is_empty());
    assert!(nan_driver.verify_layout_invariants().is_ok());
    assert_eq!(nan_driver.hit_test([f32::NAN, f32::INFINITY]), None);
}
