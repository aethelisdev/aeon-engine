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

#[test]
fn test_dsl_interactions_focus_scroll_ime_viewmodel_flow_split_and_a11y() {
    use super::dsl::UiDslFlowOp;
    use ae_plugin_api::UiText;
    use ae_ui_core::input_feel::{ScrollAxisState, ScrollFeelConfig};
    use ae_ui_core::layout_solver::SafeAreaInsets;
    use ae_ui_core::reflection::{UiPropertyValue, UiWidgetRegistry};
    use ae_ui_core::split_screen::UiSplitScreenLayout;
    use ae_ui_reactive::binding::UiBindingEngine;

    let measurer = MonospaceMockTextMeasurer::default();
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let left = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 40.0], [100.0, 40.0]),
    );
    let right = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [200.0, 40.0], [100.0, 40.0]),
    );
    let _ = driver
        .world_mut()
        .insert(left, (UiText::new("Play", 16.0),));
    driver.step_layout(canvas, &measurer);

    assert_eq!(driver.hold_confirm([40.0, 55.0], 0.5, 0.1, 10), Some(left));
    assert_eq!(driver.hold_confirm([40.0, 55.0], f32::NAN, 0.1, 10), None);
    assert_eq!(driver.focus_move(left, [1.0, 0.0]), Some(right));
    assert_eq!(driver.focus_move(left, [0.0, 0.0]), None);
    assert_eq!(
        driver.drag_drop([40.0, 55.0], [240.0, 55.0]),
        (Some(left), Some(right))
    );

    let mut scroll = ScrollAxisState::new(300.0);
    let offset = driver.scroll(
        &mut scroll,
        120.0,
        0.016,
        &ScrollFeelConfig::default(),
        true,
    );
    assert!((offset - 120.0).abs() <= 1e-3);

    // Real IME preedit stays uncommitted while visual display shows preedit at caret.
    let mut ime_state = ae_ui_core::text_edit::UiTextEditState::with_text("Play ");
    let ime_cfg = ae_ui_core::text_edit::UiTextEditConfig::default();
    assert!(driver.type_ime_composed(left, &mut ime_state, "ba", None, &ime_cfg));
    assert_eq!(ime_state.text, "Play ");
    assert_eq!(ime_state.preedit.as_deref(), Some("ba"));
    assert_eq!(
        driver.accesskit(left).and_then(|snap| snap.label),
        Some("Play ba".to_string())
    );
    // Committing clears preedit and appends into committed text buffer.
    assert!(driver.type_ime_composed(left, &mut ime_state, "ba", Some("Başla"), &ime_cfg));
    assert_eq!(ime_state.text, "Play Başla");
    assert_eq!(ime_state.preedit, None);
    assert_eq!(
        driver.accesskit(left).and_then(|snap| snap.label),
        Some("Play Başla".to_string())
    );
    // Negative case: entity without UiText or UiTextInput returns false safely.
    assert!(!driver.type_ime(right, "pre", Some("commit")));

    let mut bindings = UiBindingEngine::new();
    let reg = UiWidgetRegistry::new();
    let _ = driver.viewmodel(&mut bindings, "Hud", "hp", UiPropertyValue::Int(75), &reg);
    assert_eq!(
        bindings.view_model("Hud").and_then(|vm| vm.get("hp")),
        Some(&UiPropertyValue::Int(75))
    );

    let mut stack = vec!["menu".to_string()];
    assert_eq!(
        driver
            .flow(&mut stack, UiDslFlowOp::Push("play"))
            .as_deref(),
        Some("play")
    );
    assert_eq!(
        driver
            .flow(&mut stack, UiDslFlowOp::Replace("pause"))
            .as_deref(),
        Some("pause")
    );
    assert_eq!(
        driver.flow(&mut stack, UiDslFlowOp::Pop).as_deref(),
        Some("menu")
    );
    assert_eq!(
        driver.flow(&mut stack, UiDslFlowOp::Pop).as_deref(),
        Some("menu")
    );

    let p1 = driver
        .split_screen(
            [800.0, 600.0],
            UiSplitScreenLayout::Horizontal2,
            SafeAreaInsets::default(),
            1,
        )
        .expect("player 1 viewport");
    assert!((p1.rect.min_x - 400.0).abs() <= 1e-3);
    assert!(
        driver
            .split_screen(
                [800.0, 600.0],
                UiSplitScreenLayout::Single,
                SafeAreaInsets::default(),
                2
            )
            .is_none()
    );
}
