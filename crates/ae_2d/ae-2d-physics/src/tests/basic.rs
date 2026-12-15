// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use glam::Vec2;

use crate::{Collider2D, ColliderShape2D, Physics2DWorld, RigidBody2D, RigidBodyType2D};

#[test]
fn test_physics_world_gravity_fall() {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let body = RigidBody2D::default();

    let handle = world.spawn_rigid_body(Vec2::new(0.0, 10.0), 0.0, &body);
    let collider = Collider2D {
        shape: ColliderShape2D::Circle {
            radius: 0.5,
            edge_radius: 0.0,
        },
        ..Default::default()
    };
    world.attach_collider(handle, &collider);

    for _ in 0..10 {
        world.step(0.016);
    }

    let rb = world
        .rigid_body_set
        .get(handle)
        .expect("Rigid body must exist");
    assert!(
        rb.translation().y < 10.0,
        "Dynamic body should have fallen under gravity"
    );
}

#[test]
fn test_physics_world_raycast() {
    let mut world = Physics2DWorld::new(Vec2::ZERO);
    let body = RigidBody2D {
        body_type: RigidBodyType2D::Fixed,
        ..Default::default()
    };
    let body_handle = world.spawn_rigid_body(Vec2::new(5.0, 0.0), 0.0, &body);

    let collider = Collider2D {
        shape: ColliderShape2D::Cuboid {
            half_extents: [1.0, 1.0],
            edge_radius: 0.0,
        },
        ..Default::default()
    };
    world.attach_collider(body_handle, &collider);

    world.step(0.016);

    let hit = world.cast_ray(Vec2::ZERO, Vec2::new(1.0, 0.0), 10.0, true);
    assert!(hit.is_some(), "Ray should intersect the box collider");

    let (_, hit_point, hit_normal, toi) = hit.expect("ray hit");
    assert_eq!(hit_point.x, 4.0);
    assert_eq!(hit_normal, Vec2::new(-1.0, 0.0));
    assert_eq!(toi, 4.0);
}
