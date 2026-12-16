// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and fault-injection tests for [`UiInspectorTrace`] dirty tracking and hit-test path tracing.

use super::{UiHitTestRejectReason, UiInspectorTrace};
use crate::dirty::{DirtyReason, UiDirtyTracker};
use crate::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use crate::traits::MonospaceMockTextMeasurer;
use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiCanvas, UiDirtyFlags, UiElement, UiLayoutDirection, UiRect,
};

fn solve_layout(world: &World, canvas: ae_ecs::Entity) -> crate::layout_solver::SolvedCanvasLayout {
    let mut solver = UiLayoutSolver::new();
    let measurer = MonospaceMockTextMeasurer::default();
    let ctx = UiLayoutSolveContext {
        viewport_rect: UiRect {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 800.0,
            max_y: 600.0,
        },
        safe_area: SafeAreaInsets::default(),
        dpi_scale: 1.0,
        default_direction: UiLayoutDirection::Ltr,
        text_measurer: &measurer,
    };
    solver.solve_canvas(world, canvas, &ctx)
}

#[test]
fn test_inspector_trace_records_dirty_reasons_and_z_ordered_hit_test_path() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(), UiDirtyFlags::clean()));

    // Back panel covers [0..200, 0..200].
    let back_panel = world.spawn((
        Parent(canvas),
        UiElement {
            z_index: 1,
            ..UiElement::new(UiAnchor::TopLeft, [100.0, 100.0], [200.0, 200.0])
        },
        UiDirtyFlags::clean(),
    ));

    // Higher-z invisible overlay would block if visible, verifying Invisible rejection reason.
    let hidden_overlay = world.spawn((
        Parent(canvas),
        UiElement {
            z_index: 10,
            visible: false,
            ..UiElement::new(UiAnchor::TopLeft, [100.0, 100.0], [200.0, 200.0])
        },
        UiDirtyFlags::clean(),
    ));

    // Highest visible overlay has raycast_target disabled.
    let passthrough_label = world.spawn((
        Parent(canvas),
        UiElement {
            z_index: 5,
            raycast_target: false,
            ..UiElement::new(UiAnchor::TopLeft, [100.0, 100.0], [200.0, 200.0])
        },
        UiDirtyFlags::clean(),
    ));

    // Small button at [20..44, 20..44] with 12px touch slop expanding hit bounds to [8..56, 8..56].
    let slop_button = world.spawn((
        Parent(canvas),
        UiElement {
            z_index: 2,
            hit_test_padding: [12.0; 4],
            ..UiElement::new(UiAnchor::TopLeft, [32.0, 32.0], [24.0, 24.0])
        },
        UiDirtyFlags::clean(),
    ));

    let mut tracker = UiDirtyTracker::new();
    tracker.mark_dirty(
        &mut world,
        slop_button,
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TransformChanged,
    );
    tracker.mark_dirty(
        &mut world,
        slop_button,
        UiDirtyFlags {
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TextChanged,
    );

    let layout = solve_layout(&world, canvas);
    let mut trace = UiInspectorTrace::new();
    trace.record_dirty_snapshot(&tracker, layout.ordered_entities());

    assert_eq!(
        trace.dirty_reasons_for(slop_button),
        &[DirtyReason::TransformChanged, DirtyReason::TextChanged]
    );
    assert_eq!(
        trace.dirty_reasons_for(canvas),
        &[DirtyReason::TransformChanged]
    );

    // Pointer at (12, 12) lies outside visual [20..44] but inside 12px touch slop [8..56]!
    let hit = trace.record_hit_test(&world, &layout, [12.0, 12.0]);
    assert_eq!(hit, Some(slop_button));
    assert_eq!(trace.last_hit_entity, Some(slop_button));

    // Verify front-to-back trace stopped at slop_button after logging exact rejection causes.
    assert_eq!(trace.last_hit_test_path.len(), 3);
    assert_eq!(trace.last_hit_test_path[0].entity, hidden_overlay);
    assert_eq!(
        trace.last_hit_test_path[0].rejection_reason,
        Some(UiHitTestRejectReason::Invisible)
    );
    assert_eq!(trace.last_hit_test_path[1].entity, passthrough_label);
    assert_eq!(
        trace.last_hit_test_path[1].rejection_reason,
        Some(UiHitTestRejectReason::RaycastDisabled)
    );
    assert_eq!(trace.last_hit_test_path[2].entity, slop_button);
    assert!(trace.last_hit_test_path[2].matched);
    assert_eq!(trace.last_hit_test_path[2].rejection_reason, None);
    let _ = back_panel;
}

#[test]
fn test_inspector_trace_rejects_nan_pointer_and_collapsed_zero_nodes_safely() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let collapsed = world.spawn((
        Parent(canvas),
        UiElement::new(UiAnchor::TopLeft, [50.0, 50.0], [0.0, 0.0]),
    ));

    let layout = solve_layout(&world, canvas);
    let mut trace = UiInspectorTrace::new();

    // Collapsed 0x0 node cannot match pointer at its exact center.
    let miss_collapsed = trace.record_hit_test(&world, &layout, [50.0, 50.0]);
    assert_eq!(miss_collapsed, None);
    assert!(trace.last_hit_test_path.iter().any(|p| {
        p.entity == collapsed
            && p.rejection_reason == Some(UiHitTestRejectReason::NonFiniteOrCollapsedBounds)
    }));

    // Non-finite pointer clears prior match and returns None without panicking.
    let miss_nan = trace.record_hit_test(&world, &layout, [f32::NAN, 10.0]);
    assert_eq!(miss_nan, None);
    assert!(trace.last_hit_test_path.is_empty());
    assert_eq!(trace.last_hit_entity, None);
}
