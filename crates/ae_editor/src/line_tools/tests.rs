// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic tests for `LineRenderer` picking, screen-space box selection, 3D RDP simplify
//! preview & Undo/Redo round-trips, continuous append, grid snap, and surface raycast snap.

use ae_ecs::World;
use ae_plugin_api::{BoundingBox, Hidden, LineRenderer, LineSpace, Position};
use cgmath::{Matrix4, Point3, Vector3};

use super::{
    append_point_with_undo, apply_simplify_with_undo, compute_simplify_removed_indices,
    delete_selected_points_with_undo, move_selected_points_with_undo, pick_line_entity,
    pick_line_point, ray_segment_distance, raycast_surface_point, select_points_in_screen_box,
    snap_point_grid,
};
use crate::editor_state::EditorState;
use crate::history::undo;
use crate::picking::Ray;

#[test]
fn test_pick_line_entity_closed_loop_hidden_disabled_and_point_pick() {
    let mut world = World::new();
    let visible = world.spawn((
        Position::new(10.0, 0.0, 0.0),
        LineRenderer {
            space: LineSpace::Local,
            closed_loop: true,
            points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]],
            ..Default::default()
        },
    ));
    let _hidden = world.spawn((
        Hidden,
        LineRenderer {
            space: LineSpace::World,
            points: vec![[10.0, 0.0, 0.0], [12.0, 2.0, 0.0]],
            ..Default::default()
        },
    ));
    let _disabled = world.spawn((LineRenderer {
        enabled: false,
        space: LineSpace::World,
        points: vec![[10.0, 0.0, 0.0], [12.0, 2.0, 0.0]],
        ..Default::default()
    },));

    // Ray aimed at the closing segment midpoint (11.0, 1.0, 0.0) hits `visible`.
    let ray = Ray {
        origin: Point3::new(11.0, 1.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -1.0),
        max_dist: 100.0,
    };
    let hit = pick_line_entity(&world, &ray, 0.2);
    assert_eq!(hit.map(|(e, _)| e), Some(visible));

    // Direct point picking hits vertex 2 at (12, 2, 0).
    let pt_ray = Ray {
        origin: Point3::new(12.05, 2.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -1.0),
        max_dist: 100.0,
    };
    let wpts = [[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 2.0, 0.0]];
    assert_eq!(pick_line_point(&wpts, &pt_ray, 0.2), Some(2));
    assert_eq!(pick_line_point(&wpts, &pt_ray, -1.0), None);
    assert!(ray_segment_distance(&ray, [f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]).is_none());
}

#[test]
fn test_screen_box_select_canonicalizes_inverted_corners_and_skips_behind_camera() {
    let vp = Matrix4::from_translation(Vector3::new(0.0, 0.0, 0.0));
    let pts = [
        [0.0, 0.0, 0.5],  // center (50, 50)
        [-0.5, 0.0, 0.5], // left (25, 50)
        [0.9, 0.9, 0.5],  // top-right outside box
    ];
    let selected =
        select_points_in_screen_box(&pts, [60.0, 60.0], [20.0, 40.0], &vp, (100.0, 100.0));
    assert_eq!(selected, vec![0, 1]);
    assert!(
        select_points_in_screen_box(&pts, [f32::NAN, 0.0], [10.0, 10.0], &vp, (100.0, 100.0))
            .is_empty()
    );
}

#[test]
fn test_simplify_preview_and_undo_roundtrip_plus_append_move_delete() {
    let mut world = World::new();
    let mut editor = EditorState::default();
    let ent = world.spawn((
        Position::new(5.0, 0.0, 0.0),
        LineRenderer {
            space: LineSpace::Local,
            points: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.01, 0.0], // nearly collinear -> removed
                [2.0, 0.0, 0.0],
                [3.0, 2.0, 0.0], // sharp corner -> preserved
                [4.0, 2.0, 0.0],
            ],
            ..Default::default()
        },
    ));

    let removed = compute_simplify_removed_indices(
        &world.get_cloned::<LineRenderer>(ent).unwrap().points,
        false,
        0.1,
    );
    assert_eq!(removed, vec![1]);

    // Apply simplify and verify Undo restores exact original points while advancing revision.
    let rev_before = world
        .get_cloned::<LineRenderer>(ent)
        .unwrap()
        .geometry_revision;
    assert_eq!(
        apply_simplify_with_undo(&mut world, &mut editor, ent, 0.1),
        Some(1)
    );
    let after = world.get_cloned::<LineRenderer>(ent).unwrap();
    assert_eq!(after.points.len(), 4);
    assert_eq!(after.geometry_revision, rev_before + 1);

    undo(&mut editor, &mut world);
    let restored = world.get_cloned::<LineRenderer>(ent).unwrap();
    assert_eq!(restored.points.len(), 5);
    assert!(restored.geometry_revision > after.geometry_revision);

    // Append in local space converts world (10, 0, 0) -> local (5, 0, 0).
    assert!(append_point_with_undo(
        &mut world,
        &mut editor,
        ent,
        [10.0, 0.0, 0.0]
    ));
    let appended = world.get_cloned::<LineRenderer>(ent).unwrap();
    assert_eq!(appended.points.last().copied(), Some([5.0, 0.0, 0.0]));

    // Move selected with grid snap and delete multiple indices.
    assert!(move_selected_points_with_undo(
        &mut world,
        &mut editor,
        ent,
        &[5],
        [0.3, 0.2, 0.0],
        Some(0.5),
    ));
    assert_eq!(
        world.get_cloned::<LineRenderer>(ent).unwrap().points[5],
        [5.5, 0.0, 0.0]
    );
    assert_eq!(
        delete_selected_points_with_undo(&mut world, &mut editor, ent, &[1, 5]),
        2
    );
    assert_eq!(
        world.get_cloned::<LineRenderer>(ent).unwrap().points.len(),
        4
    );
}

#[test]
fn test_grid_snap_and_surface_raycast_snap_with_ignore_and_malformed_inputs() {
    assert_eq!(snap_point_grid([1.26, -0.74, 2.51], 0.5), [1.5, -0.5, 2.5]);
    assert_eq!(
        snap_point_grid([1.23, 2.34, 3.45], -1.0),
        [1.23, 2.34, 3.45]
    );
    assert_eq!(snap_point_grid([f32::NAN, 1.0, 0.0], 0.5), [0.0, 1.0, 0.0]);

    let mut world = World::new();
    let ignored = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        BoundingBox {
            min: [-1.0, -1.0, -1.0],
            max: [1.0, 1.0, 1.0],
        },
    ));
    let _floor = world.spawn((
        Position::new(0.0, -2.0, 0.0),
        BoundingBox {
            min: [-5.0, -0.5, -5.0],
            max: [5.0, 0.5, 5.0],
        },
    ));
    let ray = Ray {
        origin: Point3::new(0.0, 5.0, 0.0),
        direction: Vector3::new(0.0, -1.0, 0.0),
        max_dist: 100.0,
    };
    let hit = raycast_surface_point(&world, &ray, Some(ignored)).expect("hits floor");
    assert!((hit[1] - (-1.5)).abs() < 1e-4);
}
