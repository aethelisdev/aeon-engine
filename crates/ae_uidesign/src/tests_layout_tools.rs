// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-gate unit tests for `U5.1b`: `Anchors↔Corners` (`< 1e-4`), smart snapping guides,
//! zoom-adaptive rulers, `Alt` measure arrows, align/distribute, 8-point resize, and pivot ops.

use crate::anchors::{anchors_to_corners, corners_to_anchors, set_pivot_keep_rect};
use crate::layout_ops::{
    UiAlignOp, UiDistributeOp, UiResizeHandle, apply_resize_handle_delta, compute_align_updates,
    compute_distribute_updates, rotate_deg_delta,
};
use crate::snapping::{
    SnapAxis, compute_alt_measure_arrows, compute_ruler_ticks, compute_smart_snap,
};
use ae_ecs::World;
use ae_plugin_api::{UiAnchor, UiElement, UiRect};

fn assert_rect_eq(a: UiRect, b: UiRect, eps: f32) {
    assert!(
        (a.min_x - b.min_x).abs() < eps
            && (a.min_y - b.min_y).abs() < eps
            && (a.max_x - b.max_x).abs() < eps
            && (a.max_y - b.max_y).abs() < eps,
        "rect mismatch: {a:?} vs {b:?} (eps={eps})"
    );
}

#[test]
fn exit_gate_anchors_corners_round_trip_and_pivot_preservation() {
    let parent = UiRect::new(40.0, 20.0, 1320.0, 740.0);
    let orig = UiElement {
        pivot: [0.25, 0.75],
        ..UiElement::from_anchor(UiAnchor::Center, [33.5, -18.25], [240.0, 96.0])
    };
    let orig_rect = orig.compute_rect_in_parent(parent);

    let as_anchors = corners_to_anchors(&orig, parent);
    assert_eq!(as_anchors.anchored_position, [0.0, 0.0]);
    assert_eq!(as_anchors.size_delta, [0.0, 0.0]);
    assert_rect_eq(as_anchors.compute_rect_in_parent(parent), orig_rect, 1e-4);

    let back_to_corners = anchors_to_corners(&as_anchors, parent);
    assert_eq!(back_to_corners.anchor_min, back_to_corners.anchor_max);
    assert_rect_eq(
        back_to_corners.compute_rect_in_parent(parent),
        orig_rect,
        1e-4,
    );

    let moved_pivot = set_pivot_keep_rect(&orig, [0.0, 1.0], parent);
    assert_eq!(moved_pivot.pivot, [0.0, 1.0]);
    assert_rect_eq(moved_pivot.compute_rect_in_parent(parent), orig_rect, 1e-4);

    // Negative boundary: collapsed parent leaves element unchanged without NaN.
    let collapsed = corners_to_anchors(&orig, UiRect::new(0.0, 0.0, 0.0, 100.0));
    assert_eq!(collapsed, orig);
}

#[test]
fn exit_gate_smart_snap_rulers_and_alt_measure_arrows() {
    let parent = UiRect::new(0.0, 0.0, 800.0, 600.0);
    let sibling = UiRect::new(200.0, 100.0, 320.0, 160.0);
    // Moving rect left edge at 203 is within 6px of sibling left edge 200; top edge at 98 is within 6px of 100.
    let moving = UiRect::new(203.0, 98.0, 303.0, 148.0);
    let snap = compute_smart_snap(moving, parent, &[sibling], 6.0, None);
    assert!((snap.delta[0] + 3.0).abs() < 1e-4);
    assert!((snap.delta[1] - 2.0).abs() < 1e-4);
    assert!(
        snap.guides
            .iter()
            .any(|g| g.axis == SnapAxis::VerticalX && (g.pos_px - 200.0).abs() < 1e-4)
    );
    assert!(
        snap.guides
            .iter()
            .any(|g| g.axis == SnapAxis::HorizontalY && (g.pos_px - 100.0).abs() < 1e-4)
    );

    // Negative threshold / NaN disables snapping safely.
    let no_snap = compute_smart_snap(moving, parent, &[sibling], f32::NAN, Some(8.0));
    assert_eq!(no_snap.delta, [0.0, 0.0]);
    assert!(no_snap.guides.is_empty());

    // Ruler ticks scale cleanly and reject zero/NaN zoom.
    let ticks = compute_ruler_ticks(1000.0, 1.0);
    assert!(ticks.iter().any(|t| t.is_major && t.label_value == 100));
    assert!(compute_ruler_ticks(1000.0, 0.0).is_empty());
    assert!(compute_ruler_ticks(f32::NAN, 1.0).is_empty());

    // Alt measurement arrows for enclosing parent produce 4 perpendicular insets.
    let inner = UiRect::new(50.0, 60.0, 250.0, 160.0);
    let parent_arrows = compute_alt_measure_arrows(inner, parent);
    assert_eq!(parent_arrows.len(), 4);
    assert!((parent_arrows[0].distance_px - 50.0).abs() < 1e-4);
    assert!((parent_arrows[1].distance_px - 550.0).abs() < 1e-4);

    // Sibling clearance arrow measures horizontal gap of 40px.
    let sib_right = UiRect::new(290.0, 60.0, 390.0, 160.0);
    let gap_arrows = compute_alt_measure_arrows(inner, sib_right);
    assert_eq!(gap_arrows.len(), 1);
    assert!(!gap_arrows[0].vertical);
    assert!((gap_arrows[0].distance_px - 40.0).abs() < 1e-4);
}

#[test]
fn exit_gate_align_distribute_resize_and_rotation_snap() {
    let parent = UiRect::new(0.0, 0.0, 1000.0, 600.0);
    let mut world = World::new();
    let e0 = world.spawn(());
    let e1 = world.spawn(());
    let e2 = world.spawn(());
    let el0 = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [50.0, 20.0], [100.0, 40.0])
    };
    let el1 = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [260.0, 80.0], [100.0, 40.0])
    };
    let el2 = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [650.0, 140.0], [100.0, 40.0])
    };
    let items = [(e0, el0), (e1, el1), (e2, el2)];

    let aligned = compute_align_updates(&items, UiAlignOp::Left, parent);
    for (_, el) in &aligned {
        assert!((el.compute_rect_in_parent(parent).min_x - 50.0).abs() < 1e-4);
    }

    let aligned_bottom = compute_align_updates(&items, UiAlignOp::Bottom, parent);
    for (_, el) in &aligned_bottom {
        assert!((el.compute_rect_in_parent(parent).max_y - 180.0).abs() < 1e-4);
    }

    // Horizontal distribute across [50..750] (700px span, 300px total width) => 200px gaps.
    let dist_h = compute_distribute_updates(&items, UiDistributeOp::Horizontal, parent);
    let r1 = dist_h[1].1.compute_rect_in_parent(parent);
    assert!((r1.min_x - 350.0).abs() < 1e-4);
    assert!(compute_distribute_updates(&items[..2], UiDistributeOp::Horizontal, parent).is_empty());

    // 8-point resize dragging TopLeft pins BottomRight exactly and enforces min_size.
    let before = el0.compute_rect_in_parent(parent);
    let resized = apply_resize_handle_delta(
        &el0,
        UiResizeHandle::TopLeft,
        [-20.0, -10.0],
        parent,
        [24.0, 24.0],
    );
    let after = resized.compute_rect_in_parent(parent);
    assert!((after.max_x - before.max_x).abs() < 1e-4);
    assert!((after.max_y - before.max_y).abs() < 1e-4);
    assert!((after.min_x - 30.0).abs() < 1e-4);
    assert!((after.min_y - 10.0).abs() < 1e-4);

    let clamped = apply_resize_handle_delta(
        &el0,
        UiResizeHandle::TopLeft,
        [500.0, 500.0],
        parent,
        [24.0, 24.0],
    );
    assert!((clamped.compute_rect_in_parent(parent).width() - 24.0).abs() < 1e-4);
    assert!((rotate_deg_delta(170.0, 23.0, Some(15.0)) - (-165.0)).abs() < 1e-4);
}
