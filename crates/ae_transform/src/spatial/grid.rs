// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Axis-aligned bounding boxes and uniform spatial cell partitioning container.

use ae_ecs::Entity;
use std::collections::{HashMap, HashSet};

/// Axis-Aligned Bounding Box (AABB) for raycasting and frustum culling.
#[derive(Debug, Clone, Copy)]
pub struct AABB {
    /// Minimum XYZ corner.
    pub min: [f32; 3],
    /// Maximum XYZ corner.
    pub max: [f32; 3],
}

impl AABB {
    /// Creates a new AABB from minimum and maximum corners.
    #[must_use]
    pub fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// Checks whether this AABB overlaps or touches `other`.
    #[must_use]
    pub fn intersects(&self, other: &AABB) -> bool {
        self.min[0] <= other.max[0]
            && self.max[0] >= other.min[0]
            && self.min[1] <= other.max[1]
            && self.max[1] >= other.min[1]
            && self.min[2] <= other.max[2]
            && self.max[2] >= other.min[2]
    }
}

/// Uniform grid for spatial partitioning with incremental delta updates and retained
/// always-visible safeguard caching (`PlayerTag`, `CharacterController`, static/large grounds).
pub struct SpatialGrid {
    /// Uniform grid cell edge length in world units.
    pub cell_size: f32,
    /// Maps 3D grid cell coordinates to non-hidden entities inside each cell.
    pub cells: HashMap<(i32, i32, i32), Vec<Entity>>,
    /// Maps active visible entities to their current spatial cell for fast delta updates.
    pub entity_to_cell: HashMap<Entity, (i32, i32, i32)>,
    /// Retained list of non-hidden player/ground/large entities exempt from spatial distance culling.
    pub(super) always_visible_entities: Vec<Entity>,
    /// O(1) membership lookup guarding `always_visible_entities` against duplicates.
    pub(super) always_visible_set: HashSet<Entity>,
    /// Tracks the entity count from the last sync phase.
    pub last_entity_count: usize,
    /// Tracks the world's `structural_revision()` observed on the last sync phase.
    pub(super) last_structural_revision: u64,
    /// Explicit dirty flag to trigger a full rebuild on the next `sync()` call.
    pub needs_rebuild: bool,
    /// Number of full rebuilds performed across the lifetime of this grid.
    pub full_rebuild_count: u64,
    /// Reusable scratch buffer for dynamic/new entities with optional always-visible status.
    pub scratch_dynamic_entities: Vec<(Entity, [f32; 3], bool, bool)>,
    /// Reusable scratch buffer for reclaiming despawned or hidden entities without full rebuilds.
    pub scratch_stale_entities: Vec<Entity>,
}

impl SpatialGrid {
    /// Creates a new `SpatialGrid` with the specified positive cell size.
    ///
    /// Non-finite or non-positive sizes fall back safely to `1.0`.
    #[must_use]
    pub fn new(cell_size: f32) -> Self {
        let safe_cell_size = if cell_size.is_finite() && cell_size > 0.0 {
            cell_size
        } else {
            1.0
        };
        Self {
            cell_size: safe_cell_size,
            cells: HashMap::new(),
            entity_to_cell: HashMap::new(),
            always_visible_entities: Vec::new(),
            always_visible_set: HashSet::new(),
            last_entity_count: usize::MAX,
            last_structural_revision: u64::MAX,
            needs_rebuild: true,
            full_rebuild_count: 0,
            scratch_dynamic_entities: Vec::with_capacity(128),
            scratch_stale_entities: Vec::with_capacity(32),
        }
    }

    /// Marks the `SpatialGrid` as needing a full rebuild on the next `sync()` call.
    pub fn mark_dirty(&mut self) {
        self.needs_rebuild = true;
    }

    /// Returns the retained list of non-hidden entities exempt from spatial distance culling
    /// (player entities, static rigid bodies, large environment platforms, and ground planes).
    #[must_use]
    #[inline]
    pub fn always_visible_entities(&self) -> &[Entity] {
        &self.always_visible_entities
    }

    /// Returns `true` in `O(1)` if `entity` is currently in the retained always-visible cache.
    #[must_use]
    #[inline]
    pub fn is_always_visible(&self, entity: Entity) -> bool {
        self.always_visible_set.contains(&entity)
    }

    /// Converts world coordinates to grid cell coordinates, clamping non-finite inputs to origin.
    #[must_use]
    pub fn world_to_grid(&self, pos: [f32; 3]) -> (i32, i32, i32) {
        let inv = if self.cell_size.is_finite() && self.cell_size > 0.0 {
            1.0 / self.cell_size
        } else {
            1.0
        };
        let to_cell = |v: f32| {
            if v.is_finite() {
                (v * inv).floor() as i32
            } else {
                0
            }
        };
        (to_cell(pos[0]), to_cell(pos[1]), to_cell(pos[2]))
    }

    /// Inserts an entity into the grid at world-space `pos`.
    pub fn insert(&mut self, entity: Entity, pos: [f32; 3]) {
        let cell = self.world_to_grid(pos);
        self.cells.entry(cell).or_default().push(entity);
        self.entity_to_cell.insert(entity, cell);
    }

    /// Removes an entity from its current cell and always-visible cache, pruning empty cells.
    pub fn remove(&mut self, entity: Entity) {
        self.set_always_visible(entity, false);
        if let Some(old_cell) = self.entity_to_cell.remove(&entity)
            && let Some(vec) = self.cells.get_mut(&old_cell)
            && let Some(pos) = vec.iter().position(|&e| e == entity)
        {
            vec.swap_remove(pos);
            if vec.is_empty() {
                self.cells.remove(&old_cell);
            }
        }
    }

    /// Updates retained always-visible membership for `entity` without duplicates.
    #[inline]
    pub(super) fn set_always_visible(&mut self, entity: Entity, is_always_visible: bool) {
        if is_always_visible {
            if self.always_visible_set.insert(entity) {
                self.always_visible_entities.push(entity);
            }
        } else if self.always_visible_set.remove(&entity)
            && let Some(pos) = self
                .always_visible_entities
                .iter()
                .position(|&e| e == entity)
        {
            self.always_visible_entities.swap_remove(pos);
        }
    }

    /// Clears the grid completely and marks it dirty for rebuild.
    pub fn clear(&mut self) {
        self.cells.clear();
        self.entity_to_cell.clear();
        self.always_visible_entities.clear();
        self.always_visible_set.clear();
        self.last_entity_count = usize::MAX;
        self.last_structural_revision = u64::MAX;
        self.needs_rebuild = true;
    }

    /// Returns all entities in the cell containing `pos`.
    #[must_use]
    pub fn query_cell(&self, pos: [f32; 3]) -> Option<&Vec<Entity>> {
        let cell = self.world_to_grid(pos);
        self.cells.get(&cell)
    }

    /// Iterates active grid cells overlapping `[cam_pos - view_distance, cam_pos + view_distance]`
    /// without allocating a temporary result `Vec`.
    pub fn for_each_cell_near_camera<F>(
        &self,
        cam_pos: cgmath::Vector3<f32>,
        view_distance: f32,
        mut callback: F,
    ) where
        F: FnMut(i32, i32, i32, &[Entity]),
    {
        if self.cells.is_empty() {
            return;
        }
        let min_cell = self.world_to_grid([
            cam_pos.x - view_distance,
            cam_pos.y - view_distance,
            cam_pos.z - view_distance,
        ]);
        let max_cell = self.world_to_grid([
            cam_pos.x + view_distance,
            cam_pos.y + view_distance,
            cam_pos.z + view_distance,
        ]);

        let volume_x = (max_cell.0 - min_cell.0 + 1).max(0) as usize;
        let volume_y = (max_cell.1 - min_cell.1 + 1).max(0) as usize;
        let volume_z = (max_cell.2 - min_cell.2 + 1).max(0) as usize;
        let total_volume = volume_x.saturating_mul(volume_y).saturating_mul(volume_z);

        if total_volume > self.cells.len().saturating_mul(2) {
            for (&(cx, cy, cz), entities) in &self.cells {
                if cx >= min_cell.0
                    && cx <= max_cell.0
                    && cy >= min_cell.1
                    && cy <= max_cell.1
                    && cz >= min_cell.2
                    && cz <= max_cell.2
                {
                    callback(cx, cy, cz, entities);
                }
            }
        } else {
            for cx in min_cell.0..=max_cell.0 {
                for cy in min_cell.1..=max_cell.1 {
                    for cz in min_cell.2..=max_cell.2 {
                        if let Some(entities) = self.cells.get(&(cx, cy, cz)) {
                            callback(cx, cy, cz, entities);
                        }
                    }
                }
            }
        }
    }

    /// Returns active grid cells overlapping `[cam_pos - view_distance, cam_pos + view_distance]`.
    #[must_use]
    pub fn query_cells_near_camera(
        &self,
        cam_pos: cgmath::Vector3<f32>,
        view_distance: f32,
    ) -> Vec<(i32, i32, i32, &[Entity])> {
        let min_cell = self.world_to_grid([
            cam_pos.x - view_distance,
            cam_pos.y - view_distance,
            cam_pos.z - view_distance,
        ]);
        let max_cell = self.world_to_grid([
            cam_pos.x + view_distance,
            cam_pos.y + view_distance,
            cam_pos.z + view_distance,
        ]);

        let volume_x = (max_cell.0 - min_cell.0 + 1).max(0) as usize;
        let volume_y = (max_cell.1 - min_cell.1 + 1).max(0) as usize;
        let volume_z = (max_cell.2 - min_cell.2 + 1).max(0) as usize;
        let total_volume = volume_x.saturating_mul(volume_y).saturating_mul(volume_z);

        let mut matching_cells = Vec::with_capacity(self.cells.len().min(total_volume).min(256));

        if total_volume > self.cells.len() {
            for (&(cx, cy, cz), entities) in &self.cells {
                if cx >= min_cell.0
                    && cx <= max_cell.0
                    && cy >= min_cell.1
                    && cy <= max_cell.1
                    && cz >= min_cell.2
                    && cz <= max_cell.2
                {
                    matching_cells.push((cx, cy, cz, entities.as_slice()));
                }
            }
        } else {
            for cx in min_cell.0..=max_cell.0 {
                for cy in min_cell.1..=max_cell.1 {
                    for cz in min_cell.2..=max_cell.2 {
                        if let Some(entities) = self.cells.get(&(cx, cy, cz)) {
                            matching_cells.push((cx, cy, cz, entities.as_slice()));
                        }
                    }
                }
            }
        }
        matching_cells
    }
}
