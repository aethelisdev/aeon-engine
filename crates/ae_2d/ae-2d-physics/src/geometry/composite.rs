// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Chunked incremental `CompositeGrid` builder producing  `Outlines` or solid `Polygons` colliders.

use std::collections::BTreeMap;

use ae_plugin_api::{
    Collider2D, ColliderShape2D, CompositeGeometryMode2D, Physics2DSettings, TileShape2D,
};
use glam::Vec2;
use rapier2d::parry::shape::{Compound, CompoundFlags};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};

use crate::geometry::composite_contour::{
    TILE_SUBUNITS, collect_chunk_ccw_polygons, extract_clean_outlines_fixed,
};
use crate::geometry::shapes::build_polygon_shape;
use crate::sync::broadphase::collision_groups_for_collider;
use crate::sync::materials::configure_collider_material;
use crate::world::Physics2DWorld;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ChunkEntry2D {
    digest: u64,
    collider_handle: ColliderHandle,
}

/// Incremental per-chunk Rapier collider manager for a [`ColliderShape2D::CompositeGrid`].
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct CompositeGridCache2D {
    chunks: BTreeMap<[i32; 2], ChunkEntry2D>,
    parent_body: Option<RigidBodyHandle>,
    /// Cumulative number of individual chunk rebuilds performed (tracked for dirty diagnostics/tests).
    pub rebuild_count: u64,
}

impl CompositeGridCache2D {
    /// Returns the number of currently active Rapier chunk colliders tracked by this cache.
    #[must_use]
    pub fn active_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Iterates active Rapier collider handles managed by this composite cache.
    pub fn chunk_handles(&self) -> impl Iterator<Item = ColliderHandle> + '_ {
        self.chunks.values().map(|entry| entry.collider_handle)
    }

    /// Removes all active chunk colliders managed by this cache from `world`.
    pub fn clear_world(&mut self, world: &mut Physics2DWorld) {
        let handles: Vec<ColliderHandle> =
            self.chunks.values().map(|e| e.collider_handle).collect();
        for handle in handles {
            world.hooks.remove_collider(handle);
            world.collider_set.remove(
                handle,
                &mut world.island_manager,
                &mut world.rigid_body_set,
                &mut world.soft_body_set,
                true,
            );
        }
        self.chunks.clear();
        self.parent_body = None;
    }

    /// Synchronizes all grid chunks cleanly, rebuilding ONLY chunks whose tile signature changed.
    pub fn sync_grid(
        &mut self,
        world: &mut Physics2DWorld,
        parent_body: Option<RigidBodyHandle>,
        collider_cfg: &Collider2D,
        settings: &Physics2DSettings,
        abs_scale: Vec2,
    ) {
        let base_pose = Pose::from_parts(
            Vec2::new(
                collider_cfg.offset[0] * abs_scale.x,
                collider_cfg.offset[1] * abs_scale.y,
            ),
            Rot2::from_angle(collider_cfg.rotation_offset_rad),
        );
        self.sync_grid_with_pose(
            world,
            parent_body,
            collider_cfg,
            settings,
            abs_scale,
            base_pose,
        );
    }

    /// Synchronizes all grid chunks cleanly with an explicit local/world `base_pose`, rebuilding ONLY
    /// chunks whose tile geometry digest changed while refreshing materials, broadphase groups, and poses.
    pub fn sync_grid_with_pose(
        &mut self,
        world: &mut Physics2DWorld,
        parent_body: Option<RigidBodyHandle>,
        collider_cfg: &Collider2D,
        settings: &Physics2DSettings,
        abs_scale: Vec2,
        base_pose: Pose,
    ) {
        let ColliderShape2D::CompositeGrid {
            cell_size,
            chunk_size,
            custom_palette,
            occupied_chunks,
            mode,
            edge_radius,
        } = &collider_cfg.shape
        else {
            return;
        };

        if self.parent_body != parent_body && !self.chunks.is_empty() {
            self.clear_world(world);
        }
        self.parent_body = parent_body;

        let scaled_cell = Vec2::new(
            (cell_size[0] * abs_scale.x).abs().max(1e-4),
            (cell_size[1] * abs_scale.y).abs().max(1e-4),
        );
        let radius = if edge_radius.is_finite() {
            edge_radius.max(0.0)
        } else {
            0.0
        };
        let chunk_cols = chunk_size[0].max(1);
        let chunk_rows = chunk_size[1].max(1);
        let palette_digest = fnv1a_palette_digest(custom_palette);
        let cfg_digest = fnv1a_config_digest(
            scaled_cell,
            chunk_cols,
            chunk_rows,
            *mode,
            radius,
            palette_digest,
        );
        let groups = collision_groups_for_collider(collider_cfg, settings);
        let mat =
            settings.resolve_material(collider_cfg.material_asset, collider_cfg.material_override);

        // Remove chunks no longer present in `occupied_chunks`.
        let stale_keys: Vec<[i32; 2]> = self
            .chunks
            .keys()
            .filter(|k| !occupied_chunks.contains_key(*k))
            .copied()
            .collect();
        for key in stale_keys {
            if let Some(entry) = self.chunks.remove(&key) {
                world.hooks.remove_collider(entry.collider_handle);
                world.collider_set.remove(
                    entry.collider_handle,
                    &mut world.island_manager,
                    &mut world.rigid_body_set,
                    &mut world.soft_body_set,
                    true,
                );
            }
        }

        // Rebuild only chunks whose tile contents or settings hash changed.
        for (&chunk_coord, tiles) in occupied_chunks {
            let chunk_digest = fnv1a_chunk_digest(cfg_digest, chunk_coord, tiles);
            if let Some(existing) = self.chunks.get(&chunk_coord)
                && existing.digest == chunk_digest
                && let Some(col) = world.collider_set.get_mut(existing.collider_handle)
            {
                col.set_collision_groups(groups);
                col.set_sensor(collider_cfg.is_sensor);
                col.set_enabled(collider_cfg.enabled);
                configure_collider_material(col, mat);
                if parent_body.is_some() {
                    col.set_position_wrt_parent(base_pose);
                } else {
                    col.set_position(base_pose);
                }
                continue;
            }

            if let Some(prev) = self.chunks.remove(&chunk_coord) {
                world.hooks.remove_collider(prev.collider_handle);
                world.collider_set.remove(
                    prev.collider_handle,
                    &mut world.island_manager,
                    &mut world.rigid_body_set,
                    &mut world.soft_body_set,
                    true,
                );
            }

            let origin_tile = [
                chunk_coord[0] * i32::from(chunk_cols),
                chunk_coord[1] * i32::from(chunk_rows),
            ];
            let Some(shape) = build_composite_chunk_shape(
                origin_tile,
                chunk_cols,
                tiles,
                custom_palette,
                scaled_cell,
                *mode,
                radius,
            ) else {
                continue;
            };

            let mut rapier_col = ColliderBuilder::new(shape)
                .collision_groups(groups)
                .sensor(collider_cfg.is_sensor)
                .enabled(collider_cfg.enabled)
                .position(base_pose)
                .build();
            configure_collider_material(&mut rapier_col, mat);

            let handle = match parent_body {
                Some(rb) => {
                    world
                        .collider_set
                        .insert_with_parent(rapier_col, rb, &mut world.rigid_body_set)
                }
                None => world.collider_set.insert(rapier_col),
            };
            self.chunks.insert(
                chunk_coord,
                ChunkEntry2D {
                    digest: chunk_digest,
                    collider_handle: handle,
                },
            );
            self.rebuild_count += 1;
        }
    }
}

/// Builds a Rapier [`SharedShape`] for one composite grid chunk in either `Outlines` or `Polygons` mode.
#[must_use]
pub fn build_composite_chunk_shape(
    origin_tile: [i32; 2],
    chunk_cols: u16,
    tiles: &[TileShape2D],
    custom_palette: &[Vec<[i32; 2]>],
    cell_size: Vec2,
    mode: CompositeGeometryMode2D,
    edge_radius: f32,
) -> Option<SharedShape> {
    if !cell_size.x.is_finite()
        || !cell_size.y.is_finite()
        || cell_size.x <= 1e-5
        || cell_size.y <= 1e-5
    {
        return None;
    }

    let ccw_polys = collect_chunk_ccw_polygons(origin_tile, chunk_cols, tiles, custom_palette);
    if ccw_polys.is_empty() {
        return None;
    }

    let scale_x = cell_size.x / TILE_SUBUNITS as f32;
    let scale_y = cell_size.y / TILE_SUBUNITS as f32;

    match mode {
        CompositeGeometryMode2D::Outlines => {
            let loops = extract_clean_outlines_fixed(&ccw_polys);
            if loops.is_empty() {
                return None;
            }
            if edge_radius > 1e-5 {
                let mut capsules: Vec<(Pose, SharedShape)> = Vec::new();
                for lp in &loops {
                    let n = lp.len();
                    for i in 0..n {
                        let a = lp[i];
                        let b = lp[(i + 1) % n];
                        let pa = Vec2::new(a[0] as f32 * scale_x, a[1] as f32 * scale_y);
                        let pb = Vec2::new(b[0] as f32 * scale_x, b[1] as f32 * scale_y);
                        if (pb - pa).length_squared() > 1e-8 {
                            capsules
                                .push((Pose::IDENTITY, SharedShape::capsule(pa, pb, edge_radius)));
                        }
                    }
                }
                if capsules.is_empty() {
                    None
                } else {
                    Some(SharedShape::compound(capsules))
                }
            } else {
                let mut vertices: Vec<Vec2> = Vec::new();
                let mut indices: Vec<[u32; 2]> = Vec::new();
                for lp in &loops {
                    let base = vertices.len() as u32;
                    let count = lp.len() as u32;
                    for &[px, py] in lp {
                        vertices.push(Vec2::new(px as f32 * scale_x, py as f32 * scale_y));
                    }
                    for i in 0..count {
                        indices.push([base + i, base + ((i + 1) % count)]);
                    }
                }
                if vertices.is_empty() || indices.is_empty() {
                    None
                } else {
                    Some(SharedShape::polyline(vertices, Some(indices)))
                }
            }
        }
        CompositeGeometryMode2D::Polygons => {
            let mut parts: Vec<(Pose, SharedShape)> = Vec::new();
            for poly in &ccw_polys {
                let pts: Vec<Vec2> = poly
                    .iter()
                    .map(|&[px, py]| Vec2::new(px as f32 * scale_x, py as f32 * scale_y))
                    .collect();
                if let Some(shape) = compile_solid_polygon_part(&pts, edge_radius) {
                    if let Some(comp) = shape.as_compound() {
                        for (sub_pose, sub_shape) in comp.shapes() {
                            parts.push((*sub_pose, sub_shape.clone()));
                        }
                    } else {
                        parts.push((Pose::IDENTITY, shape));
                    }
                }
            }
            if parts.is_empty() {
                None
            } else if parts.len() == 1 {
                Some(parts.remove(0).1)
            } else {
                let compound = Compound::with_flags(parts, CompoundFlags::FIX_INTERNAL_EDGES, None);
                Some(SharedShape::new(compound))
            }
        }
    }
}

fn compile_solid_polygon_part(pts: &[Vec2], edge_radius: f32) -> Option<SharedShape> {
    build_polygon_shape(pts, edge_radius).ok()
}

fn fnv1a_mix_u64(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
}

fn fnv1a_palette_digest(palette: &[Vec<[i32; 2]>]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for poly in palette {
        fnv1a_mix_u64(&mut hash, &(poly.len() as u64).to_le_bytes());
        for pt in poly {
            fnv1a_mix_u64(&mut hash, &pt[0].to_le_bytes());
            fnv1a_mix_u64(&mut hash, &pt[1].to_le_bytes());
        }
    }
    hash
}

fn fnv1a_config_digest(
    cell: Vec2,
    cols: u16,
    rows: u16,
    mode: CompositeGeometryMode2D,
    edge_radius: f32,
    palette_digest: u64,
) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fnv1a_mix_u64(&mut hash, &cell.x.to_bits().to_le_bytes());
    fnv1a_mix_u64(&mut hash, &cell.y.to_bits().to_le_bytes());
    fnv1a_mix_u64(&mut hash, &cols.to_le_bytes());
    fnv1a_mix_u64(&mut hash, &rows.to_le_bytes());
    fnv1a_mix_u64(
        &mut hash,
        &[u8::from(matches!(mode, CompositeGeometryMode2D::Polygons))],
    );
    fnv1a_mix_u64(&mut hash, &edge_radius.to_bits().to_le_bytes());
    fnv1a_mix_u64(&mut hash, &palette_digest.to_le_bytes());
    hash
}

fn fnv1a_chunk_digest(cfg_digest: u64, chunk_coord: [i32; 2], tiles: &[TileShape2D]) -> u64 {
    let mut hash = cfg_digest;
    fnv1a_mix_u64(&mut hash, &chunk_coord[0].to_le_bytes());
    fnv1a_mix_u64(&mut hash, &chunk_coord[1].to_le_bytes());
    for tile in tiles {
        let (tag, id) = match *tile {
            TileShape2D::Empty => (0_u8, 0_u16),
            TileShape2D::Full => (1, 0),
            TileShape2D::HalfBottom => (2, 0),
            TileShape2D::HalfTop => (3, 0),
            TileShape2D::HalfLeft => (4, 0),
            TileShape2D::HalfRight => (5, 0),
            TileShape2D::Slope45UpRight => (6, 0),
            TileShape2D::Slope45UpLeft => (7, 0),
            TileShape2D::Custom(c) => (8, c),
        };
        fnv1a_mix_u64(&mut hash, &[tag]);
        fnv1a_mix_u64(&mut hash, &id.to_le_bytes());
    }
    hash
}
