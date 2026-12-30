// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic tests for `LineRenderer` picking, screen-space box selection, 3D RDP simplify
//! preview & Undo/Redo round-trips, continuous append, grid snap, and surface raycast snap.

use ae_ecs::World;
use ae_plugin_api::{BoundingBox, Hidden, LineRenderer, LineSpace, Position, TransformDirty};
use cgmath::{Matrix4, Point3, Vector3};

use super::{
    append_point_with_undo, apply_simplify_with_undo, compute_simplify_removed_indices,
    delete_selected_points_with_undo, move_selected_points_with_undo, pick_line_entity,
    pick_line_point, ray_segment_distance, raycast_surface_point, resolve_fresh_world_matrix,
    select_points_in_screen_box, snap_point_grid,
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

#[test]
fn test_regression_audit_fixes_picking_ortho_snap_closed_delete_and_2d_sorting() {
    use ae_camera::{Camera, ProjectionMode};
    use ae_plugin_api::{LineSubdivision, SpriteRenderer, TransformDirty};
    use cgmath::Deg;

    // 1. ray_segment_distance rejects NaN in Y/Z axes and unnormalized ray works in pick_line_point.
    let valid_ray = Ray {
        origin: Point3::new(0.0, 0.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -5.0),
        max_dist: 20.0,
    };
    assert!(ray_segment_distance(&valid_ray, [0.0, f32::NAN, 0.0], [1.0, 0.0, 0.0]).is_none());
    assert!(ray_segment_distance(&valid_ray, [0.0, 0.0, 0.0], [1.0, 0.0, f32::INFINITY]).is_none());
    assert_eq!(
        pick_line_point(&[[0.0, 0.0, 0.0]], &valid_ray, 0.2),
        Some(0)
    );

    // 2. Orthographic projection rejects points behind near plane (z < 0) and NaN viewport size.
    let mut cam = Camera {
        position: Point3::new(0.0, 0.0, 10.0),
        target: Point3::new(0.0, 0.0, 0.0),
        yaw: Deg(-90.0).into(),
        pitch: Deg(0.0).into(),
        aspect: 1.0,
        fovy: 45.0,
        znear: 1.0,
        zfar: 50.0,
        mode: ProjectionMode::Orthographic,
        ortho_scale: 10.0,
    };
    let vp = cam.build_view_projection_matrix();
    // Engine's Camera::build_projection_matrix uses [-10000, 10000] ortho depth; verify far clip.
    assert!(super::project_point_to_screen([0.0, 0.0, 20000.0], &vp, (100.0, 100.0)).is_none());
    let tight_ortho_vp = ae_camera::OrthographicProjection::build_matrix(10.0, 1.0, 1.0, 50.0)
        * cam.build_view_matrix();
    assert!(
        super::project_point_to_screen([0.0, 0.0, 20.0], &tight_ortho_vp, (100.0, 100.0)).is_none()
    );
    assert!(super::project_point_to_screen([0.0, 0.0, 0.0], &vp, (f32::NAN, 100.0)).is_none());
    assert!(super::project_point_to_screen([0.0, 0.0, 0.0], &vp, (100.0, 100.0)).is_some());

    // 3. raycast_surface_point ignores Hidden, LineRenderer, and transformless tag entities.
    let mut world = World::new();
    let _tag = world.spawn((ae_plugin_api::Name("Tag".to_owned()),));
    let _hidden_box = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        Hidden,
        BoundingBox {
            min: [-1.0; 3],
            max: [1.0; 3],
        },
    ));
    let _line = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        LineRenderer {
            points: vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            ..Default::default()
        },
    ));
    let down_ray = Ray {
        origin: Point3::new(0.0, 5.0, 0.0),
        direction: Vector3::new(0.0, -1.0, 0.0),
        max_dist: 50.0,
    };
    assert!(raycast_surface_point(&world, &down_ray, None).is_none());

    // 4. Local-space grid snap operates in WORLD space, advances history_revision, and closed_loop
    //    delete keeps >= 3 vertices.
    let mut editor = EditorState::default();
    let line_ent = world.spawn((
        Position::new(0.25, 0.0, 0.0),
        TransformDirty,
        LineRenderer {
            space: LineSpace::Local,
            closed_loop: true,
            subdivision: LineSubdivision::CatmullRom {
                subdivisions_per_segment: 4,
                alpha: 0.5,
            },
            points: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            ..Default::default()
        },
    ));
    let rev_hist_before = editor.history_revision;
    assert!(move_selected_points_with_undo(
        &mut world,
        &mut editor,
        line_ent,
        &[0],
        [0.1, 0.0, 0.0],
        Some(0.5),
    ));
    assert!(editor.history_revision > rev_hist_before);
    // World 0.25 + 0.0 + 0.1 = 0.35 -> snapped to 0.5 -> local 0.5 - 0.25 = 0.25.
    assert!((world.get_cloned::<LineRenderer>(line_ent).unwrap().points[0][0] - 0.25).abs() < 1e-4);

    assert_eq!(
        delete_selected_points_with_undo(&mut world, &mut editor, line_ent, &[0, 1, 2, 3]),
        1
    );
    assert_eq!(
        world
            .get_cloned::<LineRenderer>(line_ent)
            .unwrap()
            .points
            .len(),
        3
    );

    // 5. 2D picking chooses foreground LineRenderer over background SpriteRenderer.
    let mut w2d = World::new();
    let _bg = w2d.spawn((
        Position::new(0.0, 0.0, 0.0),
        SpriteRenderer::default()
            .with_size(6.0, 6.0)
            .with_sorting(0, 0),
    ));
    let fg_line = w2d.spawn((
        Position::new(0.0, 0.0, 0.0),
        LineRenderer {
            space: LineSpace::World,
            sorting_layer: 2,
            order_in_layer: 5,
            points: vec![[-2.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            ..Default::default()
        },
    ));
    cam.aspect = 1.0;
    assert_eq!(
        crate::interactions::selection_2d::pick_entity_2d(&cam, &w2d, (800, 800), (400.0, 400.0)),
        Some(fg_line)
    );

    // 6. 3D picking prefers world-space LineRenderer over its empty origin (0,0,0).
    let mut w3d = World::new();
    let far_line = w3d.spawn((
        Position::new(0.0, 0.0, 0.0),
        LineRenderer {
            space: LineSpace::World,
            points: vec![[10.0, 0.0, 0.0], [14.0, 0.0, 0.0]],
            ..Default::default()
        },
    ));
    let mut ed3 = EditorState::default();
    let inp = ae_input::InputManager::new();
    let origin_ray = Ray {
        origin: Point3::new(0.0, 0.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -1.0),
        max_dist: 50.0,
    };
    crate::interactions::selection::try_select_entity(&mut ed3, &mut w3d, None, &inp, &origin_ray);
    assert!(ed3.selected_entities.is_empty());
    let seg_ray = Ray {
        origin: Point3::new(12.0, 0.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -1.0),
        max_dist: 50.0,
    };
    crate::interactions::selection::try_select_entity(&mut ed3, &mut w3d, None, &inp, &seg_ray);
    assert_eq!(ed3.selected_entities, vec![far_line]);

    // 7. raycast_surface_point uses Collider::Box bounds even when BoundingBox is absent.
    let mut w_surf = World::new();
    let _wide_floor = w_surf.spawn((
        Position::new(0.0, -2.0, 0.0),
        ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Box {
                half_extents: [10.0, 0.5, 10.0],
            },
            ..Default::default()
        },
    ));
    let far_down_ray = Ray {
        origin: Point3::new(6.0, 5.0, 0.0),
        direction: Vector3::new(0.0, -1.0, 0.0),
        max_dist: 50.0,
    };
    let hit_wide = raycast_surface_point(&w_surf, &far_down_ray, None).expect("hits wide collider");
    assert!((hit_wide[1] - (-1.5)).abs() < 1e-4);

    // 8. ScreenPixels width_multiplier does not inflate world pick radius.
    let mut w_px = World::new();
    let _px_line = w_px.spawn((LineRenderer {
        space: LineSpace::World,
        width_mode: ae_plugin_api::LineWidthMode::ScreenPixels,
        width_multiplier: 20.0,
        points: vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]],
        ..Default::default()
    },));
    let offset_ray = Ray {
        origin: Point3::new(2.0, 5.0, 5.0),
        direction: Vector3::new(0.0, 0.0, -1.0),
        max_dist: 50.0,
    };
    assert!(pick_line_entity(&w_px, &offset_ray, 0.2).is_none());

    // 9. Combined SpriteRenderer + foreground LineRenderer on same entity picks LineRenderer rank.
    let mut w_combo = World::new();
    let combo_ent = w_combo.spawn((
        Position::new(0.0, 0.0, 0.0),
        SpriteRenderer::default()
            .with_size(4.0, 4.0)
            .with_sorting(0, 0),
        LineRenderer {
            space: LineSpace::World,
            sorting_layer: 5,
            order_in_layer: 1,
            points: vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            ..Default::default()
        },
    ));
    let _fg_mid_sprite = w_combo.spawn((
        Position::new(0.0, 0.0, 0.0),
        SpriteRenderer::default()
            .with_size(4.0, 4.0)
            .with_sorting(2, 0),
    ));
    assert_eq!(
        crate::interactions::selection_2d::pick_entity_2d(
            &cam,
            &w_combo,
            (800, 800),
            (400.0, 400.0)
        ),
        Some(combo_ent)
    );
}

#[test]
fn test_point_attributes_stay_aligned_on_delete_simplify_and_dirty_parent_world_matrix() {
    use ae_plugin_api::{LinePointAttributes, Parent};

    let mut world = World::new();
    let parent = world.spawn((Position::new(10.0, 2.0, -3.0), TransformDirty));
    let child = world.spawn((
        Parent(parent),
        Position::new(1.0, 0.5, 0.0),
        TransformDirty,
        LineRenderer {
            space: LineSpace::Local,
            points: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [3.0, 2.0, 0.0],
            ],
            point_attributes: vec![
                LinePointAttributes {
                    width_scale: 1.0,
                    ..Default::default()
                },
                LinePointAttributes {
                    width_scale: 2.0,
                    ..Default::default()
                },
                LinePointAttributes {
                    width_scale: 3.0,
                    ..Default::default()
                },
                LinePointAttributes {
                    width_scale: 4.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    ));

    // Dirty child under dirty parent must still resolve full parent + child translation.
    let m = resolve_fresh_world_matrix(&world, child);
    assert!((m[3][0] - 11.0).abs() < 1e-4);
    assert!((m[3][1] - 2.5).abs() < 1e-4);
    assert!((m[3][2] - (-3.0)).abs() < 1e-4);

    // Clean child carrying a stale GlobalTransform under a dirty parent must ignore the stale cache.
    let _ = world.remove_one::<TransformDirty>(child);
    let _ = world.insert_one(
        child,
        ae_plugin_api::GlobalTransform(Matrix4::from_translation(Vector3::new(99.0, 99.0, 99.0))),
    );
    let m_stale = resolve_fresh_world_matrix(&world, child);
    assert!((m_stale[3][0] - 11.0).abs() < 1e-4);
    assert!((m_stale[3][1] - 2.5).abs() < 1e-4);
    assert!((m_stale[3][2] - (-3.0)).abs() < 1e-4);

    // Deleting point 1 removes attr 1 so point 2 (width_scale = 3.0) shifts cleanly to index 1.
    let mut editor = EditorState::default();
    assert_eq!(
        delete_selected_points_with_undo(&mut world, &mut editor, child, &[1]),
        1
    );
    let after_del = world.get_cloned::<LineRenderer>(child).unwrap();
    assert_eq!(after_del.points.len(), 3);
    assert_eq!(after_del.point_attributes.len(), 3);
    assert!((after_del.point_attributes[1].width_scale - 3.0).abs() < 1e-6);

    // Simplify on collinear interior point keeps point_attributes aligned with surviving points.
    let col = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        LineRenderer {
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            point_attributes: vec![
                LinePointAttributes {
                    width_scale: 1.0,
                    ..Default::default()
                },
                LinePointAttributes {
                    width_scale: 9.0,
                    ..Default::default()
                },
                LinePointAttributes {
                    width_scale: 5.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    ));
    assert_eq!(
        apply_simplify_with_undo(&mut world, &mut editor, col, 0.1),
        Some(1)
    );
    let after_simp = world.get_cloned::<LineRenderer>(col).unwrap();
    assert_eq!(after_simp.points.len(), 2);
    assert_eq!(after_simp.point_attributes.len(), 2);
    assert!((after_simp.point_attributes[1].width_scale - 5.0).abs() < 1e-6);
}
