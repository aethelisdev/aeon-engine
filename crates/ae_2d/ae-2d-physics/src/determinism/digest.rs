// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic cross-architecture verification scene and FNV-1a bitwise digest generator.
//!
//! Exercises sloped `CompositeGrid` tiles, dynamic boxes, `Revolute` constraints, `libm` scalar
//! steering impulses, and `queries::spatial` casts across 120 fixed `1/60` steps, hashing IEEE-754
//! `f32::to_bits` state to verify cross-ISA equality (`x86_64` vs `aarch64`).

use std::collections::BTreeMap;

use ae_plugin_api::{
    Collider2D, ColliderShape2D, CompositeGeometryMode2D, Joint2D, JointKind2D, Physics2DSettings,
    RigidBody2D, RigidBodyType2D, TileShape2D,
};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, Pose, RigidBodyBuilder, RigidBodyHandle};

use crate::determinism::scalar::{atan2_f32, cos_f32, sin_f32};
use crate::geometry::composite::CompositeGridCache2D;
use crate::joints::builders::build_rapier_joint;
use crate::queries::types::ContactFilter2D;
use crate::world::Physics2DWorld;

fn fnv1a_push_bits(hash: &mut u64, bits: u32) {
    for b in bits.to_le_bytes() {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
}

fn attach_digest_tilemap(world: &mut Physics2DWorld, settings: &Physics2DSettings) {
    let ground_handle = world.spawn_rigid_body(
        Vec2::ZERO,
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    let mut chunks = BTreeMap::new();
    let tiles = vec![
        TileShape2D::Full,
        TileShape2D::Slope45UpRight,
        TileShape2D::Slope45UpLeft,
        TileShape2D::Full,
        TileShape2D::HalfBottom,
        TileShape2D::Custom(0),
        TileShape2D::Full,
        TileShape2D::Full,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
        TileShape2D::Empty,
    ];
    chunks.insert([-1, 0], tiles.clone());
    chunks.insert([0, 0], tiles);

    let cfg = Collider2D {
        shape: ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [4, 4],
            custom_palette: vec![vec![[0, 0], [256, 0], [256, 192], [64, 256], [0, 128]]],
            occupied_chunks: chunks,
            mode: CompositeGeometryMode2D::Outlines,
            edge_radius: 0.01,
        },
        ..Default::default()
    };
    let mut cache = CompositeGridCache2D::default();
    cache.sync_grid(world, Some(ground_handle), &cfg, settings, Vec2::ONE);
}

fn spawn_digest_chain_and_boxes(world: &mut Physics2DWorld) -> Vec<RigidBodyHandle> {
    let mut handles = Vec::with_capacity(14);
    for i in 0..10_u32 {
        let x = -2.0 + (i as f32) * 0.55;
        let y = 3.5 + ((i % 3) as f32) * 0.65;
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vec2::new(x, y))
                .rotation((i as f32) * 0.21)
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::cuboid(0.24, 0.24)
                .restitution(0.15)
                .build(),
            rb,
            &mut world.rigid_body_set,
        );
        handles.push(rb);
    }

    let anchor = world.rigid_body_set.insert(
        RigidBodyBuilder::fixed()
            .translation(Vec2::new(0.0, 6.0))
            .build(),
    );
    let mut prev = anchor;
    for link in 0..4_u32 {
        let y = 5.4 - (link as f32) * 0.6;
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vec2::new(0.4, y))
                .build(),
        );
        world.collider_set.insert_with_parent(
            ColliderBuilder::capsule_y(0.22, 0.1).build(),
            rb,
            &mut world.rigid_body_set,
        );
        let cfg = Joint2D {
            kind: JointKind2D::Revolute {
                local_anchor_a: if link == 0 { [0.0, 0.0] } else { [0.0, -0.3] },
                local_anchor_b: [0.0, 0.3],
                reference_angle_rad: 0.0,
                enable_limits: true,
                lower_angle_rad: -1.1,
                upper_angle_rad: 1.1,
                enable_motor: false,
                motor_speed_rad_s: 0.0,
                max_motor_torque: 0.0,
            },
            ..Default::default()
        };
        let joint = build_rapier_joint(&cfg, prev, rb, &world.rigid_body_set);
        world.impulse_joint_set.insert(prev, rb, joint, true);
        handles.push(rb);
        prev = rb;
    }
    handles
}

/// Runs the canonical deterministic cross-architecture 2D physics digest scene across 120 fixed steps.
///
/// Returns an IEEE-754 bitwise FNV-1a checksum covering final rigid body translations, angles,
/// velocities, and spatial raycast distances. Identical builds under [`DeterminismProfile2D::Strict`]
/// must yield the exact same `u64` across `x86_64`, `aarch64`, and `wasm32`.
#[must_use]
pub fn compute_cross_arch_physics_digest() -> u64 {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let settings = Physics2DSettings::default();
    world.apply_settings(&settings);

    attach_digest_tilemap(&mut world, &settings);
    let handles = spawn_digest_chain_and_boxes(&mut world);

    for step_idx in 0..120_u32 {
        let phase = (step_idx as f32) * 0.1;
        let steer = atan2_f32(sin_f32(phase) * 0.6, cos_f32(phase) * 1.2);
        let impulse = Vec2::new(cos_f32(steer) * 0.015, sin_f32(steer) * 0.01);
        for (idx, &rb_h) in handles.iter().enumerate() {
            if idx % 3 == 0
                && let Some(rb) = world.rigid_body_set.get_mut(rb_h)
            {
                rb.apply_impulse(impulse, true);
            }
        }
        world.step(1.0 / 60.0);
    }

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for rb_h in handles {
        let Some(rb) = world.rigid_body_set.get(rb_h) else {
            continue;
        };
        let pos = rb.translation();
        let vel = rb.linvel();
        for bits in [
            pos.x.to_bits(),
            pos.y.to_bits(),
            rb.rotation().angle().to_bits(),
            vel.x.to_bits(),
            vel.y.to_bits(),
            rb.angvel().to_bits(),
        ] {
            fnv1a_push_bits(&mut hash, bits);
        }
    }

    if let Some(hit) = world.raycast_2d(
        Vec2::new(-0.5, 4.0),
        Vec2::new(0.15, -1.0).normalize_or_zero(),
        20.0,
        &ContactFilter2D::default(),
        &settings,
    ) {
        fnv1a_push_bits(&mut hash, hit.distance.to_bits());
        fnv1a_push_bits(&mut hash, hit.point[0].to_bits());
        fnv1a_push_bits(&mut hash, hit.point[1].to_bits());
    }
    let _ = Pose::IDENTITY;
    hash
}
