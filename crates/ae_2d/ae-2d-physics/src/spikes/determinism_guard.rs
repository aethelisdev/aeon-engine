// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spike 5: Feature unification guard and cross-architecture deterministic simulation checksum.

use glam::Vec2;
use rapier2d::prelude::*;

use crate::determinism::{
    DeterminismProfile2D, atan2_f32, build_determinism_profile, cos_f32, sin_f32,
};
use crate::world::Physics2DWorld;

fn run_deterministic_checksum_scene() -> u64 {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    let ground = world
        .rigid_body_set
        .insert(RigidBodyBuilder::fixed().translation(Vec2::ZERO).build());
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(12.0, 0.5).build(),
        ground,
        &mut world.rigid_body_set,
    );

    let mut dynamic_handles = Vec::new();
    for i in 0..8 {
        let angle = (i as f32) * 0.35;
        let x = -3.0 + (i as f32) * 0.85;
        let y = 2.0 + (i as f32) * 0.6;
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vec2::new(x, y))
                .rotation(angle)
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::cuboid(0.35, 0.35).build(),
            rb,
            &mut world.rigid_body_set,
        );
        dynamic_handles.push(rb);
    }

    for step_idx in 0..120_u32 {
        let phase = (step_idx as f32) * 0.125;
        let fx = cos_f32(phase) * 1.5;
        let fy = sin_f32(phase) * 0.75;
        let steer = atan2_f32(fy, fx);
        let impulse = Vec2::new(cos_f32(steer) * 0.02, sin_f32(steer) * 0.01);

        for (idx, h) in dynamic_handles.iter().enumerate() {
            if idx % 2 == 0
                && let Some(rb) = world.rigid_body_set.get_mut(*h)
            {
                rb.apply_impulse(impulse, true);
            }
        }
        world.step(1.0 / 60.0);
    }

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for h in dynamic_handles {
        let rb = world.rigid_body_set.get(h).expect("dynamic body");
        let p = rb.translation();
        let v = rb.linvel();
        for bits in [
            p.x.to_bits(),
            p.y.to_bits(),
            rb.rotation().angle().to_bits(),
            v.x.to_bits(),
            v.y.to_bits(),
            rb.angvel().to_bits(),
        ] {
            for b in bits.to_le_bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    hash
}

#[test]
fn spike5_strict_profile_and_repeatability() {
    // Prevents silent workspace Cargo feature unification from leaking `rapier2d/parallel`.
    const {
        assert!(
            !cfg!(feature = "parallel-solver"),
            "default workspace build must not enable parallel-solver"
        );
    }
    assert_eq!(
        build_determinism_profile(),
        DeterminismProfile2D::Strict,
        "default build must guarantee Strict determinism profile"
    );

    let first_run = run_deterministic_checksum_scene();
    let second_run = run_deterministic_checksum_scene();
    assert_eq!(
        first_run, second_run,
        "repeated strict deterministic runs must yield identical FNV-1a bit digests (0x{first_run:016x} vs 0x{second_run:016x})"
    );
}
