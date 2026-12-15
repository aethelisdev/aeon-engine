// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 102,400-tile sloped/custom `CompositeGrid` setup, memory, and incremental dirty-chunk rebuild benchmark.

use std::collections::BTreeMap;
use std::time::Instant;

use ae_2d_physics::{
    Collider2D, ColliderShape2D, CompositeGeometryMode2D, CompositeGridCache2D, Physics2DSettings,
    Physics2DWorld, RigidBody2D, RigidBodyType2D, TileShape2D, capture_rapier_snapshot,
};
use glam::Vec2;

use crate::metrics::{BenchReport, measure_samples};

const CHUNK_DIM: u16 = 16;
const CHUNK_GRID_SIDE: i32 = 20;

fn build_mixed_chunk_tiles(chunk_x: i32, chunk_y: i32) -> Vec<TileShape2D> {
    let per_chunk = usize::from(CHUNK_DIM) * usize::from(CHUNK_DIM);
    let mut tiles = vec![TileShape2D::Empty; per_chunk];
    for ry in 0..usize::from(CHUNK_DIM) {
        for rx in 0..usize::from(CHUNK_DIM) {
            let idx = ry * usize::from(CHUNK_DIM) + rx;
            let pattern =
                (rx + ry + usize::try_from(chunk_x.abs() + chunk_y.abs()).unwrap_or(0)) % 6;
            tiles[idx] = match pattern {
                0 | 1 => TileShape2D::Full,
                2 => TileShape2D::Slope45UpRight,
                3 => TileShape2D::Slope45UpLeft,
                4 => TileShape2D::HalfBottom,
                _ => TileShape2D::Custom(0),
            };
        }
    }
    tiles
}

/// Benchmarks `102,400` sloped/custom tile setup, snapshot byte footprint, and single-tile dirty rebuild (`< 1.0 ms`).
pub fn run_100k_sloped_tilemap_bench() -> BenchReport {
    let mut occupied_chunks = BTreeMap::new();
    for cy in 0..CHUNK_GRID_SIDE {
        for cx in 0..CHUNK_GRID_SIDE {
            occupied_chunks.insert([cx, cy], build_mixed_chunk_tiles(cx, cy));
        }
    }

    let mut cfg = Collider2D {
        shape: ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [CHUNK_DIM, CHUNK_DIM],
            custom_palette: vec![vec![[0, 0], [256, 0], [256, 192], [64, 256], [0, 128]]],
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

    let setup_t0 = Instant::now();
    cache.sync_grid(&mut world, Some(rb), &cfg, &settings, Vec2::ONE);
    let setup_ms = setup_t0.elapsed().as_secs_f64() * 1000.0;

    let tile_vec_bytes = (CHUNK_GRID_SIDE as usize)
        * (CHUNK_GRID_SIDE as usize)
        * usize::from(CHUNK_DIM)
        * usize::from(CHUNK_DIM)
        * std::mem::size_of::<TileShape2D>();
    let rapier_snap_bytes = capture_rapier_snapshot(&world).map_or(0, |s| s.len());
    let total_mb = ((tile_vec_bytes + rapier_snap_bytes) as f64) / (1024.0 * 1024.0);

    let mut toggle = 0usize;
    measure_samples(
        "102,400 Tilemap Single-Tile Edit",
        4,
        25,
        Some(setup_ms),
        Some(total_mb),
        Some(1.0),
        || {
            if let ColliderShape2D::CompositeGrid {
                occupied_chunks, ..
            } = &mut cfg.shape
                && let Some(chunk) = occupied_chunks.get_mut(&[10, 10])
            {
                toggle = toggle.wrapping_add(1);
                chunk[0] = if toggle.is_multiple_of(2) {
                    TileShape2D::Full
                } else {
                    TileShape2D::Slope45UpRight
                };
            }
            cache.sync_grid(&mut world, Some(rb), &cfg, &settings, Vec2::ONE);
        },
    )
}
