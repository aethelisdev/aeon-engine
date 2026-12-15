// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Incremental ECS synchronization and always-visible classification for [`super::SpatialGrid`].

use super::grid::SpatialGrid;
use ae_ecs::{Entity, Without, World};
use ae_plugin_api::{
    CharacterController, GlobalTransform, Hidden, Name, Parent, PlayerTag, Position, RigidBody,
    RigidBodyType, Scale, TransformDirty, Velocity,
};

impl SpatialGrid {
    /// Synchronizes spatial grid with world entities via full rebuilds only on initial load
    /// or explicit invalidation (`mark_dirty`), and `O(delta)` incremental insert/remove/move
    /// updates for runtime spawned/despawned, unhidden, and moving entities.
    pub fn sync(&mut self, world: &World) {
        self.sync_with_physics_active(world, true);
    }

    /// Synchronizes spatial grid using `physics_active` and `world.structural_revision()` so clean
    /// static frames return in `O(1)` without scanning entities, while `Hidden` toggles and
    /// always-visible exemptions stay incrementally synchronized.
    pub fn sync_with_physics_active(&mut self, world: &World, physics_active: bool) {
        let current_count = world.len() as usize;
        let structural_rev = world.structural_revision();
        let needs_rebuild =
            self.needs_rebuild || (self.full_rebuild_count == 0 && current_count > 0);

        if needs_rebuild {
            self.rebuild_from_world(world, current_count, structural_rev);
            return;
        }

        let structure_changed = structural_rev != self.last_structural_revision;
        if !physics_active
            && !structure_changed
            && world.query::<&TransformDirty>().iter().next().is_none()
        {
            return;
        }

        self.reclaim_stale_or_hidden(world, structure_changed);

        let topology_changed = !self.scratch_stale_entities.is_empty()
            || current_count != self.last_entity_count
            || structure_changed;
        self.last_entity_count = current_count;
        self.last_structural_revision = structural_rev;

        self.collect_incremental_updates(
            world,
            physics_active,
            structure_changed,
            topology_changed,
        );
        self.apply_incremental_updates();
    }

    fn rebuild_from_world(&mut self, world: &World, current_count: usize, structural_rev: u64) {
        self.needs_rebuild = false;
        self.cells.clear();
        self.entity_to_cell.clear();
        self.always_visible_entities.clear();
        self.always_visible_set.clear();
        self.last_entity_count = current_count;
        self.last_structural_revision = structural_rev;
        self.full_rebuild_count += 1;

        for (entity, (pos, gt, name, rb, scale, kcc, player_tag, _visible)) in world
            .query::<(
                Entity,
                (
                    &Position,
                    Option<&GlobalTransform>,
                    Option<&Name>,
                    Option<&RigidBody>,
                    Option<&Scale>,
                    Option<&CharacterController>,
                    Option<&PlayerTag>,
                    Without<Hidden>,
                ),
            )>()
            .iter()
        {
            let world_pos = resolve_world_pos(pos, gt);
            self.insert(entity, world_pos);
            if is_always_visible_candidate(name, rb, scale, kcc, player_tag) {
                self.set_always_visible(entity, true);
            }
        }
        log::info!(
            "SpatialGrid full rebuild with {} entities. Active cells: {}, always_visible: {}",
            current_count,
            self.cells.len(),
            self.always_visible_entities.len()
        );
    }

    fn reclaim_stale_or_hidden(&mut self, world: &World, structure_changed: bool) {
        self.scratch_stale_entities.clear();
        if !structure_changed && self.entity_to_cell.len() == world.len() as usize {
            return;
        }
        for &entity in self.entity_to_cell.keys() {
            if !world.contains(entity) || world.has::<Hidden>(entity) {
                self.scratch_stale_entities.push(entity);
            }
        }
        for i in 0..self.scratch_stale_entities.len() {
            let stale = self.scratch_stale_entities[i];
            self.remove(stale);
        }
    }

    fn collect_incremental_updates(
        &mut self,
        world: &World,
        physics_active: bool,
        structure_changed: bool,
        topology_changed: bool,
    ) {
        self.scratch_dynamic_entities.clear();

        for (entity, (pos, gt, dirty, parent, vel, rb, scale, kcc, player_tag, name, _visible)) in
            world
                .query::<(
                    Entity,
                    (
                        &Position,
                        Option<&GlobalTransform>,
                        Option<&TransformDirty>,
                        Option<&Parent>,
                        Option<&Velocity>,
                        Option<&RigidBody>,
                        Option<&Scale>,
                        Option<&CharacterController>,
                        Option<&PlayerTag>,
                        Option<&Name>,
                        Without<Hidden>,
                    ),
                )>()
                .iter()
        {
            let is_new = topology_changed && !self.entity_to_cell.contains_key(&entity);
            let is_dynamic = is_new
                || dirty.is_some()
                || parent.is_some()
                || (physics_active
                    && (kcc.is_some()
                        || vel
                            .map(|v| v.x != 0.0 || v.y != 0.0 || v.z != 0.0)
                            .unwrap_or(false)
                        || matches!(rb.map(|r| r.body_type), Some(RigidBodyType::Dynamic))));
            let check_always_visible = is_new || structure_changed || dirty.is_some();

            if is_dynamic || check_always_visible {
                let world_pos = resolve_world_pos(pos, gt);
                let is_always_vis = is_always_visible_candidate(name, rb, scale, kcc, player_tag);
                self.scratch_dynamic_entities
                    .push((entity, world_pos, is_always_vis, is_dynamic));
            }
        }
    }

    fn apply_incremental_updates(&mut self) {
        for i in 0..self.scratch_dynamic_entities.len() {
            let (entity, world_pos, is_always_vis, is_dynamic) = self.scratch_dynamic_entities[i];
            self.set_always_visible(entity, is_always_vis);

            if !is_dynamic {
                continue;
            }
            let new_cell = self.world_to_grid(world_pos);
            let current_cell = self.entity_to_cell.get(&entity).copied();

            if current_cell != Some(new_cell) {
                if let Some(old_cell) = current_cell
                    && let Some(vec) = self.cells.get_mut(&old_cell)
                    && let Some(idx) = vec.iter().position(|&e| e == entity)
                {
                    vec.swap_remove(idx);
                    if vec.is_empty() {
                        self.cells.remove(&old_cell);
                    }
                }
                self.cells.entry(new_cell).or_default().push(entity);
                self.entity_to_cell.insert(entity, new_cell);
            }
        }
    }
}

#[inline]
fn resolve_world_pos(pos: &Position, gt: Option<&GlobalTransform>) -> [f32; 3] {
    if let Some(gt_val) = gt {
        [gt_val.0.w.x, gt_val.0.w.y, gt_val.0.w.z]
    } else {
        [pos.x, pos.y, pos.z]
    }
}

#[inline]
fn is_always_visible_candidate(
    name: Option<&Name>,
    rb: Option<&RigidBody>,
    scale: Option<&Scale>,
    kcc: Option<&CharacterController>,
    player_tag: Option<&PlayerTag>,
) -> bool {
    if kcc.is_some() || player_tag.is_some() {
        return true;
    }
    if rb.is_some_and(|r| r.body_type == RigidBodyType::Static) {
        return true;
    }
    if scale.is_some_and(|s| s.x >= 20.0 || s.z >= 20.0) {
        return true;
    }
    name.is_some_and(|n| {
        let s = n.0.as_bytes();
        s.windows(6).any(|w| w.eq_ignore_ascii_case(b"ground"))
            || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"floor"))
            || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"zemin"))
            || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"plane"))
    })
}
