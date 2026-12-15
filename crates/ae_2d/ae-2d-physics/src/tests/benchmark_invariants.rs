// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic structural and stability invariants for all physics stress and benchmark scenarios.

use std::collections::BTreeMap;

use ae_plugin_api::{
    Collider2D, ColliderShape2D, CompositeGeometryMode2D, Joint2D, JointKind2D, Physics2DSettings,
    RigidBody2D, RigidBodyType2D, TileShape2D,
};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, RigidBodyBuilder};

use crate::determinism::{
    DeterminismProfile2D, build_determinism_profile, compute_cross_arch_physics_digest, cos_f32,
    sin_f32,
};
use crate::geometry::composite::CompositeGridCache2D;
use crate::joints::builders::build_rapier_joint;
use crate::queries::types::{ContactFilter2D, Hit2D};
use crate::world::Physics2DWorld;

#[test]
fn test_cross_arch_digest_is_non_zero_and_bitwise_repeatable() {
    let first = compute_cross_arch_physics_digest();
    let second = compute_cross_arch_physics_digest();
    assert_ne!(first, 0);
    if build_determinism_profile() == DeterminismProfile2D::Strict {
        assert_eq!(
            first, second,
            "Strict cross-arch digest must match bitwise across runs (0x{first:016x} vs 0x{second:016x})"
        );
    }
}

#[test]
fn test_pyramid_15_tier_120_boxes_stability_and_negative_zero_dt() {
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
    let mut bodies = Vec::with_capacity(120);
    for row in 0..tiers {
        let count_in_row = tiers - row;
        let y = half + (row as f32) * (half * 2.02);
        let x_start = -((count_in_row as f32) - 1.0) * 0.5 * 0.54;
        for col in 0..count_in_row {
            let rb = world.rigid_body_set.insert(
                RigidBodyBuilder::dynamic()
                    .translation(Vec2::new(x_start + (col as f32) * 0.54, y))
                    .build(),
            );
            world.collider_set.insert_with_parent(
                ColliderBuilder::cuboid(half, half).friction(0.6).build(),
                rb,
                &mut world.rigid_body_set,
            );
            bodies.push(rb);
        }
    }
    assert_eq!(bodies.len(), 120);

    // Negative guard: NaN / negative dt must safely no-op.
    world.step(f32::NAN);
    world.step(-1.0);

    for _ in 0..30 {
        world.step(1.0 / 60.0);
    }
    for rb_h in bodies {
        let rb = world.rigid_body_set.get(rb_h).expect("pyramid box");
        let p = rb.translation();
        assert!(p.x.is_finite() && p.y.is_finite() && p.y > -1.0);
    }
}

#[test]
fn test_ragdoll_20_link_revolute_chain_remains_bounded() {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let mut prev = world.spawn_rigid_body(
        Vec2::new(0.0, 15.0),
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    let mut links = Vec::with_capacity(20);
    for i in 0..20_usize {
        let rb = world.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vec2::new(((i + 1) as f32) * 0.55, 15.0))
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
        links.push(rb);
        prev = rb;
    }
    assert_eq!(world.impulse_joint_set.len(), 20);

    for _ in 0..30 {
        world.step(1.0 / 60.0);
    }
    for rb_h in links {
        let pos = world.rigid_body_set.get(rb_h).expect("link").translation();
        assert!(pos.x.is_finite() && pos.y.is_finite());
        assert!(pos.y <= 15.5 && pos.y > 0.0);
    }
}

#[test]
fn test_sloped_chunk_incremental_dirty_rebuild_and_zero_alloc_raycast() {
    let mut occupied_chunks = BTreeMap::new();
    for cy in 0..4_i32 {
        for cx in 0..4_i32 {
            let mut tiles = vec![TileShape2D::Empty; 16];
            tiles[0] = TileShape2D::Full;
            tiles[1] = TileShape2D::Slope45UpRight;
            tiles[2] = TileShape2D::Slope45UpLeft;
            tiles[3] = TileShape2D::HalfBottom;
            occupied_chunks.insert([cx, cy], tiles);
        }
    }
    let mut cfg = Collider2D {
        shape: ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [4, 4],
            custom_palette: Vec::new(),
            occupied_chunks,
            mode: CompositeGeometryMode2D::Outlines,
            edge_radius: 0.0,
        },
        ..Default::default()
    };

    let mut world = Physics2DWorld::new(Vec2::ZERO);
    let settings = Physics2DSettings::default();
    let rb = world.spawn_rigid_body(
        Vec2::ZERO,
        0.0,
        &RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    );
    let mut cache = CompositeGridCache2D::default();
    cache.sync_grid(&mut world, Some(rb), &cfg, &settings, Vec2::ONE);
    assert_eq!(cache.active_chunk_count(), 16);
    assert_eq!(cache.rebuild_count, 16);

    if let ColliderShape2D::CompositeGrid {
        occupied_chunks, ..
    } = &mut cfg.shape
        && let Some(chunk) = occupied_chunks.get_mut(&[2, 2])
    {
        chunk[5] = TileShape2D::Full;
    }
    cache.sync_grid(&mut world, Some(rb), &cfg, &settings, Vec2::ONE);
    assert_eq!(cache.rebuild_count, 17);

    let filter = ContactFilter2D::default();
    let mut scratch: Vec<Hit2D> = Vec::with_capacity(64);
    let start_cap = scratch.capacity();
    for r in 0..64_u32 {
        let ang = (r as f32) * 0.05;
        world.raycast_all_2d_into(
            Vec2::new(1.0, 1.0),
            Vec2::new(cos_f32(ang), sin_f32(ang)),
            20.0,
            &filter,
            &settings,
            &mut scratch,
        );
    }
    assert_eq!(scratch.capacity(), start_cap);
}
