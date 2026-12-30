// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic unit tests for [`GradientEditor`], clickable stop insertion, drag reordering,
//! right-click deletion with `min_stops`, HDR preservation, and malformed-input clamping.

use irisui_core::canvas::CanvasPrimitive;
use irisui_core::{Color, MouseButton, Point, Rect, UiEvent, UiTree, WidgetRole};

use crate::declarative::scope::UiScope;
use crate::declarative::widget::gradient_editor::{
    GradientEditor, GradientEditorState, GradientEditorStop, hit_test_stop, sample_gradient,
    sanitize_and_sort_stops, stop_t_to_x, x_to_stop_t,
};

#[test]
fn test_gradient_editor_zero_children_and_hdr_sampling() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let tag = 0x6D01_0001;
    let mut stops = vec![
        GradientEditorStop::new(0.0, [4.0, 0.0, 0.0, 1.0]),
        GradientEditorStop::new(1.0, [0.0, 2.0, 0.0, 0.0]),
    ];
    let mut state = GradientEditorState::default();

    let resp = {
        let mut scope = UiScope::new(&mut tree, root);
        scope.add(GradientEditor::new(&mut stops, &mut state).tag(tag))
    };

    assert!(!resp.changed());
    let node = tree.get(resp.id).expect("gradient canvas node");
    assert_eq!(node.role, WidgetRole::ImmediateCanvas);
    assert!(node.children.is_empty());

    // HDR RGB values must interpolate linearly without clamping above 1.0; alpha stays in [0, 1].
    let mid = sample_gradient(&stops, 0.5);
    assert!((mid[0] - 2.0).abs() < 1e-5);
    assert!((mid[1] - 1.0).abs() < 1e-5);
    assert!((mid[2] - 0.0).abs() < 1e-5);
    assert!((mid[3] - 0.5).abs() < 1e-5);
}

#[test]
fn test_gradient_editor_click_inserts_sampled_stop_drag_reorders_and_delete() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let tag = 0x6D01_0002;
    let mut stops = vec![
        GradientEditorStop::new(0.0, [1.0, 0.0, 0.0, 1.0]),
        GradientEditorStop::new(1.0, [0.0, 0.0, 1.0, 0.2]),
    ];
    let mut state = GradientEditorState::default();

    // First frame registers node.
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
    }
    let id = tree.find_node_by_tag(tag).expect("gradient node");
    let rect = Rect::new(100.0, 50.0, 212.0, 39.0);
    if let Some(node) = tree.get_mut(id) {
        // Horizontal ramp after 6px padding spans x = [106.0, 306.0] (width = 200.0).
        node.computed_rect = rect;
    }
    tree.tag_rects.insert(tag, rect);

    // Click at ramp midpoint (x = 206.0 => t = 0.5) inserts a new sampled stop.
    tree.event_state.frame_clicked_tag = Some(tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(206.0, 60.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert!(resp.changed());
        assert!(resp.committed());
        assert_eq!(stops.len(), 3);
        assert_eq!(state.selected_stop, Some(1));
        assert!((stops[1].t - 0.5).abs() < 1e-3);
        assert!((stops[1].color[0] - 0.5).abs() < 1e-3);
        assert!((stops[1].color[2] - 0.5).abs() < 1e-3);
        assert!((stops[1].color[3] - 0.6).abs() < 1e-3);
    }
    tree.event_state.frame_clicked_tag = None;

    // Drag stop 0 (t = 0.0 => x = 106.0) strictly past stop 1 (t = 0.5) to t = 0.8 (x = 266.0).
    tree.event_state.pointer_capture = Some(id);
    tree.event_state.pointer_capture_tag = Some(tag);
    tree.event_state.last_pointer_pos = Some(Point::new(106.0, 78.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert_eq!(state.dragging_stop, Some(0));
    }

    tree.event_state.last_pointer_pos = Some(Point::new(266.0, 78.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert!(resp.changed());
        assert_eq!(state.dragging_stop, Some(1));
        assert!((stops[0].t - 0.5).abs() < 1e-3);
        assert!((stops[1].t - 0.8).abs() < 1e-3);
        assert!((stops[1].color[0] - 1.0).abs() < 1e-3);
    }

    // Release commits drag boundary.
    tree.event_state.pointer_capture = None;
    tree.event_state.pointer_capture_tag = None;
    tree.event_state.frame_drag_released_tag = Some(tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert!(resp.committed());
        assert_eq!(state.dragging_stop, None);
    }
    tree.event_state.frame_drag_released_tag = None;

    // Right-click stop 0 (now at t = 0.5 => x = 206.0) deletes down to min_stops = 2; a second right-click is rejected.
    tree.event_state.frame_secondary_clicked_tag = Some(tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(206.0, 78.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert!(resp.changed());
        assert_eq!(stops.len(), 2);
    }
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(2)
                .tag(tag),
        );
        assert!(!resp.changed());
        assert_eq!(stops.len(), 2);
    }
}

#[test]
fn test_gradient_editor_negative_and_malformed_inputs_clamped() {
    let mut stops = vec![
        GradientEditorStop::new(f32::NAN, [-1.0, f32::NAN, f32::INFINITY, 2.5]),
        GradientEditorStop::new(1.8, [0.2, 0.3, -0.4, -0.9]),
    ];
    sanitize_and_sort_stops(&mut stops);
    for stop in &stops {
        assert!(stop.t.is_finite() && (0.0..=1.0).contains(&stop.t));
        assert!(stop.color[0] >= 0.0 && stop.color[0].is_finite());
        assert!(stop.color[1] >= 0.0 && stop.color[1].is_finite());
        assert!(stop.color[2] >= 0.0 && stop.color[2].is_finite());
        assert!((0.0..=1.0).contains(&stop.color[3]));
    }

    // Empty gradient returns opaque white safely.
    assert_eq!(sample_gradient(&[], f32::NAN), [1.0, 1.0, 1.0, 1.0]);

    // Zero-width ramp never returns NaN.
    let zero_bar = Rect::new(20.0, 10.0, 0.0, 20.0);
    assert_eq!(x_to_stop_t(f32::NAN, zero_bar), 0.0);
    assert_eq!(stop_t_to_x(f32::INFINITY, zero_bar), 20.0);
}

#[test]
fn test_gradient_editor_srgb_exact_strips_opaque_skip_checker_and_edge_cases() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut stops = vec![
        GradientEditorStop::new(0.0, [0.5, 0.0, 0.0, 1.0]),
        GradientEditorStop::new(1.0, [0.5, 0.0, 0.0, 1.0]),
    ];
    let mut state = GradientEditorState::default();

    // Opaque ramp with show_alpha_bar(false) must skip checkerboard quads and emit exact 8 strips.
    let resp = {
        let mut scope = UiScope::new(&mut tree, root);
        scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 20.0)
                .segments(8)
                .show_alpha_bar(false)
                .tag(0x6D01_0010),
        )
    };
    let prims = tree.canvas_primitives(resp.id).expect("gradient prims");
    // Expected: 8 strip rects + 1 Border + 2 stop tab StyledRects = 11 primitives (0 checkerboard!).
    assert_eq!(prims.len(), 11);

    let expected_srgb = Color::rgba(0.5, 0.0, 0.0, 1.0).to_srgb();
    let first_strip = match &prims[0] {
        CanvasPrimitive::Rect { rect, color, .. } => (*rect, *color),
        other => panic!("expected first strip rect, got {other:?}"),
    };
    let last_strip = match &prims[7] {
        CanvasPrimitive::Rect { rect, .. } => *rect,
        other => panic!("expected last strip rect, got {other:?}"),
    };
    assert!(
        (first_strip.1.r - expected_srgb.r).abs() < 1e-4,
        "linear 0.5 must be sRGB-encoded to avoid double-gamma darkening"
    );
    // Ramp spans x = [6.0, 206.0] (padding 6px on both sides); zero overhang past 206.0.
    assert!((first_strip.0.x - 6.0).abs() < 1e-4);
    assert!((last_strip.x + last_strip.width - 206.0).abs() < 1e-4);

    // Two untagged sibling GradientEditors in the same scope must receive distinct tags.
    let (g1, g2) = {
        let mut scope = UiScope::new(&mut tree, root);
        let a = scope.add(GradientEditor::new(&mut stops, &mut state));
        let b = scope.add(GradientEditor::new(&mut stops, &mut state));
        (a, b)
    };
    assert_ne!(tree.get(g1.id).unwrap().tag, tree.get(g2.id).unwrap().tag);

    // hit_test_stop enforces vertical bounds and exact horizontal radius.
    let bar = Rect::new(10.0, 20.0, 100.0, 20.0);
    assert_eq!(
        hit_test_stop(&stops, Point::new(19.0, 30.0), bar, 9.0),
        Some(0)
    );
    assert_eq!(
        hit_test_stop(&stops, Point::new(19.5, 30.0), bar, 9.0),
        None
    );
    assert_eq!(
        hit_test_stop(&stops, Point::new(10.0, 80.0), bar, 9.0),
        None
    );

    // Dispatch plain click must NOT leave dragging_stop stuck; min_stops = 0 deletes down to empty.
    let tag = 0x6D01_0011;
    let rect = Rect::new(0.0, 0.0, 212.0, 39.0);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(0)
                .tag(tag),
        );
    }
    let gid = tree.find_node_by_tag(tag).expect("gradient node");
    for id in [root, gid] {
        if let Some(n) = tree.get_mut(id) {
            n.computed_rect = rect;
        }
    }
    tree.tag_rects.insert(tag, rect);
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: Point::new(6.0, 30.0),
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: Point::new(6.0, 30.0),
    });
    {
        let mut scope = UiScope::new(&mut tree, root);
        let r = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(0)
                .tag(tag),
        );
        assert_eq!(state.dragging_stop, None);
        assert!(!r.committed());
        assert_eq!(r.selected_stop, Some(0));
    }
    tree.event_state.frame_secondary_clicked_tag = Some(tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(6.0, 30.0));
    stops.truncate(1);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let r = scope.add(
            GradientEditor::new(&mut stops, &mut state)
                .size(212.0, 22.0)
                .min_stops(0)
                .tag(tag),
        );
        assert!(r.changed());
        assert!(stops.is_empty());
    }
}
