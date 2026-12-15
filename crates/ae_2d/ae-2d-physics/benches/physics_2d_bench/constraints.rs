// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Constraint solver benchmarks: `15`-tier stacking pyramid (`120` boxes) and `20`-link ragdoll.

use ae_2d_physics::{
    Joint2D, JointKind2D, Physics2DWorld, RigidBody2D, RigidBodyType2D, build_rapier_joint,
};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, RigidBodyBuilder};

use crate::metrics::{BenchReport, measure_samples};

/// Benchmarks a `15`-tier stacking pyramid (`120` dynamic boxes) over 120 fixed `1/60` steps.
pub fn run_15_tier_pyramid_bench() -> BenchReport {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let ground = world.spawn_rigid_body(
        Vec2::new(0.0, -0.5),
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(40.0, 0.5).friction(0.6).build(),
        ground,
        &mut world.rigid_body_set,
    );

    let tiers = 15usize;
    let half = 0.25_f32;
    let spacing = 0.54_f32;
    for row in 0..tiers {
        let count_in_row = tiers - row;
        let y = half + (row as f32) * (half * 2.02);
        let x_start = -((count_in_row as f32) - 1.0) * 0.5 * spacing;
        for col in 0..count_in_row {
            let x = x_start + (col as f32) * spacing;
            let rb = world.rigid_body_set.insert(
                RigidBodyBuilder::dynamic()
                    .translation(Vec2::new(x, y))
                    .build(),
            );
            world.collider_set.insert_with_parent(
                ColliderBuilder::cuboid(half, half).friction(0.6).build(),
                rb,
                &mut world.rigid_body_set,
            );
        }
    }

    measure_samples(
        "15-Tier Pyramid (120 Boxes)",
        10,
        120,
        None,
        None,
        None,
        || world.step(1.0 / 60.0),
    )
}

/// Benchmarks a `20`-link swinging revolute ragdoll chain over 120 fixed `1/60` steps.
pub fn run_20_link_ragdoll_bench() -> BenchReport {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let mut prev = world.spawn_rigid_body(
        Vec2::new(0.0, 15.0),
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );

    for i in 0..20_usize {
        let x = ((i + 1) as f32) * 0.55;
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vec2::new(x, 15.0))
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::capsule_x(0.2, 0.08).build(),
            rb,
            &mut world.rigid_body_set,
        );
        let cfg = Joint2D {
            kind: JointKind2D::Revolute {
                local_anchor_a: if i == 0 { [0.0, 0.0] } else { [0.275, 0.0] },
                local_anchor_b: [-0.275, 0.0],
                reference_angle_rad: 0.0,
                enable_limits: true,
                lower_angle_rad: -1.4,
                upper_angle_rad: 1.4,
                enable_motor: false,
                motor_speed_rad_s: 0.0,
                max_motor_torque: 0.0,
            },
            ..Default::default()
        };
        let joint = build_rapier_joint(&cfg, prev, rb, &world.rigid_body_set);
        world.impulse_joint_set.insert(prev, rb, joint, true);
        prev = rb;
    }

    measure_samples(
        "20-Link Revolute Ragdoll",
        10,
        120,
        None,
        None,
        None,
        || world.step(1.0 / 60.0),
    )
}
