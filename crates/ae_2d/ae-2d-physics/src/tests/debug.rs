// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::collections::BTreeMap;

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, ColliderShape2D, EntityGuid, InterpolationMode2D, Joint2D, JointKind2D,
    Physics2DSettings, Position, RigidBody2D, RigidBodyType2D, TileShape2D,
};
use glam::Vec2;

use crate::{
    MAX_DEBUG_RAYS_2D, Physics2DBodySleepState, Physics2DDebugOptions, Physics2DDebugRay,
    Physics2DDebugShape, Physics2DDebugSnapshot, Physics2DWorld, extract_debug_snapshot_2d,
};

#[test]
fn test_debug_snapshot_reads_curr_isometry_ignoring_interpolated_visual_ecs_pose() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut physics = Physics2DWorld::new(Vec2::new(0.0, -10.0));

    let ent = ecs.spawn((
        Position {
            x: 0.0,
            y: 5.0,
            z: 0.0,
        },
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            interpolation: InterpolationMode2D::Interpolate,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    physics.sync_ecs(&mut ecs, &settings);
    physics.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    // Interpolate halfway cleanly: visual ECS Position sits between prev_isometry and curr_isometry.
    physics.sync_physics_to_ecs(&mut ecs, 0.5, 0.0);

    let rb_handle = physics
        .ecs_sync
        .body_handle(ent.to_bits().get())
        .expect("body handle");
    let curr_pos = physics
        .rigid_body_set
        .get(rb_handle)
        .expect("rb")
        .translation();
    let visual_y = ecs.get_copied::<Position>(ent).expect("ecs pos").y;
    assert!(
        (visual_y - curr_pos.y).abs() > 1e-4,
        "interpolated visual Y must intentionally lag behind curr_isometry Y"
    );

    let mut opts = Physics2DDebugOptions::default();
    opts.selected_entities.insert(ent.to_bits().get());
    let mut snap = Physics2DDebugSnapshot::default();
    extract_debug_snapshot_2d(&physics, &opts, &mut snap);

    assert_eq!(snap.colliders.len(), 1);
    let Physics2DDebugShape::Box { center, .. } = snap.colliders[0].shapes[0] else {
        panic!("expected box debug shape");
    };
    assert!(
        (center[1] - curr_pos.y).abs() < 1e-6,
        "debug wireframe must use authoritative curr_isometry ({}), not visual ECS pose ({})",
        curr_pos.y,
        visual_y
    );
    assert_eq!(
        snap.colliders[0].sleep_state,
        Physics2DBodySleepState::Awake
    );
}

#[test]
fn test_debug_snapshot_extracts_composite_contacts_joints_and_evicts_rays() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut physics = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    let mut chunks = BTreeMap::new();
    chunks.insert(
        [0, 0],
        vec![
            TileShape2D::Full,
            TileShape2D::Full,
            TileShape2D::Empty,
            TileShape2D::Empty,
        ],
    );
    let _floor = ecs.spawn((
        Position {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        },
        Collider2D {
            shape: ColliderShape2D::CompositeGrid {
                cell_size: [1.0, 1.0],
                chunk_size: [2, 2],
                custom_palette: Vec::new(),
                occupied_chunks: chunks,
                mode: ae_plugin_api::CompositeGeometryMode2D::Outlines,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    let guid_a = EntityGuid(101);
    let _body_a = ecs.spawn((
        guid_a,
        Position {
            x: 0.5,
            y: 0.45,
            z: 0.0,
        },
        RigidBody2D::default(),
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let _body_b = ecs.spawn((
        Position {
            x: 1.5,
            y: 0.45,
            z: 0.0,
        },
        RigidBody2D::default(),
        Collider2D::default(),
        Joint2D {
            connected_entity: Some(guid_a),
            kind: JointKind2D::Distance {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                min_distance: 1.0,
                max_distance: 1.0,
                is_rope: false,
                auto_configure_distance: false,
            },
            ..Default::default()
        },
    ));

    physics.sync_ecs(&mut ecs, &settings);
    for _ in 0..10 {
        physics.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }

    // Negative / boundary: NaN ray rejected, ring buffer capped at MAX_DEBUG_RAYS_2D, TTL evicts.
    physics.record_debug_ray(Physics2DDebugRay {
        origin: [f32::NAN, 0.0],
        end: [1.0, 0.0],
        hit_point: None,
        hit_normal: None,
        ttl_frames: 2,
    });
    assert!(physics.debug_rays.is_empty());

    for i in 0..(MAX_DEBUG_RAYS_2D + 5) {
        physics.record_debug_ray(Physics2DDebugRay {
            origin: [i as f32, 0.0],
            end: [i as f32, 1.0],
            hit_point: Some([i as f32, 0.5]),
            hit_normal: Some([0.0, 1.0]),
            ttl_frames: 2,
        });
    }
    assert_eq!(physics.debug_rays.len(), MAX_DEBUG_RAYS_2D);

    let opts = Physics2DDebugOptions {
        show_colliders: true,
        show_all_colliders: true,
        show_aabbs: true,
        show_contacts: true,
        show_joints: true,
        show_velocities: true,
        show_centers_of_mass: true,
        show_query_rays: true,
        color_by_sleep_state: true,
        ..Default::default()
    };
    let mut snap = Physics2DDebugSnapshot::default();
    extract_debug_snapshot_2d(&physics, &opts, &mut snap);

    assert_eq!(snap.colliders.len(), 3);
    assert!(!snap.contacts.is_empty(), "expected floor contact manifold");
    assert_eq!(snap.joints.len(), 1);
    assert_eq!(snap.rays.len(), MAX_DEBUG_RAYS_2D);
    assert_eq!(snap.stats.collider_count, 3);

    physics.tick_debug_rays();
    assert_eq!(physics.debug_rays.len(), MAX_DEBUG_RAYS_2D);
    physics.tick_debug_rays();
    assert!(physics.debug_rays.is_empty());
}
