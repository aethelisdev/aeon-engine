// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic unit tests for [`CurveEditor`], keyframe dragging, resort tracking,
//! preset application, Hermite/linear golden sampling, and malformed-input clamping.

use irisui_core::canvas::CanvasPrimitive;
use irisui_core::{MouseButton, Point, Rect, UiEvent, UiTree, WidgetRole};

use crate::declarative::scope::UiScope;
use crate::declarative::types::combine_seeds;
use crate::declarative::widget::curve_editor::{
    CurveEditor, CurveEditorKey, CurveEditorState, CurvePreset, canvas_to_key, hit_test_key,
    key_to_canvas, sample_curve, sanitize_and_sort_keys,
};

#[test]
fn test_curve_editor_zero_persistent_children_and_golden_presets() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let mut keys = vec![CurveEditorKey::new(0.0, 1.0), CurveEditorKey::new(1.0, 0.2)];
    let mut state = CurveEditorState::default();
    let base_tag = 0xCE01_0001;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(200.0, 100.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert!(!resp.changed());
        assert!(!resp.committed());
    }

    let canvas_id = tree
        .find_node_by_tag(combine_seeds(base_tag, 1))
        .expect("curve canvas node must exist");
    let canvas_node = tree.get(canvas_id).expect("canvas node lookup");
    assert_eq!(canvas_node.role, WidgetRole::ImmediateCanvas);
    assert!(canvas_node.children.is_empty());
    assert!(!tree.canvas_primitives(canvas_id).unwrap_or(&[]).is_empty());

    // Golden reference values for Bell and EaseInOut presets on [0.0, 2.0].
    CurvePreset::Bell.apply(0.0, 2.0, &mut keys);
    assert_eq!(keys.len(), 3);
    assert!((sample_curve(&keys, 0.0, 0.0, 2.0) - 0.0).abs() < 1e-5);
    assert!((sample_curve(&keys, 0.5, 0.0, 2.0) - 2.0).abs() < 1e-5);
    assert!((sample_curve(&keys, 1.0, 0.0, 2.0) - 0.0).abs() < 1e-5);

    CurvePreset::EaseInOut.apply(0.0, 1.0, &mut keys);
    // Smoothstep Hermite with zero endpoint tangents evaluates to 0.5 at t = 0.5 and 0.15625 at t = 0.25.
    assert!((sample_curve(&keys, 0.25, 0.0, 1.0) - 0.15625).abs() < 1e-4);
    assert!((sample_curve(&keys, 0.5, 0.0, 1.0) - 0.5).abs() < 1e-4);
    assert!((sample_curve(&keys, 0.75, 0.0, 1.0) - 0.84375).abs() < 1e-4);
}

#[test]
fn test_curve_editor_drag_tracks_key_across_resort_and_commits_on_release() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let base_tag = 0xCE01_0002;
    let canvas_tag = combine_seeds(base_tag, 1);

    let mut keys = vec![CurveEditorKey::new(0.2, 0.5), CurveEditorKey::new(0.7, 0.8)];
    let mut state = CurveEditorState::default();

    // First frame establishes node and computed rect.
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
    }
    let canvas_id = tree.find_node_by_tag(canvas_tag).expect("canvas node");
    let rect = Rect::new(100.0, 100.0, 216.0, 116.0);
    if let Some(node) = tree.get_mut(canvas_id) {
        // Plot area after 8px padding is (108..308, 108..208) => 200x100.
        node.computed_rect = rect;
    }
    tree.tag_rects.insert(canvas_tag, rect);

    // Grab the first key at t = 0.2, value = 0.5 => (148, 158) and drag it past the second key to t = 0.9, v = 0.2 => (288, 188).
    tree.event_state.pointer_capture = Some(canvas_id);
    tree.event_state.pointer_capture_tag = Some(canvas_tag);
    tree.event_state.last_pointer_pos = Some(Point::new(148.0, 158.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert_eq!(state.dragging_key, Some(0));
    }

    tree.event_state.last_pointer_pos = Some(Point::new(288.0, 188.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert!(resp.changed());
        // After sorting, the dragged key moved past index 1 (t=0.7) and must now be tracked at index 1.
        assert_eq!(state.dragging_key, Some(1));
        assert!((keys[0].t - 0.7).abs() < 1e-4);
        assert!((keys[1].t - 0.9).abs() < 1e-3);
        assert!((keys[1].value - 0.2).abs() < 1e-3);
    }

    // Release commits the undo boundary and clears active drag state.
    tree.event_state.pointer_capture = None;
    tree.event_state.pointer_capture_tag = None;
    tree.event_state.frame_drag_released_tag = Some(canvas_tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert!(resp.committed());
        assert_eq!(state.dragging_key, None);
    }
}

#[test]
fn test_curve_editor_insert_delete_min_keys_and_preset_button() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let base_tag = 0xCE01_0003;
    let canvas_tag = combine_seeds(base_tag, 1);

    let mut keys = vec![CurveEditorKey::new(0.0, 1.0)];
    let mut state = CurveEditorState::default();

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .min_keys(1)
                .tag(base_tag),
        );
    }
    let canvas_id = tree.find_node_by_tag(canvas_tag).expect("canvas node");
    let rect = Rect::new(0.0, 0.0, 216.0, 116.0);
    if let Some(node) = tree.get_mut(canvas_id) {
        node.computed_rect = rect;
    }
    tree.tag_rects.insert(canvas_tag, rect);

    // Secondary-click at t = 0.0, v = 1.0 must NOT delete below min_keys = 1.
    tree.event_state.frame_secondary_clicked_tag = Some(canvas_tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(8.0, 8.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .min_keys(1)
                .tag(base_tag),
        );
        assert!(!resp.changed());
        assert_eq!(keys.len(), 1);
    }
    tree.event_state.frame_secondary_clicked_tag = None;

    // Double-click at midpoint (108, 58) inserts key (0.5, 0.5).
    tree.event_state.frame_double_clicked_tag = Some(canvas_tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(108.0, 58.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .min_keys(1)
                .tag(base_tag),
        );
        assert!(resp.changed());
        assert!(resp.committed());
        assert_eq!(keys.len(), 2);
        assert!((keys[1].t - 0.5).abs() < 1e-3);
        assert!((keys[1].value - 0.5).abs() < 1e-3);
    }
    tree.event_state.frame_double_clicked_tag = None;

    // Right-click on the newly inserted key deletes it cleanly.
    tree.event_state.frame_secondary_clicked_tag = Some(canvas_tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(108.0, 58.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .min_keys(1)
                .tag(base_tag),
        );
        assert!(resp.changed());
        assert!(resp.committed());
        assert_eq!(keys.len(), 1);
    }
    tree.event_state.frame_secondary_clicked_tag = None;

    // Clicking the LinearTaper preset button (index 1 => base_tag + 101) applies Taper.
    tree.event_state.frame_clicked_tag = Some(combine_seeds(base_tag, 101));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .value_range(0.0, 3.0)
                .tag(base_tag),
        );
        assert_eq!(resp.applied_preset, Some(CurvePreset::LinearTaper));
        assert!(resp.committed());
        assert_eq!(keys.len(), 2);
        assert!((keys[0].value - 3.0).abs() < 1e-5);
        assert!((keys[1].value - 0.0).abs() < 1e-5);
    }
}

#[test]
fn test_curve_editor_negative_and_malformed_inputs_clamped() {
    // Non-finite keys, out-of-range values, negative sizes, inverted range, and collapsed 0x0 rect.
    let mut keys = vec![
        CurveEditorKey::with_tangents(f32::NAN, f32::INFINITY, f32::NAN, -f32::INFINITY),
        CurveEditorKey::new(-2.0, -5.0),
        CurveEditorKey::new(3.0, 99.0),
    ];
    sanitize_and_sort_keys(&mut keys, 2.0, 0.0);
    for key in &keys {
        assert!(key.t.is_finite() && (0.0..=1.0).contains(&key.t));
        assert!(key.value.is_finite() && (0.0..=2.0).contains(&key.value));
        assert!(key.in_tangent.is_finite() && key.out_tangent.is_finite());
    }

    // Empty curve returns 1.0 clamped to [min_val, max_val] for non-negative ranges,
    // and 0.0 when the plot range spans zero (e.g. twist curves).
    assert!((sample_curve(&[], f32::NAN, 0.0, 4.0) - 1.0).abs() < 1e-5);
    assert!((sample_curve(&[], f32::NAN, 0.0, 0.5) - 0.5).abs() < 1e-5);
    assert!((sample_curve(&[], 0.5, -12.56, 12.56) - 0.0).abs() < 1e-5);

    // Collapsed 0x0 plot never produces NaN.
    let zero_plot = Rect::new(10.0, 20.0, 0.0, 0.0);
    let (t, v) = canvas_to_key(Point::new(f32::NAN, -100.0), zero_plot, 0.0, 2.0);
    assert_eq!(t, 0.0);
    assert_eq!(v, 0.0);
    let pt = key_to_canvas(f32::INFINITY, f32::NAN, zero_plot, 5.0, 5.0);
    assert!(pt.x.is_finite() && pt.y.is_finite());
}

#[test]
fn test_curve_editor_dispatch_lifecycle_no_stuck_drag_and_right_click_guard() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let base_tag = 0xCE01_0010;
    let canvas_tag = combine_seeds(base_tag, 1);
    let rect = Rect::new(0.0, 0.0, 216.0, 116.0);
    let mut keys = vec![CurveEditorKey::new(0.5, 0.5)];
    let mut state = CurveEditorState::default();

    // Seed retained node and bounds (center key at (108, 58)).
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
    }
    let cid = tree.find_node_by_tag(canvas_tag).expect("canvas node");
    let eroot = tree.find_node_by_tag(base_tag).expect("editor root node");
    for id in [root, eroot, cid] {
        if let Some(n) = tree.get_mut(id) {
            n.computed_rect = rect;
        }
    }
    tree.tag_rects.insert(canvas_tag, rect);

    // Plain click (MouseDown -> MouseUp without >3px drag) must NOT stick dragging_key or commit.
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: Point::new(108.0, 58.0),
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: Point::new(108.0, 58.0),
    });
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert_eq!(state.dragging_key, None);
        assert!(!resp.committed());
        assert_eq!(resp.selected_key, Some(0));
    }

    // Right-button hold must never start dragging.
    tree.event_state.pressed = Some(cid);
    tree.event_state.pressed_tag = Some(canvas_tag);
    tree.event_state.pressed_button = Some(MouseButton::Right);
    tree.event_state.last_pointer_pos = Some(Point::new(108.0, 58.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert_eq!(state.dragging_key, None);
    }

    // Missed release after a real drag move must clear dragging_key and emit committed once.
    tree.event_state.clear_frame_clicks();
    tree.event_state.pressed_button = Some(MouseButton::Left);
    tree.event_state.pointer_capture = Some(cid);
    tree.event_state.pointer_capture_tag = Some(canvas_tag);
    tree.event_state.last_pointer_pos = Some(Point::new(108.0, 58.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
    }
    tree.event_state.last_pointer_pos = Some(Point::new(148.0, 48.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert!(resp.changed());
        assert!(state.dragging_key.is_some());
    }
    // Simulate lost release event (capture cleared without frame_drag_released_*).
    tree.event_state.pressed = None;
    tree.event_state.pressed_tag = None;
    tree.event_state.pressed_button = None;
    tree.event_state.pointer_capture = None;
    tree.event_state.pointer_capture_tag = None;
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut keys, &mut state)
                .size(216.0, 116.0)
                .show_presets(false)
                .tag(base_tag),
        );
        assert_eq!(state.dragging_key, None);
        assert!(resp.committed());
    }
}

#[test]
fn test_curve_editor_untagged_siblings_hermite_insert_and_edge_options() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let mut k1 = vec![CurveEditorKey::new(0.0, 1.0)];
    let mut k2 = vec![CurveEditorKey::new(0.0, 0.5)];
    let mut s1 = CurveEditorState::default();
    let mut s2 = CurveEditorState::default();

    // Two untagged sibling editors in the same scope must receive distinct canvas tags.
    let (r1, r2) = {
        let mut scope = UiScope::new(&mut tree, root);
        let a = scope.add(
            CurveEditor::new(&mut k1, &mut s1)
                .size(120.0, 36.0)
                .presets(&[]),
        );
        let b = scope.add(CurveEditor::new(&mut k2, &mut s2).size(120.0, 36.0));
        (a, b)
    };
    assert_ne!(
        tree.get(r1.id).unwrap().tag,
        tree.get(r2.id).unwrap().tag,
        "untagged sibling CurveEditors must not collide"
    );
    // Tiny height (36px => plot height 20px < 28px) omits min/max text labels and clips children.
    let prims = tree.canvas_primitives(r1.id).expect("canvas prims");
    assert!(
        prims
            .iter()
            .all(|p| !matches!(p, CanvasPrimitive::Text { .. }))
    );
    assert!(tree.get(r1.id).unwrap().style.clip_children);

    // min_keys = 0 allows deleting the last key.
    let tag0 = 0xCE01_0020;
    let ctag0 = combine_seeds(tag0, 1);
    tree.tag_rects
        .insert(ctag0, Rect::new(0.0, 0.0, 216.0, 116.0));
    tree.event_state.frame_secondary_clicked_tag = Some(ctag0);
    tree.event_state.frame_clicked_pos = Some(Point::new(8.0, 8.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut k1, &mut s1)
                .size(216.0, 116.0)
                .min_keys(0)
                .tag(tag0),
        );
        assert!(resp.changed());
        assert!(k1.is_empty());
    }
    tree.event_state.frame_secondary_clicked_tag = None;

    // Double-click + simultaneous frame_clicked_tag on EaseInOut inserts once with non-zero tangent.
    CurvePreset::EaseInOut.apply(0.0, 1.0, &mut k2);
    let tag_h = 0xCE01_0021;
    let ctag_h = combine_seeds(tag_h, 1);
    tree.tag_rects
        .insert(ctag_h, Rect::new(0.0, 0.0, 216.0, 116.0));
    tree.event_state.frame_clicked_tag = Some(ctag_h);
    tree.event_state.frame_double_clicked_tag = Some(ctag_h);
    tree.event_state.frame_clicked_pos = Some(Point::new(58.0, 88.0));
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.add(
            CurveEditor::new(&mut k2, &mut s2)
                .size(216.0, 116.0)
                .tag(tag_h),
        );
        assert!(resp.changed());
        assert_eq!(k2.len(), 4);
        let inserted = k2[resp.selected_key.expect("inserted key selected")];
        assert!(inserted.in_tangent > 0.1 && inserted.out_tangent > 0.1);
    }

    // hit_test_key exact radius boundary and duplicate-t determinism.
    let plot = Rect::new(0.0, 0.0, 100.0, 100.0);
    let dup = [CurveEditorKey::new(0.5, 0.2), CurveEditorKey::new(0.5, 0.8)];
    assert_eq!(
        hit_test_key(&dup, Point::new(60.0, 80.0), plot, 0.0, 1.0, 10.0),
        Some(0)
    );
    assert_eq!(
        hit_test_key(&dup, Point::new(60.5, 80.0), plot, 0.0, 1.0, 10.0),
        None
    );
    assert!((sample_curve(&dup, 0.5, 0.0, 1.0) - 0.2).abs() < 1e-5);
}
