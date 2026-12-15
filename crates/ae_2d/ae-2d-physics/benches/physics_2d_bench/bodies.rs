// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rigid-body density, sleep scalability, and Strict-vs-Fast benchmarks.

use ae_2d_physics::{Physics2DWorld, RigidBody2D, RigidBodyType2D};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, RigidBodyBuilder};

use crate::metrics::{BenchReport, measure_samples};

fn build_ground_and_boxes(count: usize, start_asleep: bool) -> Physics2DWorld {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let ground = world.spawn_rigid_body(
        Vec2::new(0.0, -1.0),
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(500.0, 1.0).build(),
        ground,
        &mut world.rigid_body_set,
    );

    let cols = 50usize;
    for i in 0..count {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let pos = if start_asleep {
            Vec2::new(-120.0 + (i as f32) * 0.9, 0.25)
        } else {
            Vec2::new((col - 25.0) * 0.65, 1.0 + row * 0.65)
        };
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(pos)
                .sleeping(start_asleep)
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::cuboid(0.24, 0.24).friction(0.4).build(),
            rb,
            &mut world.rigid_body_set,
        );
    }
    world
}

/// Benchmarks `500` active dynamic boxes stepping on a static floor (target `<= 2.0 ms`).
pub fn run_500_boxes_bench() -> BenchReport {
    let mut world = build_ground_and_boxes(500, false);
    measure_samples("500 Dynamic Boxes", 10, 120, None, None, Some(2.0), || {
        world.step(1.0 / 60.0)
    })
}

/// Benchmarks `10,000` sleeping rigid bodies (target `<= 0.5 ms`).
pub fn run_10k_sleeping_bench() -> BenchReport {
    let mut world = build_ground_and_boxes(10_000, true);
    measure_samples(
        "10,000 Sleeping Bodies",
        5,
        60,
        None,
        None,
        Some(0.5),
        || world.step(1.0 / 60.0),
    )
}

/// Benchmarks large dynamic body counts (`2,000` and `5,000`) for `Strict` vs `Fast` comparison.
pub fn run_scaled_boxes_bench(count: usize, label: &'static str) -> BenchReport {
    let mut world = build_ground_and_boxes(count, false);
    measure_samples(label, 5, 60, None, None, None, || world.step(1.0 / 60.0))
}
