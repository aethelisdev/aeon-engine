// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying `LineEditTool` multi-select, box selection, mode cancellation,
//! `CatmullRom` control cage generation, and dashed red `Simplify` preview overlays.

use super::{
    LineEditMode, LineEditTool, LineOverlayParams, build_line_edit_overlay,
    build_line_selection_outline,
};

#[test]
fn test_line_edit_tool_multi_select_box_and_cancel_transitions() {
    let mut tool = LineEditTool::new();
    tool.sync_entity(Some(42));
    tool.mode = LineEditMode::SelectPoints;

    tool.select_single(2);
    tool.toggle_point(0);
    tool.toggle_point(4);
    assert_eq!(tool.selected_points, vec![0, 2, 4]);
    assert!(tool.is_selected(2));
    tool.toggle_point(2);
    assert_eq!(tool.selected_points, vec![0, 4]);

    // Additive box selection unions without duplicates; non-additive replaces.
    tool.apply_box_selection(&[3, 4, 1], true);
    assert_eq!(tool.selected_points, vec![0, 1, 3, 4]);
    tool.apply_box_selection(&[2, 5], false);
    assert_eq!(tool.selected_points, vec![2, 5]);

    // Cancel hierarchy: box -> simplify preview -> ContinuousAppend -> SelectPoints -> Off.
    tool.box_select_start = Some([0.0, 0.0]);
    assert!(tool.cancel_or_exit_mode());
    assert!(tool.box_select_start.is_none());

    tool.set_simplify_preview(Some(0.2), vec![3, 1, 1]);
    assert_eq!(tool.simplify_removed_indices, vec![1, 3]);
    assert!(tool.cancel_or_exit_mode());
    assert!(tool.simplify_preview_tolerance.is_none());
    assert!(tool.simplify_removed_indices.is_empty());

    tool.begin_continuous_append();
    assert_eq!(tool.mode, LineEditMode::ContinuousAppend);
    assert!(tool.cancel_or_exit_mode());
    assert_eq!(tool.mode, LineEditMode::SelectPoints);
    assert!(tool.cancel_or_exit_mode());
    assert_eq!(tool.mode, LineEditMode::Off);
    assert!(!tool.cancel_or_exit_mode());

    // Negative: negative/NaN simplify tolerance clears preview safely.
    tool.set_simplify_preview(Some(f32::NAN), vec![0]);
    assert!(tool.simplify_preview_tolerance.is_none());
    tool.set_simplify_preview(Some(-1.0), vec![0]);
    assert!(tool.simplify_preview_tolerance.is_none());
}

#[test]
fn test_line_edit_overlay_emits_outline_cage_handles_and_red_simplify_preview() {
    let spine = [[0.0, 0.0, 0.0], [1.0, 0.2, 0.0], [2.0, 0.0, 0.0]];
    let cage = [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]];
    let mut out = Vec::new();
    build_line_edit_overlay(
        &LineOverlayParams {
            spine_points: &spine,
            control_cage: Some(&cage),
            closed_loop: true,
            selected_points: &[0],
            hovered_point: Some(2),
            simplify_removed: &[1],
            handle_size: 0.1,
        },
        &mut out,
    );
    // Must contain red simplify-removal vertices and cyan outline vertices.
    assert!(out.iter().any(|v| v.color[0] > 0.9 && v.color[1] < 0.3));
    assert!(out.iter().any(|v| v.color[2] > 0.9 && v.color[0] < 0.3));

    // Negative: single-point / non-finite line produces zero outline segments safely.
    let mut empty = Vec::new();
    build_line_selection_outline(&[[0.0, 0.0, 0.0]], true, [1.0, 1.0, 1.0], &mut empty);
    assert!(empty.is_empty());
    build_line_selection_outline(
        &[[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]],
        false,
        [1.0, 1.0, 1.0],
        &mut empty,
    );
    assert!(empty.is_empty());
}

#[test]
fn test_linear_closed_loop_simplify_closing_segment_and_marquee_helpers() {
    let mut out = Vec::new();
    let cage = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1.5, 0.0]];
    let params = LineOverlayParams {
        spine_points: &cage,
        control_cage: None,
        closed_loop: true,
        selected_points: &[],
        hovered_point: None,
        simplify_removed: &[0],
        handle_size: 0.1,
    };
    build_line_edit_overlay(&params, &mut out);
    let red_verts = out
        .iter()
        .filter(|v| v.color[0] > 0.9 && v.color[1] < 0.3)
        .count();
    // 2 dashed segments touch index 0 (0->1 and closing 2->0) + handle 0 octahedron.
    assert!(red_verts >= 2 * 6 + 24);

    out.clear();
    super::build_line_append_preview([1.0, 2.0, 0.0], Some([0.0, 0.0, 0.0]), 0.1, &mut out);
    assert!(out.len() >= 24 + 6);

    out.clear();
    super::build_marquee_box_overlay(
        [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        &mut out,
    );
    assert_eq!(out.len(), 8);

    let mut tool = LineEditTool::new();
    tool.sync_entity(Some(42));
    assert!(tool.is_active_for(42));
    assert!(!tool.is_active_for(99));
    tool.begin_drag([1.0, 0.0, 0.0], vec![[0.0, 0.0, 0.0]]);
    assert!(tool.dragging);
    assert!(tool.cancel_or_exit_mode());
    assert!(!tool.dragging);
    assert_eq!(tool.end_drag(), None);

    // Switching from entity 42 to entity 99 must disarm ContinuousAppend / SelectPoints.
    tool.mode = LineEditMode::ContinuousAppend;
    tool.sync_entity(Some(99));
    assert!(tool.is_active_for(99));
    assert_eq!(tool.mode, LineEditMode::Off);
}
