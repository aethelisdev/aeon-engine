// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::collections::BTreeMap;

use ae_plugin_api::{
    Collider2D, ColliderShape2D, CompositeGeometryMode2D, Physics2DSettings, RigidBody2D,
    RigidBodyType2D, TileShape2D,
};
use glam::Vec2;
use rapier2d::prelude::*;

use crate::geometry::composite::{CompositeGridCache2D, build_composite_chunk_shape};
use crate::geometry::composite_contour::{
    TILE_HALF, TILE_SUBUNITS, collect_chunk_ccw_polygons, extract_clean_outlines_fixed,
};
use crate::world::Physics2DWorld;

#[test]
fn test_fixed_point_partial_overlap_and_collinear_merging() {
    // Row 0: Full [0,0], HalfBottom [1,0], Slope45UpRight [2,0]
    let tiles = vec![
        TileShape2D::Full,
        TileShape2D::HalfBottom,
        TileShape2D::Slope45UpRight,
    ];
    let polys = collect_chunk_ccw_polygons([0, 0], 3, &tiles, &[]);
    let loops = extract_clean_outlines_fixed(&polys);
    assert_eq!(loops.len(), 1, "contiguous strip should stitch into 1 loop");

    let ring = &loops[0];
    // Expected merged outer contour:
    // - Bottom edge runs straight from [0, 0] to [768, 0] with zero splits at x=256 or x=512.
    let has_direct_edge = |a: [i32; 2], b: [i32; 2]| {
        (0..ring.len()).any(|i| ring[i] == a && ring[(i + 1) % ring.len()] == b)
    };
    assert!(
        !ring.contains(&[TILE_SUBUNITS, 0]),
        "collinear bottom vertex at x=256 must be merged away: {ring:?}"
    );
    assert!(
        has_direct_edge([0, 0], [TILE_SUBUNITS * 3, 0]),
        "bottom edge must span unbroken [0, 0] -> [768, 0]: {ring:?}"
    );
    // Partial seam x=256: y=0..128 canceled, step corner at (256, 128) and (256, 256) retained!
    assert!(ring.contains(&[TILE_SUBUNITS, TILE_HALF]));
    assert!(ring.contains(&[TILE_SUBUNITS, TILE_SUBUNITS]));
    // V-notch seam at x=512: (512, 128) -> (512, 0) -> (768, 256) retained cleanly!
    assert!(ring.contains(&[TILE_SUBUNITS * 2, TILE_HALF]));
    assert!(ring.contains(&[TILE_SUBUNITS * 2, 0]));
    assert!(ring.contains(&[TILE_SUBUNITS * 3, TILE_SUBUNITS]));
}

#[test]
fn test_ghost_vertex_staircase_l_island_and_slope_flat_transition() {
    // Ground track:
    // y=0: [Full, Full, Full, Full, Full, Full] (sliding floor x=0..6)
    // y=1: [Empty, Empty, Empty, Slope45UpRight, Full, Full] (ramp x=3..4 climbing to flat deck x=4..6, y=2!)
    let mut tiles = vec![TileShape2D::Empty; 12];
    tiles[..6].fill(TileShape2D::Full);
    tiles[6 + 3] = TileShape2D::Slope45UpRight;
    tiles[6 + 4] = TileShape2D::Full;
    tiles[6 + 5] = TileShape2D::Full;

    let shape = build_composite_chunk_shape(
        [0, 0],
        6,
        &tiles,
        &[],
        Vec2::ONE,
        CompositeGeometryMode2D::Outlines,
        0.0,
    )
    .expect("chunk shape must build");

    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let ground_rb = world
        .rigid_body_set
        .insert(RigidBodyBuilder::fixed().build());
    world.collider_set.insert_with_parent(
        ColliderBuilder::new(shape).friction(0.0).build(),
        ground_rb,
        &mut world.rigid_body_set,
    );

    // Phase A: Sliding box across flat multi-tile deck (L-ledge base x=0.5 -> x=2.8).
    let slider_rb = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(0.6, 1.25))
            .linvel(Vec2::new(4.0, 0.0))
            .lock_rotations()
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(0.25, 0.25).friction(0.0).build(),
        slider_rb,
        &mut world.rigid_body_set,
    );

    let mut max_flat_vy_spike = 0.0_f32;
    for step_idx in 0..32 {
        world.step(1.0 / 60.0);
        if step_idx > 12 {
            // Once settled onto y=1.25 floor before hitting the slope at x=3.0:
            let rb = world.rigid_body_set.get(slider_rb).expect("slider");
            if rb.translation().x < 2.6 {
                max_flat_vy_spike = max_flat_vy_spike.max(rb.linvel().y.abs());
            }
        }
    }
    assert!(
        max_flat_vy_spike < 1e-4,
        "sliding across tile boundaries must not trigger vertical ghost-vertex hops; max |vy|={max_flat_vy_spike}"
    );

    // Clear the sliding box before running the ramp-to-flat climber test!
    world.rigid_body_set.remove(
        slider_rb,
        &mut world.island_manager,
        &mut world.collider_set,
        &mut world.impulse_joint_set,
        &mut world.multibody_joint_set,
        &mut world.soft_body_set,
        true,
    );

    // Phase B: Push dynamic ball across Slope45UpRight -> Full apex onto upper deck (y=2.25).
    let climber_rb = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(2.2, 1.25))
            .linvel(Vec2::new(6.0, 0.0))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25).friction(0.0).build(),
        climber_rb,
        &mut world.rigid_body_set,
    );

    for _ in 0..55 {
        if let Some(rb) = world.rigid_body_set.get_mut(climber_rb) {
            let cur_vy = rb.linvel().y;
            rb.set_linvel(Vec2::new(5.5, cur_vy), true);
        }
        world.step(1.0 / 60.0);
    }

    let climber = world.rigid_body_set.get(climber_rb).expect("climber");
    assert!(
        climber.translation().x > 4.2 && climber.translation().y >= 2.2,
        "climber should traverse Slope45UpRight -> Full seam onto upper deck without snagging: pos={:?}",
        climber.translation()
    );
}

#[test]
fn test_polygons_mode_pushes_embedded_body_outward() {
    let shape = build_composite_chunk_shape(
        [0, 0],
        1,
        &[TileShape2D::Full],
        &[],
        Vec2::new(2.0, 2.0),
        CompositeGeometryMode2D::Polygons,
        0.0,
    )
    .expect("solid polygon tile");

    let mut world = Physics2DWorld::new(Vec2::ZERO);
    let wall = world
        .rigid_body_set
        .insert(RigidBodyBuilder::fixed().build());
    world.collider_set.insert_with_parent(
        ColliderBuilder::new(shape).build(),
        wall,
        &mut world.rigid_body_set,
    );

    // Spawn ball embedded slightly inside the solid square `[0..2, 0..2]`.
    let ball = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(1.0, 1.85))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25).build(),
        ball,
        &mut world.rigid_body_set,
    );

    for _ in 0..10 {
        world.step(1.0 / 60.0);
    }
    let pos = world.rigid_body_set.get(ball).expect("ball").translation();
    assert!(
        pos.y > 2.05,
        "Polygons mode must push embedded dynamic bodies outward; y={}",
        pos.y
    );
}

#[test]
fn test_incremental_single_chunk_dirty_rebuild_and_invalid_inputs() {
    let mut chunks = BTreeMap::new();
    chunks.insert([0, 0], vec![TileShape2D::Full]);
    chunks.insert([1, 0], vec![TileShape2D::Full]);

    let mut cfg = Collider2D {
        shape: ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [2, 2],
            custom_palette: Vec::new(),
            occupied_chunks: chunks,
            mode: CompositeGeometryMode2D::Outlines,
            edge_radius: 0.0,
        },
        ..Default::default()
    };

    let mut world = Physics2DWorld::new(Vec2::ZERO);
    let settings = Physics2DSettings::default();
    let static_body = RigidBody2D {
        body_type: RigidBodyType2D::Fixed,
        ..Default::default()
    };
    let rb_handle = world.spawn_rigid_body(Vec2::ZERO, 0.0, &static_body);

    let mut cache = CompositeGridCache2D::default();
    cache.sync_grid(&mut world, Some(rb_handle), &cfg, &settings, Vec2::ONE);
    assert_eq!(cache.active_chunk_count(), 2);
    assert_eq!(cache.rebuild_count, 2);

    // Modify 1 tile inside chunk [1, 0] only; chunk [0, 0] must NOT rebuild!
    if let ColliderShape2D::CompositeGrid {
        occupied_chunks, ..
    } = &mut cfg.shape
        && let Some(c1) = occupied_chunks.get_mut(&[1, 0])
    {
        c1[0] = TileShape2D::Slope45UpRight;
    }

    cache.sync_grid(&mut world, Some(rb_handle), &cfg, &settings, Vec2::ONE);
    assert_eq!(cache.active_chunk_count(), 2);
    assert_eq!(
        cache.rebuild_count, 3,
        "only the single dirty chunk [1,0] must rebuild"
    );

    // Negative check: invalid cell size & out-of-range Custom palette tile never panic.
    assert!(
        build_composite_chunk_shape(
            [0, 0],
            1,
            &[TileShape2D::Custom(99)],
            &[],
            Vec2::ONE,
            CompositeGeometryMode2D::Outlines,
            0.0
        )
        .is_none()
    );
    assert!(
        build_composite_chunk_shape(
            [0, 0],
            1,
            &[TileShape2D::Full],
            &[],
            Vec2::new(f32::NAN, 1.0),
            CompositeGeometryMode2D::Outlines,
            0.0
        )
        .is_none()
    );
}
