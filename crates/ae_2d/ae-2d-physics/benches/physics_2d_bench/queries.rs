// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spatial query throughput benchmark: `10,000` zero-allocation raycasts per step against `500` boxes.

use ae_2d_physics::determinism::{cos_f32, sin_f32};
use ae_2d_physics::{
    ContactFilter2D, Hit2D, Physics2DSettings, Physics2DWorld, RigidBody2D, RigidBodyType2D,
};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, RigidBodyBuilder};

use crate::metrics::{BenchReport, measure_samples};

/// Benchmarks `10,000` raycasts per batch using reused `Vec<Hit2D>` storage (`raycast_all_2d_into`).
pub fn run_10k_raycasts_bench() -> BenchReport {
    let mut world = Physics2DWorld::new(Vec2::ZERO);
    let settings = Physics2DSettings::default();
    let filter = ContactFilter2D::default();

    let fixed_base = world.spawn_rigid_body(
        Vec2::ZERO,
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(100.0, 0.5).build(),
        fixed_base,
        &mut world.rigid_body_set,
    );

    for i in 0..500_usize {
        let col = (i % 25) as f32;
        let row = (i / 25) as f32;
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::fixed()
                .translation(Vec2::new((col - 12.0) * 1.4, 2.0 + row * 1.4))
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::cuboid(0.35, 0.35).build(),
            rb,
            &mut world.rigid_body_set,
        );
    }
    world.step(1.0 / 60.0);

    let mut rays = Vec::with_capacity(10_000);
    for r in 0..10_000_u32 {
        let ang = (r as f32) * 0.0006283185;
        let dir = Vec2::new(cos_f32(ang), sin_f32(ang));
        let origin = Vec2::new(-18.0 + ((r % 36) as f32), 1.5);
        rays.push((origin, dir));
    }
    let mut scratch: Vec<Hit2D> = Vec::with_capacity(32);

    measure_samples("10,000 Raycasts / Step", 2, 15, None, None, None, || {
        for &(origin, dir) in &rays {
            world.raycast_all_2d_into(origin, dir, 40.0, &filter, &settings, &mut scratch);
        }
    })
}
