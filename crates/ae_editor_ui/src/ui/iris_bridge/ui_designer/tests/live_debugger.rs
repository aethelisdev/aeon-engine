// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative Live UI Debugger side pane and toolbar toggle.

use super::super::*;
use super::timeline::DesignerTestHarness;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{
    Parent, UiAnchor, UiCanvas, UiDirtyFlags, UiElement, UiLayoutDirection, UiRect,
};
use ae_ui::core::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::traits::MonospaceMockTextMeasurer;
use ae_ui::core::{DirtyReason, UiDirtyTracker, UiWidgetCostPhase};

#[test]
fn test_live_debugger_pane_toggle_overlay_select_and_clear() {
    let mut world = ae_ecs::World::new();
    let canvas = world.spawn((UiCanvas::default(), UiDirtyFlags::clean()));
    let button = world.spawn((
        Parent(canvas),
        UiElement {
            hit_test_padding: [8.0; 4],
            ..UiElement::new(UiAnchor::TopLeft, [40.0, 40.0], [24.0, 24.0])
        },
        UiDirtyFlags::clean(),
    ));

    let mut dirty = UiDirtyTracker::new();
    dirty.mark_dirty(
        &mut world,
        button,
        UiDirtyFlags {
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::StyleChanged,
    );

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let layout = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 800.0, 600.0),
            dpi_scale: 1.0,
            safe_area: SafeAreaInsets::default(),
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );

    let mut h = DesignerTestHarness::new();
    assert!(!h.designer.debugger.enabled);

    // Populate telemetry samples before opening pane.
    h.designer
        .debugger
        .record_dirty_snapshot(&dirty, layout.ordered_entities());
    h.designer
        .debugger
        .record_cpu_us(button, UiWidgetCostPhase::Layout, 31.5);
    assert_eq!(
        h.designer.debugger.pick_at(&world, &layout, [22.0, 22.0]),
        Some(button)
    );

    // Toggle debugger pane open via toolbar button.
    h.click_and_render(UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN, &world, &[button]);
    assert!(h.designer.debugger.enabled);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_DEBUG_PANEL)
            .is_some()
    );

    // Toggle hit-test overlay off.
    h.click_and_render(UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN, &world, &[button]);
    assert!(!h.designer.debugger.show_hit_test_overlay);

    // Clicking the CPU cost row emits SelectEntity(Some(button)).
    h.click_and_render(
        make_debug_cost_row_tag(button.to_bits().get()),
        &world,
        &[button],
    );
    assert!(h.bus.drain().any(|action| matches!(
        action,
        EngineUiAction::SelectEntity(Some(ent)) if ent == button
    )));

    // Clear button resets frame samples while keeping pane open.
    h.click_and_render(UI_DESIGNER_TAG_DEBUG_CLEAR_BTN, &world, &[button]);
    assert!(h.designer.debugger.enabled);
    assert_eq!(h.designer.debugger.cpu_profiler.recorded_entity_count(), 0);
    assert!(
        h.designer
            .debugger
            .inspector_trace
            .last_hit_test_path
            .is_empty()
    );

    // Clicking toolbar Debug button again hides the pane.
    h.click_and_render(UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN, &world, &[button]);
    assert!(!h.designer.debugger.enabled);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_DEBUG_PANEL)
            .is_none()
    );
}

#[test]
fn test_toolbar_push_to_device_emits_host_action() {
    let world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    h.click_and_render(UI_DESIGNER_TAG_PUSH_DEVICE_BTN, &world, &[]);
    assert!(h.bus.drain().any(|action| matches!(
        action,
        EngineUiAction::UiDesigner(UiDesignerHostAction::PushToDevice)
    )));
}
