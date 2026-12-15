// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::declarative::UiScope;
use irisui_core::canvas::CanvasPrimitive;
use irisui_core::{Color, DirtyFlags, Point, Rect, Size, UiTree, WidgetRole};

#[test]
fn test_immediate_canvas_zero_persistent_child_allocation() {
    let mut tree = UiTree::new();
    let root = tree.create_root().unwrap();

    let canvas_resp = {
        let mut ui = UiScope::new(&mut tree, root);
        ui.immediate_canvas(Size::new(200.0, 100.0), |canvas| {
            // High-frequency per-frame operations: 50 lines, 20 rects
            for i in 0..50 {
                let x = i as f32 * 4.0;
                canvas.draw_line(Point::new(x, 0.0), Point::new(x, 100.0), Color::RED, 1.0);
            }
            for i in 0..20 {
                let y = i as f32 * 5.0;
                canvas.fill_rect(Rect::new(10.0, y, 30.0, 4.0), Color::BLUE, 1.0);
            }
        })
    };

    let canvas_node = tree.get(canvas_resp.id).expect("Canvas node must exist");
    assert_eq!(canvas_node.role, WidgetRole::ImmediateCanvas);

    // Guaranteed ZERO persistent child nodes in UiTree
    assert!(
        canvas_node.children.is_empty(),
        "ImmediateCanvas must not allocate child nodes in UiTree for drawn primitives"
    );

    // Total nodes in arena must strictly be 2 (root + canvas container)
    assert_eq!(
        tree.len(),
        2,
        "Total tree node count must remain 2 despite 70 drawing commands"
    );

    // Volatile primitives must be recorded in UiTree buffer
    let primitives = tree
        .canvas_primitives(canvas_resp.id)
        .expect("Primitives should be recorded");
    assert_eq!(primitives.len(), 70);
}

#[test]
fn test_immediate_canvas_zero_layout_dirty_thrashing() {
    let mut tree = UiTree::new();
    let root = tree.create_root().unwrap();

    let canvas_resp = {
        let mut ui = UiScope::new(&mut tree, root);
        ui.immediate_canvas(Size::new(300.0, 150.0), |canvas| {
            canvas.fill_rect(Rect::new(0.0, 0.0, 100.0, 50.0), Color::WHITE, 0.0);
        })
    };

    // Simulate resolved layout and clean tree
    if let Some(node) = tree.get_mut(canvas_resp.id) {
        node.computed_rect = Rect::new(0.0, 0.0, 300.0, 150.0);
        node.dirty = DirtyFlags::empty();
    }
    if let Some(r) = tree.get_mut(root) {
        r.dirty = DirtyFlags::empty();
    }

    // Re-emit volatile primitives inside immediate canvas for next frame
    let prev_dirty = tree.get(canvas_resp.id).unwrap().dirty;
    assert_eq!(prev_dirty, DirtyFlags::empty());

    // Populate new primitives through ImmediateCanvas directly
    let bounds = Rect::new(0.0, 0.0, 300.0, 150.0);
    tree.clear_canvas_primitives_for(canvas_resp.id);
    let mut canvas = crate::canvas::ImmediateCanvas::new(&mut tree, canvas_resp.id, bounds);
    canvas.stroke_rect(Rect::new(10.0, 10.0, 80.0, 40.0), Color::GREEN, 2.0, 4.0);
    canvas.draw_line(
        Point::new(0.0, 0.0),
        Point::new(100.0, 100.0),
        Color::RED,
        1.5,
    );

    // Node dirty flags must STILL be empty (zero layout invalidation / thrashing)
    assert_eq!(
        tree.get(canvas_resp.id).unwrap().dirty,
        DirtyFlags::empty(),
        "Adding immediate canvas primitives must not mark the node dirty for Taffy layout"
    );

    // Primitives correctly updated
    let primitives = tree.canvas_primitives(canvas_resp.id).unwrap();
    assert_eq!(primitives.len(), 2);
    assert!(matches!(primitives[0], CanvasPrimitive::Border { .. }));
    assert!(matches!(primitives[1], CanvasPrimitive::Line { .. }));
}

#[test]
fn test_immediate_canvas_polyline_and_chart_polyline() {
    let mut tree = UiTree::new();
    let root = tree.create_root().unwrap();

    let canvas_resp = {
        let mut ui = UiScope::new(&mut tree, root);
        ui.immediate_canvas(Size::new(200.0, 80.0), |canvas| {
            // Polyline
            let points = [
                Point::new(0.0, 0.0),
                Point::new(10.0, 20.0),
                Point::new(20.0, 10.0),
                Point::new(30.0, 30.0),
            ];
            canvas.draw_polyline(&points, Color::WHITE, 2.0);

            // Chart curve
            let sample_data = [10.0, 20.0, 15.0, 40.0, 35.0, 50.0];
            canvas.draw_chart_polyline(
                |idx| sample_data.get(idx).copied(),
                sample_data.len(),
                60.0,
                10,
                |_val| Color::CYAN,
            );
        })
    };

    let primitives = tree
        .canvas_primitives(canvas_resp.id)
        .expect("Primitives must exist");

    // Polyline with 4 points generates 3 line segments
    let line_segments = primitives
        .iter()
        .filter(|p| matches!(p, CanvasPrimitive::Line { .. }))
        .count();
    assert!(line_segments >= 3);
}

#[test]
fn test_retained_update_canvas_by_tag_invalidation() {
    let mut tree = UiTree::new();
    let root = tree.create_root().unwrap();
    let canvas_tag = 0x8899_u64;

    let canvas_resp = {
        let mut ui = UiScope::new(&mut tree, root);
        ui.immediate_canvas_tagged(
            "LiveOscilloscope",
            canvas_tag,
            Size::new(240.0, 100.0),
            |canvas| {
                canvas.fill_rect(Rect::new(0.0, 0.0, 240.0, 100.0), Color::BLACK, 0.0);
            },
        )
    };

    // Simulate Taffy layout resolved bounds
    if let Some(node) = tree.get_mut(canvas_resp.id) {
        node.computed_rect = Rect::new(50.0, 120.0, 240.0, 100.0);
        node.dirty = irisui_core::DirtyFlags::empty();
        node.is_boundary = true;
    }
    tree.clear_dirty_boundaries();

    // Verify initial single primitive
    assert_eq!(tree.canvas_primitives(canvas_resp.id).unwrap().len(), 1);
    assert!(!tree.has_dirty_boundaries());

    // Retained update on next frame via update_canvas_by_tag
    let updated = crate::canvas::update_canvas_by_tag(&mut tree, canvas_tag, |canvas| {
        // Must receive actual resolved bounds
        assert_eq!(canvas.bounds(), Rect::new(50.0, 120.0, 240.0, 100.0));
        canvas.fill_rect(canvas.bounds(), Color::BLACK, 0.0);
        canvas.draw_line(
            Point::new(50.0, 170.0),
            Point::new(290.0, 170.0),
            Color::GREEN,
            2.0,
        );
    });
    assert!(updated);

    // Primitives should be exactly 2 (old primitive cleared)
    let primitives = tree.canvas_primitives(canvas_resp.id).unwrap();
    assert_eq!(primitives.len(), 2);
    assert!(matches!(primitives[0], CanvasPrimitive::Rect { .. }));
    assert!(matches!(primitives[1], CanvasPrimitive::Line { .. }));

    // Boundary must be dirty with PAINT flag, but ZERO layout dirty thrashing
    assert!(tree.dirty_boundaries().contains(&canvas_resp.id));
    let node_dirty = tree.get(canvas_resp.id).unwrap().dirty;
    assert!(node_dirty.contains(irisui_core::DirtyFlags::PAINT));
    assert!(!node_dirty.contains(irisui_core::DirtyFlags::LAYOUT));
}

#[test]
fn test_declarative_live_canvas_and_live_text_in_place_updates() {
    use crate::declarative::scope::LiveTextProps;

    let mut tree = UiTree::new();
    let root = tree.create_node();
    let _ = tree.set_root(root);

    let canvas_tag = 0xD001;
    let text_tag = 0xD002;
    {
        let mut ui = UiScope::new(&mut tree, root);
        assert!(!ui.has_live_nodes());
        ui.live_canvas_tagged("LiveGraph", canvas_tag, Size::new(120.0, 40.0), |c| {
            c.fill_rect(c.bounds(), Color::RED, 0.0);
        });
        ui.live_text(LiveTextProps::new(
            "LiveFps",
            text_tag,
            "60 FPS",
            12.0,
            Color::WHITE,
            irisui_core::Style::default(),
        ));
        assert!(ui.has_live_nodes());
        assert!(ui.has_live_tag(canvas_tag));
        assert!(ui.has_live_tag(text_tag));
    }

    let initial_count = tree.len();
    let _ = tree.take_live_refresh_flags();

    // Updating with identical text should not set needs_text_prepare
    {
        let mut ui = UiScope::new(&mut tree, root);
        assert!(!ui.update_live_text(text_tag, "60 FPS"));
        assert!(ui.update_live_canvas(canvas_tag, |c| {
            c.fill_rect(c.bounds(), Color::BLUE, 0.0);
        }));
    }
    assert_eq!(tree.len(), initial_count);
    assert_eq!(tree.take_live_refresh_flags(), (false, true));

    // Updating quadless live text sets needs_text_prepare without forcing needs_quad_reupload
    {
        let mut ui = UiScope::new(&mut tree, root);
        assert!(ui.update_live_text(text_tag, "120 FPS"));
    }
    assert_eq!(tree.take_live_refresh_flags(), (true, false));
    let text_node = tree.node_tagged(text_tag).unwrap();
    assert_eq!(text_node.text.as_deref(), Some("120 FPS"));
}
