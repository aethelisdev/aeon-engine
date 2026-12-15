// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Phase 5 spatial query tests: `auto_sync_transforms` teleport rays, `queries_start_in_colliders`,
//! `*_into` zero-allocation reuse, `cast_body_colliders_2d`, `distance_2d`, `get_contacts_2d`, and guards.

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, ColliderShape2D, Physics2DSettings, Position, RigidBody2D, RigidBodyType2D,
    Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::{ContactFilter2D, Hit2D, Physics2DWorld, ShapeSweep2D};

#[test]
fn test_auto_sync_transforms_teleport_same_frame_raycast_2d() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let mut settings = Physics2DSettings {
        auto_sync_transforms: false,
        ..Default::default()
    };

    let target_body = ecs.spawn((
        Position::new(10.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.0, 1.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

    let filter = ContactFilter2D::default();
    let pre_hit = phys
        .raycast_2d(Vec2::new(10.0, 5.0), Vec2::NEG_Y, 10.0, &filter, &settings)
        .expect("initial hit at x=10");
    assert_eq!(pre_hit.collider_entity, target_body);
    assert_eq!(pre_hit.body_entity, Some(target_body));
    assert!((pre_hit.distance - 4.0).abs() < 0.05);
    assert!((pre_hit.fraction - 0.4).abs() < 0.005);

    // Mutate ECS Position directly without advancing physics time.
    let _ = ecs.mutate::<Position, _>(target_body, |p| p.x = 25.0);
    update_hierarchy_transforms(&mut ecs);

    // With auto_sync_transforms = false, prepare_queries must leave BVH untouched.
    phys.prepare_queries(&ecs, &settings);
    assert!(
        phys.raycast_2d(Vec2::new(25.0, 5.0), Vec2::NEG_Y, 10.0, &filter, &settings)
            .is_none()
    );

    // Enabling auto_sync_transforms updates BVH in the exact same frame without stepping dt.
    settings.auto_sync_transforms = true;
    phys.prepare_queries(&ecs, &settings);
    assert!(
        phys.raycast_2d(Vec2::new(10.0, 5.0), Vec2::NEG_Y, 10.0, &filter, &settings)
            .is_none()
    );
    let post_hit = phys
        .raycast_2d(Vec2::new(25.0, 5.0), Vec2::NEG_Y, 10.0, &filter, &settings)
        .expect("same-frame post-teleport hit at x=25");
    assert_eq!(post_hit.collider_entity, target_body);
    assert!((post_hit.point.x - 25.0).abs() < 1e-3);
}

#[test]
fn test_queries_start_in_colliders_triggers_and_zero_alloc_into() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings {
        queries_hit_triggers: true,
        queries_start_in_colliders: true,
        ..Default::default()
    };

    // Inner solid box around origin (layer 0).
    let inner = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.0, 1.0],
                edge_radius: 0.0,
            },
            layer: 0,
            ..Default::default()
        },
    ));
    // Sensor trigger at x = 4.0 (layer 1).
    let sensor = ecs.spawn((
        Position::new(4.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 1.0],
                edge_radius: 0.0,
            },
            layer: 1,
            is_sensor: true,
            ..Default::default()
        },
    ));
    // Outer solid wall at x = 8.0 (layer 2).
    let wall = ecs.spawn((
        Position::new(8.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 2.0],
                edge_radius: 0.0,
            },
            layer: 2,
            ..Default::default()
        },
    ));
    // Dynamic body with capsule at y = -4.0 for body cast + distance/closest checks.
    let caster = ecs.spawn((
        Position::new(0.0, 4.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

    // 1. Ray starting inside `inner` at (0, 0) moving +X:
    let hit_start_in = phys
        .raycast_2d(
            Vec2::ZERO,
            Vec2::X,
            20.0,
            &ContactFilter2D::default(),
            &settings,
        )
        .expect("start_in=true hits inner");
    assert_eq!(hit_start_in.collider_entity, inner);
    assert_eq!(hit_start_in.distance, 0.0);

    let no_start_in = ContactFilter2D {
        start_in_colliders: Some(false),
        use_triggers: Some(false),
        ..Default::default()
    };
    let hit_beyond = phys
        .raycast_2d(Vec2::ZERO, Vec2::X, 20.0, &no_start_in, &settings)
        .expect("start_in=false + use_triggers=false skips inner and sensor to hit wall");
    assert_eq!(hit_beyond.collider_entity, wall);
    assert!((hit_beyond.point.x - 7.5).abs() < 1e-3);

    // 2. Normal angle filter ([170, 190] matches -X facing wall normal, triggers excluded):
    let facing_left = ContactFilter2D {
        start_in_colliders: Some(false),
        use_triggers: Some(false),
        min_normal_angle_deg: Some(170.0),
        max_normal_angle_deg: Some(190.0),
        ..Default::default()
    };
    assert_eq!(
        phys.raycast_2d(Vec2::ZERO, Vec2::X, 20.0, &facing_left, &settings)
            .map(|h| h.collider_entity),
        Some(wall)
    );

    // 3. Zero-alloc *_into reuse preserves buffer allocation capacity across calls.
    let mut hits: Vec<Hit2D> = Vec::with_capacity(16);
    let cap_before = hits.capacity();
    phys.raycast_all_2d_into(
        Vec2::ZERO,
        Vec2::X,
        20.0,
        &ContactFilter2D::default(),
        &settings,
        &mut hits,
    );
    assert_eq!(hits.len(), 3);
    assert_eq!(hits.capacity(), cap_before);
    assert_eq!(hits[0].collider_entity, inner);
    assert_eq!(hits[1].collider_entity, sensor);
    assert_eq!(hits[2].collider_entity, wall);

    let line_hit = phys
        .linecast_2d(
            Vec2::new(1.5, 0.0),
            Vec2::new(10.0, 0.0),
            &no_start_in,
            &settings,
        )
        .expect("linecast hits wall");
    assert_eq!(line_hit.collider_entity, wall);

    // 4. Shape casts & cast_body_colliders_2d_into:
    let sweep_hit = phys
        .circle_cast_2d(
            Vec2::new(2.0, 0.0),
            0.25,
            Vec2::X,
            10.0,
            &no_start_in,
            &settings,
        )
        .expect("circle cast hits wall");
    assert_eq!(sweep_hit.collider_entity, wall);
    assert!((sweep_hit.centroid.x - 7.25).abs() < 1e-3);

    assert!(
        phys.box_cast_2d(
            Vec2::splat(0.2),
            ShapeSweep2D::new(Vec2::new(2.0, 0.0), Vec2::X, 10.0),
            &no_start_in,
            &settings,
        )
        .is_some()
    );
    assert!(
        phys.capsule_cast_2d(
            0.2,
            0.15,
            false,
            ShapeSweep2D::new(Vec2::new(2.0, 0.0), Vec2::X, 10.0),
            &no_start_in,
            &settings,
        )
        .is_some()
    );

    let body_hits = phys.cast_body_colliders_2d(
        caster,
        Vec2::NEG_Y,
        10.0,
        &ContactFilter2D::default(),
        &settings,
    );
    assert!(!body_hits.is_empty());
    assert_eq!(body_hits[0].collider_entity, inner);

    // 5. Overlap, closest_point, distance_2d, and negative/NaN rejections:
    assert_eq!(
        phys.overlap_point_2d(Vec2::new(4.0, 0.0), &ContactFilter2D::default(), &settings)
            .map(|h| (h.collider_entity, h.is_sensor)),
        Some((sensor, true))
    );
    let mut ov = Vec::with_capacity(8);
    let ov_cap = ov.capacity();
    phys.overlap_circle_2d_into(
        Vec2::ZERO,
        0.5,
        &ContactFilter2D::default(),
        &settings,
        &mut ov,
    );
    assert_eq!(ov.len(), 1);
    assert_eq!(ov.capacity(), ov_cap);

    let cp = phys
        .closest_point_2d(wall, Vec2::new(5.0, 0.0))
        .expect("closest point");
    assert!((cp - Vec2::new(7.5, 0.0)).length() < 1e-4);

    let dist = phys.distance_2d(inner, wall).expect("distance inner..wall");
    assert!((dist.distance - 6.5).abs() < 1e-3);

    // Negative / invalid query guards must not panic and must return empty/None.
    assert!(
        phys.raycast_2d(
            Vec2::new(f32::NAN, 0.0),
            Vec2::X,
            10.0,
            &ContactFilter2D::default(),
            &settings
        )
        .is_none()
    );
    assert!(
        phys.raycast_2d(
            Vec2::ZERO,
            Vec2::ZERO,
            10.0,
            &ContactFilter2D::default(),
            &settings
        )
        .is_none()
    );
    assert!(
        phys.raycast_2d(
            Vec2::ZERO,
            Vec2::X,
            -1.0,
            &ContactFilter2D::default(),
            &settings
        )
        .is_none()
    );
    assert!(phys.closest_point_2d(wall, Vec2::splat(f32::NAN)).is_none());
}
