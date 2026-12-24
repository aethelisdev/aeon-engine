// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive headless UI automation suite verifying:
//! - Fenwick `UiVirtualListController` 10,000-item variable-extent stress & fault safety.
//! - End-to-end scenarios (`click`, `hold_confirm`/long-press, `focus_move`, `scroll`,
//!   `drag_drop`, `type_ime`, `viewmodel`, `flow`, `split_screen`, `RTL` mirror, `AccessKit` tree).
//! - Bit-identical 1-thread vs N-thread golden snapshot determinism.

use ae_ecs::World;
use ae_plugin_api::{
    UiAnchor, UiButton, UiCanvas, UiElement, UiLayoutDirection, UiPanel, UiRect, UiText,
};
use ae_ui::core::{
    FenwickExtentTree, MemoryClipboard, MonospaceMockTextMeasurer, SafeAreaInsets,
    UiAccessibilitySettings, UiFeedbackQueue, UiImeEvent, UiLayoutSolveContext, UiLayoutSolver,
    UiPropertyValue, UiSplitScreenLayout, UiTextEditConfig, UiTextEditState, UiTextInputCommand,
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
    compute_split_screen_viewports,
};
use ae_ui::flow::{
    LocalPlayerId, MultiTouchGestureRecognizer, UiDragDropController, UiDragEvent, UiDragPayload,
    UiDragPayloadKind, UiFlowAsset, UiFocusManager, UiGestureEvent, UiLayerKind, UiLayerStack,
    UiNavDirection, UiNavStepOutcome, UiScreenDescriptor, UiScreenFlowController, UiTouchPhase,
    UiTouchPointerSample, step_directional_navigation,
};
use ae_ui::reactive::{
    MAX_PROPAGATION_PASSES, UiBindingEngine, UiBindingMode, UiBindingTarget, UiConverterChain,
    UiPropertyPath, UiValueConverter, UiViewModel,
};
use ae_ui::{AccessKitSyncSpec, UiAccessKitBridge, entity_to_node_id};
use ae_ui_test::{UiTestDriver, compare_golden_snapshots, is_rtl_mirrored};

fn build_seeded_scene(seed: u64) -> (UiTestDriver, ae_ecs::Entity, ae_ecs::Entity) {
    let mut driver = UiTestDriver::new(1280.0, 720.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let panel_x = 16.0 + (seed % 5) as f32 * 24.0;
    let panel_y = 20.0 + (seed % 3) as f32 * 30.0;
    let panel = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [panel_x, panel_y], [320.0, 140.0]),
    );
    let _ = driver.world_mut().insert_one(panel, UiPanel::default());
    let text = driver.spawn_text(
        panel,
        UiElement::from_anchor(UiAnchor::TopLeft, [12.0, 10.0], [280.0, 40.0]),
        UiText::new("Aeon HUD Ready", 16.0),
        None,
    );
    let measurer = MonospaceMockTextMeasurer::default();
    let _ = driver.step_layout(canvas, &measurer);
    (driver, canvas, text)
}

#[test]
fn test_fenwick_virtual_list_10k_items_variable_extent_stress() {
    const COUNT: usize = 10_000;
    const VIEWPORT_H: f32 = 720.0;

    let extents: Vec<f32> = (0..COUNT).map(|i| 28.0 + (i % 19) as f32 * 4.5).collect();
    let mut tree = FenwickExtentTree::new();
    tree.rebuild_from_extents(&extents);
    assert_eq!(tree.len(), COUNT);

    // Verify Fenwick prefix sums match exact golden sums across sparse samples.
    for &idx in &[0_usize, 1, 127, 1024, 4999, 9999] {
        let golden_offset: f32 = extents[..idx].iter().sum();
        assert!((tree.offset_of(idx) - golden_offset).abs() < 0.05);
        assert_eq!(tree.find_index_at_offset(golden_offset + 1.0), idx);
    }

    // Dynamic update adjusts downstream offsets immediately without rebuilding 10k items.
    let before_total = tree.total_extent();
    let old = tree.update_extent(500, 120.0).expect("valid update");
    assert!((old - extents[500]).abs() < 1e-4);
    assert!((tree.total_extent() - (before_total + (120.0 - old))).abs() < 0.5);

    // Negative / NaN extent updates must be clamped/ignored safely.
    let total_after = tree.total_extent();
    let _ = tree.update_extent(500, f32::NAN);
    let _ = tree.update_extent(500, -100.0);
    assert!(tree.total_extent().is_finite() && tree.total_extent() <= total_after + 1.0);

    // VirtualListController keeps pooled visible slot count tiny even for 10,000 items.
    let mut ctrl = UiVirtualListController::new(
        VirtualListOrientation::Vertical,
        VirtualListItemSizeMode::Variable {
            estimated_extent: 48.0,
        },
    );
    ctrl.set_item_count(COUNT);
    for idx in (0..COUNT).step_by(37) {
        ctrl.report_measured_item_extent(idx, extents[idx]);
    }
    ctrl.scroll_into_view(9999, VIEWPORT_H);
    let mut slots = Vec::new();
    ctrl.compute_visible_slots(VIEWPORT_H, &mut slots);
    assert!(!slots.is_empty() && slots.len() <= 40);
    assert!(slots.iter().any(|s| s.item_index == 9999));
}

#[test]
fn test_end_to_end_ui_scenario_matrix() {
    let measurer = MonospaceMockTextMeasurer::default();
    let p1 = LocalPlayerId(0);

    // 1) click + type_ime (UTF-8 Turkish) + LTR vs RTL horizontal mirror.
    let (mut ltr_driver, ltr_canvas, ltr_text) = build_seeded_scene(0);
    let b1 = ltr_driver.spawn_element(
        ltr_canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 200.0], [180.0, 48.0]),
    );
    let b2 = ltr_driver.spawn_element(
        ltr_canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [240.0, 200.0], [180.0, 48.0]),
    );
    let _ = ltr_driver
        .world_mut()
        .insert_one(b1, UiButton::new("Confirm"));
    let _ = ltr_driver
        .world_mut()
        .insert_one(b2, UiButton::new("Cancel"));
    let _ = ltr_driver.step_layout(ltr_canvas, &measurer);
    assert_eq!(ltr_driver.click_at([60.0, 220.0]), Some(b1));
    assert!(ltr_driver.type_text(ltr_text, "İğüŞçÖ"));
    let _ = ltr_driver.step_layout(ltr_canvas, &measurer);
    assert!(ltr_driver.verify_layout_invariants().is_ok());

    let mut rtl_driver = UiTestDriver::new(1280.0, 720.0);
    let rtl_canvas = rtl_driver.spawn_canvas(UiCanvas {
        direction: UiLayoutDirection::Rtl,
        ..Default::default()
    });
    let rtl_btn = rtl_driver.spawn_element(
        rtl_canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 200.0], [180.0, 48.0]),
    );
    let _ = rtl_driver.step_layout(rtl_canvas, &measurer);
    let ltr_rect = ltr_driver.node_rect(b1).expect("ltr rect");
    let rtl_rect = rtl_driver.node_rect(rtl_btn).expect("rtl rect");
    assert!(is_rtl_mirrored(ltr_rect, rtl_rect, 1280.0, 1.0));

    // 2) hold_confirm / LongPress gesture recognition.
    let mut recognizer = MultiTouchGestureRecognizer::default();
    let mut gesture_events = Vec::new();
    recognizer.process_pointer(
        UiTouchPointerSample {
            pointer_id: 1,
            phase: UiTouchPhase::Down,
            pos: [100.0, 100.0],
        },
        &mut gesture_events,
    );
    recognizer.advance_time(0.6, &mut gesture_events);
    assert!(
        gesture_events
            .iter()
            .any(|e| matches!(e, UiGestureEvent::LongPress { pointer_id: 1, .. }))
    );

    // 3) focus_move via directional navigation between two sibling buttons.
    let layers = UiLayerStack::new();
    let mut focus = UiFocusManager::new();
    let _ = focus.set_focus(
        p1,
        Some(b1),
        ltr_driver.world(),
        ltr_driver.last_layout(),
        &layers,
    );
    let moved = step_directional_navigation(
        p1,
        UiNavDirection::Right,
        ltr_driver.world(),
        ltr_driver.last_layout(),
        &mut focus,
        &layers,
        None,
    );
    assert!(matches!(moved, UiNavStepOutcome::Moved(to) if to == b2));

    // 4) drag_drop start -> over -> drop lifecycle.
    let mut dd = UiDragDropController::new();
    let mut dd_events = Vec::new();
    let mut feedback = UiFeedbackQueue::default();
    dd.begin_press(
        p1,
        UiDragPayload {
            source_entity: b1,
            kind: UiDragPayloadKind::EntityRef {
                entity_bits: b1.to_bits().get(),
            },
            label: "Potion".to_string(),
            tag: "item".to_string(),
        },
        [30.0, 30.0],
        Some(4.0),
    );
    dd.update_pointer(
        p1,
        [280.0, 220.0],
        Some(b2),
        |target, payload| target != payload.source_entity,
        &mut dd_events,
        &mut feedback,
    );
    dd.release_pointer(
        p1,
        |target, payload| target != payload.source_entity,
        &mut dd_events,
        &mut feedback,
    );
    assert!(
        dd_events
            .iter()
            .any(|e| matches!(e, UiDragEvent::Drop { target, .. } if *target == b2))
    );

    // 5) IME preedit -> commit edit state.
    let mut ime = UiTextEditState::with_text("");
    let cfg = UiTextEditConfig::default();
    let mut clipboard = MemoryClipboard::default();
    let _ = ime.step(
        UiTextInputCommand::Ime(UiImeEvent::Preedit {
            text: "a".to_string(),
            cursor_bytes: Some((1, 1)),
        }),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    let _ = ime.step(
        UiTextInputCommand::Ime(UiImeEvent::Commit("Merhaba".to_string())),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(ime.text, "Merhaba");

    // 6) ViewModel + BindingEngine propagation converges without looping.
    let mut vm = UiViewModel::new("Hud");
    let _ = vm.set("score", UiPropertyValue::Int(125));
    let mut engine = UiBindingEngine::new();
    engine.register_view_model(vm);
    let mut bind_world = World::new();
    let hud_lbl = bind_world.spawn((UiElement::default(), UiText::new("0", 14.0)));
    let _ = engine.add_binding(
        "Hud",
        UiPropertyPath::parse("score").expect("valid path"),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: hud_lbl,
            widget_type: "UiText".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::from_stages(vec![UiValueConverter::FormatTemplate {
            template: "{0}".to_owned(),
        }]),
    );
    let report = engine.evaluate(&mut bind_world, ae_ui::default_ui_widget_registry(), None);
    assert!(report.passes_executed <= MAX_PROPAGATION_PASSES);
    assert!(
        !report.halted_by_cycle_breaker && report.changes_committed >= 1,
        "Expected clean binding commit without cycle-breaker halt: {:?}",
        report
    );
    assert_eq!(
        bind_world
            .get_cloned::<UiText>(hud_lbl)
            .expect("hud label")
            .text,
        "125"
    );

    // 6b) Headless inertial scroll physics step executes deterministically.
    let mut scroll_axis = ae_ui::core::input_feel::ScrollAxisState::default();
    let scroll_cfg = ae_ui::core::input_feel::ScrollFeelConfig::default();
    let scrolled_y = ltr_driver.scroll(&mut scroll_axis, -32.0, 1.0 / 60.0, &scroll_cfg, false);
    assert!(scrolled_y < 0.0);

    // 7) Screen flow push -> back/pop.
    let flow = UiFlowAsset::new(
        "main",
        vec![
            UiScreenDescriptor::new("main", UiLayerKind::Menu),
            UiScreenDescriptor::new("settings", UiLayerKind::Menu),
        ],
        Vec::new(),
    );
    let mut flow_ctrl = UiScreenFlowController::from_asset(flow).expect("valid flow");
    let _ = flow_ctrl.push("settings", None);
    let _ = flow_ctrl.step(1.0, true);
    assert_eq!(flow_ctrl.current_screen(), Some("settings"));
    let _ = flow_ctrl.back(None);
    let _ = flow_ctrl.step(1.0, true);
    assert_eq!(flow_ctrl.current_screen(), Some("main"));

    // 8) Split-screen disjoint viewport partitioning.
    let vps = compute_split_screen_viewports(
        UiSplitScreenLayout::Horizontal2,
        [1280.0, 720.0],
        SafeAreaInsets::default(),
    );
    assert_eq!(vps.len(), 2);
    assert!((vps[0].rect.max_x - vps[1].rect.min_x).abs() < 1e-4);

    // 9) AccessKit tree contains focused button semantic node.
    let mut bridge = UiAccessKitBridge::new();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(
        ltr_driver.world(),
        ltr_canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 1280.0, 720.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );
    let a11y = UiAccessibilitySettings::default();
    let update = bridge.build_tree_update(AccessKitSyncSpec {
        world: ltr_driver.world(),
        layout: &solved,
        registry: ae_ui::default_ui_widget_registry(),
        focused_entity: Some(b1),
        settings: &a11y,
        root_label: "Aeon UI Test",
        root_bounds: [0.0, 0.0, 1280.0, 720.0],
        live_regions: None,
    });
    assert!(
        update
            .nodes
            .iter()
            .any(|(id, _)| *id == entity_to_node_id(b1))
    );
}

#[test]
fn test_single_vs_multi_thread_golden_determinism() {
    let measurer = MonospaceMockTextMeasurer::default();
    let seeds: [u64; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

    // Baseline: single-threaded sequential evaluation.
    let single: Vec<_> = seeds
        .iter()
        .map(|&s| {
            let (driver, _, _) = build_seeded_scene(s);
            driver.capture_golden_snapshot(s, &measurer)
        })
        .collect();

    // Multi-threaded: 8 independent OS threads evaluating identical scenes concurrently.
    let multi: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = seeds
            .iter()
            .map(|&s| {
                let m = &measurer;
                scope.spawn(move || {
                    let (driver, _, _) = build_seeded_scene(s);
                    driver.capture_golden_snapshot(s, m)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker thread must not panic"))
            .collect()
    });

    for (idx, (seq, par)) in single.iter().zip(multi.iter()).enumerate() {
        assert_eq!(
            seq.digest_fnv1a, par.digest_fnv1a,
            "seed {idx} digest diverged between 1-thread and N-thread execution"
        );
        let diff = compare_golden_snapshots(seq, par, 0.0).expect("compare ok");
        assert!(
            diff.is_match,
            "seed {idx} had mismatches: {:?}",
            diff.mismatches
        );
    }
}
