// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Tests for `PanZoomScope` Graph Edges, Wireframes, Framing & Box Selection
//!
//! Verifies bidirectional parallel arrow separation, self-loop geometry safety,
//! click hit-testing, rubber-band box-select lifecycle across press/drag/release,
//! `fit_bounds` framing center invariants, and malformed/NaN/zero-area fault injection.

use super::{
    BoxSelectSpec, PanZoomBoxSpec, PanZoomSpec, PanZoomTransform, TransitionArrowSpec,
    canonicalize_virtual_rect, compute_transition_edge_geometry, rects_overlap_virtual,
};
use crate::declarative::scope::UiScope;
use irisui_core::{MouseButton, Point, Rect, Size, UiEvent, UiTag, UiTree};

#[test]
fn test_bidirectional_transition_edges_separate_perpendicularly_and_self_loop_is_finite() {
    let tf = PanZoomTransform::compute(
        Rect::new(0.0, 0.0, 1000.0, 700.0),
        Size::new(1000.0, 700.0),
        0.0,
        1.0,
        [0.0, 0.0],
    );

    let forward = compute_transition_edge_geometry(&tf, [200.0, 300.0], [500.0, 300.0], 10.0, 8.0);
    let reverse = compute_transition_edge_geometry(&tf, [500.0, 300.0], [200.0, 300.0], 10.0, 8.0);

    assert!(!forward.is_self_loop);
    assert!(!reverse.is_self_loop);
    // Perpendicular offsets for opposite directions must lie on opposite sides of Y = 300
    assert!(forward.midpoint.y > 305.0);
    assert!(reverse.midpoint.y < 295.0);
    assert!((forward.midpoint.x - 350.0).abs() < 1e-3);
    assert!((reverse.midpoint.x - 350.0).abs() < 1e-3);

    // Degenerate zero-length self-loop + NaN fault injection must never emit NaN/Inf
    let self_loop = compute_transition_edge_geometry(&tf, [400.0, 250.0], [400.0, 250.0], 0.0, 8.0);
    assert!(self_loop.is_self_loop);
    assert!(self_loop.midpoint.y < 250.0);

    let nan_edge = compute_transition_edge_geometry(
        &tf,
        [f32::NAN, f32::INFINITY],
        [f32::NEG_INFINITY, f32::NAN],
        f32::NAN,
        f32::NAN,
    );
    assert!(nan_edge.start.x.is_finite() && nan_edge.tip.y.is_finite());
}

#[test]
fn test_fit_bounds_centers_target_box_and_handles_degenerate_inputs() {
    let vp = Rect::new(0.0, 0.0, 800.0, 600.0);
    let virtual_size = Size::new(1600.0, 1200.0);
    let bounds = [1000.0, 800.0, 1400.0, 1000.0];

    let (zoom, pan) = PanZoomTransform::fit_bounds(vp, virtual_size, 20.0, bounds, 40.0, 0.25, 4.0);
    let framed = PanZoomTransform::compute(vp, virtual_size, 20.0, zoom, pan);

    let framed_center = framed.virtual_to_screen(Point::new(1200.0, 900.0));
    assert!((framed_center.x - 400.0).abs() < 1.5);
    assert!((framed_center.y - 300.0).abs() < 1.5);

    // Negative / NaN inputs fall back safely to neutral 100% centered view
    let (safe_zoom, safe_pan) = PanZoomTransform::fit_bounds(
        Rect::ZERO,
        Size::ZERO,
        0.0,
        [f32::NAN, 0.0, 100.0, 100.0],
        f32::NAN,
        0.2,
        3.0,
    );
    assert_eq!(safe_zoom, 1.0);
    assert_eq!(safe_pan, [0.0, 0.0]);
}

#[test]
fn test_transition_arrow_click_and_marquee_box_select_lifecycle() {
    const VP_TAG: u64 = UiTag::from_str("test.graph.vp").raw();
    const CANVAS_TAG: u64 = UiTag::from_str("test.graph.canvas").raw();
    const BOX_SELECT_TAG: u64 = UiTag::from_str("test.graph.box_select").raw();
    const ARROW_TAG: u64 = UiTag::from_str("test.graph.arrow").raw();
    const NODE_TAG: u64 = UiTag::from_str("test.graph.node").raw();

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 900.0, 600.0);
    let mut zoom = 1.0;
    let mut pan_offset = [0.0, 0.0];
    let mut select_anchor = None;
    let mut arrow_clicked = false;
    let mut last_marquee = None;

    // Frame 1: initial layout emission
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("Host").bounds(panel_rect).show(|p| {
            p.pan_zoom_viewport(
                PanZoomSpec::new(
                    VP_TAG,
                    CANVAS_TAG,
                    Size::new(900.0, 600.0),
                    &mut zoom,
                    &mut pan_offset,
                ),
                |pz| {
                    pz.box_select(BoxSelectSpec::new(BOX_SELECT_TAG, &mut select_anchor));
                    pz.draggable_box(PanZoomBoxSpec::new(
                        "NodeA",
                        NODE_TAG,
                        [80.0, 80.0, 200.0, 150.0],
                        false,
                    ));
                    pz.draw_transition_arrow(
                        TransitionArrowSpec::new(ARROW_TAG, [200.0, 115.0], [500.0, 115.0])
                            .badge("2", irisui_core::Color::rgba(0.2, 0.6, 0.9, 0.9)),
                    );
                    pz.draw_triangle_virtual(
                        [[100.0, 250.0], [300.0, 250.0], [200.0, 420.0]],
                        irisui_core::Color::CYAN,
                        1.5,
                    );
                },
            );
        });
        scope.finish_layout(panel_rect);
    }

    // 1. Click transition midpoint badge
    let arrow_rect = tree
        .tag_rects
        .get(&ARROW_TAG)
        .copied()
        .expect("arrow hitbox");
    let mid = Point::new(
        arrow_rect.x + arrow_rect.width * 0.5,
        arrow_rect.y + arrow_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: mid });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: mid,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: mid,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("Host").bounds(panel_rect).show(|p| {
            p.pan_zoom_viewport(
                PanZoomSpec::new(
                    VP_TAG,
                    CANVAS_TAG,
                    Size::new(900.0, 600.0),
                    &mut zoom,
                    &mut pan_offset,
                ),
                |pz| {
                    pz.draw_transition_arrow(TransitionArrowSpec::new(
                        ARROW_TAG,
                        [200.0, 115.0],
                        [500.0, 115.0],
                    ))
                    .on_click(|| arrow_clicked = true);
                },
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        arrow_clicked,
        "Clicking transition arrow midpoint must trigger on_click"
    );
    tree.clear_frame_clicks();

    // 2. Re-emit box_select below and drag across empty canvas to release
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("Host").bounds(panel_rect).show(|p| {
            p.pan_zoom_viewport(
                PanZoomSpec::new(
                    VP_TAG,
                    CANVAS_TAG,
                    Size::new(900.0, 600.0),
                    &mut zoom,
                    &mut pan_offset,
                ),
                |pz| {
                    pz.box_select(BoxSelectSpec::new(BOX_SELECT_TAG, &mut select_anchor));
                },
            );
        });
        scope.finish_layout(panel_rect);
    }
    let area_rect = tree
        .tag_rects
        .get(&BOX_SELECT_TAG)
        .copied()
        .expect("box area");
    let start_pt = Point::new(area_rect.x + 20.0, area_rect.y + 20.0);
    let drag_pt = Point::new(area_rect.x + 220.0, area_rect.y + 180.0);
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: start_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: start_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: drag_pt });

    // During active drag: anchor captured and active_virtual_rect emitted
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("Host").bounds(panel_rect).show(|p| {
            p.pan_zoom_viewport(
                PanZoomSpec::new(
                    VP_TAG,
                    CANVAS_TAG,
                    Size::new(900.0, 600.0),
                    &mut zoom,
                    &mut pan_offset,
                ),
                |pz| {
                    pz.box_select(BoxSelectSpec::new(BOX_SELECT_TAG, &mut select_anchor))
                        .on_drag_rect(|r| last_marquee = Some(r));
                },
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert!(last_marquee.is_some());
    assert!(select_anchor.is_some());

    // Release pointer -> committed_virtual_rect fires and anchor resets cleanly
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: drag_pt,
    });
    let mut committed = None;
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("Host").bounds(panel_rect).show(|p| {
            p.pan_zoom_viewport(
                PanZoomSpec::new(
                    VP_TAG,
                    CANVAS_TAG,
                    Size::new(900.0, 600.0),
                    &mut zoom,
                    &mut pan_offset,
                ),
                |pz| {
                    pz.box_select(BoxSelectSpec::new(BOX_SELECT_TAG, &mut select_anchor))
                        .on_selection_end(|r| committed = Some(r));
                },
            );
        });
        scope.finish_layout(panel_rect);
    }
    let rect = committed.expect("Committed marquee rectangle must be reported on release");
    assert!(rects_overlap_virtual(rect, [80.0, 80.0, 200.0, 150.0]));
    assert!(select_anchor.is_none());

    let nan_rect =
        canonicalize_virtual_rect(Point::new(f32::NAN, 10.0), Point::new(50.0, f32::INFINITY));
    assert!(nan_rect.iter().all(|v| v.is_finite()));
}
