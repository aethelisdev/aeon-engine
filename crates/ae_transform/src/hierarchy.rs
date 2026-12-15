// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Transform hierarchy propagation and unconstrained kinematic velocity integration.
//!
//! Operates directly on [`ae_ecs::World`] using shared transform components from
//! [`ae_plugin_api`] without duplicating ECS storage wrappers.

use crate::matrix::compose_local_matrix;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    CharacterController, Collider, GlobalTransform, Parent, Position, RigidBody, Rotation, Scale,
    TransformDirty, Velocity,
};
use cgmath::SquareMatrix;
use std::collections::{HashMap, HashSet};

/// Integrates linear velocity into `Position` for entities not controlled by the physics solver,
/// marking translated entities with [`TransformDirty`] via `scratch` with zero steady-state allocations.
///
/// Entities holding neither `RigidBody` nor `Collider` advance by `vel * delta_time`
/// when `vel` is finite and non-zero and `delta_time` is finite and non-zero.
pub fn integrate_unconstrained_velocities_with_scratch(
    world: &mut World,
    delta_time: f32,
    scratch: &mut HierarchyTransformScratch,
) {
    if !delta_time.is_finite() || delta_time == 0.0 {
        return;
    }
    scratch.dirty_entities.clear();
    for (entity, pos, vel, rb, col) in world.query_mut::<(
        Entity,
        &mut Position,
        &Velocity,
        Option<&RigidBody>,
        Option<&Collider>,
    )>() {
        let is_finite_vel = vel.x.is_finite() && vel.y.is_finite() && vel.z.is_finite();
        let is_non_zero = vel.x != 0.0 || vel.y != 0.0 || vel.z != 0.0;
        if rb.is_none() && col.is_none() && is_finite_vel && is_non_zero {
            pos.x += vel.x * delta_time;
            pos.y += vel.y * delta_time;
            pos.z += vel.z * delta_time;
            scratch.dirty_entities.push(entity);
        }
    }
    for &entity in &scratch.dirty_entities {
        let _ = world.insert_one(entity, TransformDirty);
    }
}

/// Integrates linear velocity into `Position` for entities not controlled by the physics solver.
///
/// Convenience wrapper allocating a temporary [`HierarchyTransformScratch`]; hot simulation loops
/// should call [`integrate_unconstrained_velocities_with_scratch`].
pub fn integrate_unconstrained_velocities(world: &mut World, delta_time: f32) {
    let mut scratch = HierarchyTransformScratch::default();
    integrate_unconstrained_velocities_with_scratch(world, delta_time, &mut scratch);
}

fn propagate_subtree(
    world: &mut World,
    entity: Entity,
    parent_transform: &cgmath::Matrix4<f32>,
    parent_to_children: &HashMap<Entity, Vec<Entity>>,
    visited: &mut HashSet<Entity>,
    propagated: &mut Vec<Entity>,
    parent_is_dirty: bool,
) {
    if !visited.insert(entity) {
        return;
    }

    let self_is_dirty = world.has::<TransformDirty>(entity);
    let has_gt = world.has::<GlobalTransform>(entity);
    let is_dirty = parent_is_dirty || self_is_dirty || !has_gt;

    let global_matrix = if is_dirty {
        if !self_is_dirty {
            propagated.push(entity);
        }
        let local_matrix = compose_local_matrix(
            world.get_copied::<Position>(entity).ok(),
            world.get_copied::<Rotation>(entity).ok(),
            world.get_copied::<Scale>(entity).ok(),
        );
        let g_mat = parent_transform * local_matrix;
        if let Ok(gt) = world.get_mut::<GlobalTransform>(entity) {
            gt.0 = g_mat;
        } else {
            let _ = world.insert_one(entity, GlobalTransform(g_mat));
        }
        g_mat
    } else {
        world
            .get_copied::<GlobalTransform>(entity)
            .map(|gt| gt.0)
            .unwrap_or(*parent_transform)
    };

    if let Some(children) = parent_to_children.get(&entity) {
        for &child in children {
            propagate_subtree(
                world,
                child,
                &global_matrix,
                parent_to_children,
                visited,
                propagated,
                is_dirty,
            );
        }
    }
}

/// Reusable scratch buffers eliminating per-frame heap allocations during transform hierarchy
/// updates and dirty-marker cleanup.
#[derive(Debug, Default)]
pub struct HierarchyTransformScratch {
    parent_to_children: HashMap<Entity, Vec<Entity>>,
    visited: HashSet<Entity>,
    root_entities: HashSet<Entity>,
    dirty_entities: Vec<Entity>,
    propagated_entities: Vec<Entity>,
    list_pool: Vec<Vec<Entity>>,
}

impl HierarchyTransformScratch {
    /// Returns child entities whose `GlobalTransform` was updated by ancestor propagation without
    /// carrying a [`TransformDirty`] component of their own during the last update pass.
    #[must_use]
    #[inline]
    pub fn propagated_entities(&self) -> &[Entity] {
        &self.propagated_entities
    }

    fn clear_for_reuse(&mut self) {
        for (_, mut list) in self.parent_to_children.drain() {
            list.clear();
            self.list_pool.push(list);
        }
        self.visited.clear();
        self.root_entities.clear();
        self.dirty_entities.clear();
        self.propagated_entities.clear();
    }
}

/// Propagates hierarchy transforms from parent entities down to descendants into `GlobalTransform`,
/// and synchronizes standalone entities holding `GlobalTransform`.
///
/// Uses dirty propagation (`TransformDirty`): unchanged subtrees skip matrix multiplication.
pub fn update_hierarchy_transforms(world: &mut World) {
    let mut scratch = HierarchyTransformScratch::default();
    update_hierarchy_transforms_with_scratch(world, &mut scratch);
}

/// Zero-steady-state-allocation variant of [`update_hierarchy_transforms`] reusing `scratch`.
pub fn update_hierarchy_transforms_with_scratch(
    world: &mut World,
    scratch: &mut HierarchyTransformScratch,
) {
    scratch.clear_for_reuse();

    for (entity, parent_ref) in world.query::<(Entity, &Parent)>().iter() {
        if world.contains(parent_ref.0) {
            let list = scratch
                .parent_to_children
                .entry(parent_ref.0)
                .or_insert_with(|| scratch.list_pool.pop().unwrap_or_default());
            list.push(entity);
        }
    }

    if !scratch.parent_to_children.is_empty() {
        for &parent in scratch.parent_to_children.keys() {
            if !world.has::<Parent>(parent) {
                scratch.root_entities.insert(parent);
            }
        }

        let identity = cgmath::Matrix4::identity();
        for &root in &scratch.root_entities {
            let root_is_dirty = world.has::<TransformDirty>(root);
            propagate_subtree(
                world,
                root,
                &identity,
                &scratch.parent_to_children,
                &mut scratch.visited,
                &mut scratch.propagated_entities,
                root_is_dirty,
            );
        }
    }

    for (entity, (gt, _dirty, pos_opt, rot_opt, scale_opt)) in world
        .query_mut::<(
            Entity,
            (
                &mut GlobalTransform,
                &TransformDirty,
                Option<&Position>,
                Option<&Rotation>,
                Option<&Scale>,
            ),
        )>()
        .into_iter()
    {
        if !scratch.visited.contains(&entity) {
            gt.0 = compose_local_matrix(pos_opt.copied(), rot_opt.copied(), scale_opt.copied());
        }
    }
}

/// Clears [`TransformDirty`] marker components across all entities in `world` using `scratch`.
pub fn clear_transform_dirty_with_scratch(
    world: &mut World,
    scratch: &mut HierarchyTransformScratch,
) {
    scratch.dirty_entities.clear();
    for (entity, _) in world.query::<(Entity, &TransformDirty)>().iter() {
        scratch.dirty_entities.push(entity);
    }
    for &entity in &scratch.dirty_entities {
        let _ = world.remove_one::<TransformDirty>(entity);
    }
}

/// Clears [`TransformDirty`] marker components across all entities in `world`.
///
/// Allocates nothing when no entities currently carry [`TransformDirty`]. Call only after
/// hierarchy transforms, spatial grid partitioning, and any pending physics pose sync have
/// consumed the dirty markers for the current frame or mutation batch.
pub fn clear_transform_dirty(world: &mut World) {
    let mut scratch = HierarchyTransformScratch::default();
    clear_transform_dirty_with_scratch(world, &mut scratch);
}

/// Clears [`TransformDirty`] only from entities without physics simulation components
/// ([`RigidBody`], [`Collider`], or [`CharacterController`]).
///
/// Preserves [`TransformDirty`] on physics-driven entities when a frame renders before deferred
/// physics pose synchronization has run.
pub fn clear_non_physics_transform_dirty(world: &mut World) {
    let mut scratch = HierarchyTransformScratch::default();
    clear_non_physics_transform_dirty_with_scratch(world, &mut scratch);
}

/// Zero-steady-state-allocation variant of [`clear_non_physics_transform_dirty`] reusing `scratch`.
pub fn clear_non_physics_transform_dirty_with_scratch(
    world: &mut World,
    scratch: &mut HierarchyTransformScratch,
) {
    scratch.dirty_entities.clear();
    for (entity, (_, rb, col, kcc)) in world
        .query::<(
            Entity,
            (
                &TransformDirty,
                Option<&RigidBody>,
                Option<&Collider>,
                Option<&CharacterController>,
            ),
        )>()
        .iter()
    {
        if rb.is_none() && col.is_none() && kcc.is_none() {
            scratch.dirty_entities.push(entity);
        }
    }
    for &entity in &scratch.dirty_entities {
        let _ = world.remove_one::<TransformDirty>(entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_update_hierarchy_transforms_standalone_sync() {
        let mut world = World::new();
        let dirty_entity = world.spawn((
            Position::new(10.0, 5.0, -2.0),
            Rotation::identity(),
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::identity()),
            TransformDirty,
        ));
        let clean_sentinel = world.spawn((
            Position::new(99.0, 88.0, 77.0),
            Rotation::identity(),
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::identity()),
        ));

        update_hierarchy_transforms(&mut world);

        let gt_dirty = world
            .get_copied::<GlobalTransform>(dirty_entity)
            .expect("GlobalTransform query must succeed");
        assert_eq!(
            [gt_dirty.0.w.x, gt_dirty.0.w.y, gt_dirty.0.w.z],
            [10.0, 5.0, -2.0]
        );

        // Negative / static invariance: clean standalone entity without TransformDirty is skipped.
        let gt_clean = world
            .get_copied::<GlobalTransform>(clean_sentinel)
            .expect("Clean sentinel GlobalTransform query must succeed");
        assert_eq!(
            [gt_clean.0.w.x, gt_clean.0.w.y, gt_clean.0.w.z],
            [0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn test_update_hierarchy_transforms_dirty_propagation() {
        let mut world = World::new();
        let parent = world.spawn((
            Position::new(5.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            TransformDirty,
        ));
        let child = world.spawn((
            Parent(parent),
            Position::new(2.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
        ));

        update_hierarchy_transforms(&mut world);

        let child_gt = world
            .get_copied::<GlobalTransform>(child)
            .expect("Child GlobalTransform query must succeed");
        assert_eq!(child_gt.0.w.x, 7.0);
    }

    #[test]
    fn test_integrate_unconstrained_velocities_skips_physics_and_nan_dt() {
        let mut world = World::new();
        let mut scratch = HierarchyTransformScratch::default();
        let free_ent = world.spawn((
            Position::new(1.0, 2.0, 3.0),
            Velocity {
                x: 2.0,
                y: -4.0,
                z: 0.5,
            },
            GlobalTransform(cgmath::Matrix4::identity()),
        ));
        let bad_vel_ent = world.spawn((
            Position::new(5.0, 6.0, 7.0),
            Velocity {
                x: f32::NAN,
                y: 1.0,
                z: 0.0,
            },
        ));
        let physics_ent = world.spawn((
            Position::new(1.0, 2.0, 3.0),
            Velocity {
                x: 10.0,
                y: 10.0,
                z: 10.0,
            },
            RigidBody::default(),
        ));

        integrate_unconstrained_velocities_with_scratch(&mut world, f32::NAN, &mut scratch);
        integrate_unconstrained_velocities_with_scratch(&mut world, 0.0, &mut scratch);
        let unchanged = world.get_copied::<Position>(free_ent).expect("unchanged");
        assert_eq!([unchanged.x, unchanged.y, unchanged.z], [1.0, 2.0, 3.0]);
        assert!(!world.has::<TransformDirty>(free_ent));

        integrate_unconstrained_velocities_with_scratch(&mut world, 0.5, &mut scratch);

        let free_pos = world.get_copied::<Position>(free_ent).expect("free pos");
        assert_eq!([free_pos.x, free_pos.y, free_pos.z], [2.0, 0.0, 3.25]);
        assert!(world.has::<TransformDirty>(free_ent));

        update_hierarchy_transforms_with_scratch(&mut world, &mut scratch);
        let free_gt = world
            .get_copied::<GlobalTransform>(free_ent)
            .expect("free gt");
        assert_eq!(
            [free_gt.0.w.x, free_gt.0.w.y, free_gt.0.w.z],
            [2.0, 0.0, 3.25]
        );

        let bad_pos = world.get_copied::<Position>(bad_vel_ent).expect("bad pos");
        assert_eq!([bad_pos.x, bad_pos.y, bad_pos.z], [5.0, 6.0, 7.0]);
        assert!(!world.has::<TransformDirty>(bad_vel_ent));

        let phys_pos = world.get_copied::<Position>(physics_ent).expect("phys pos");
        assert_eq!([phys_pos.x, phys_pos.y, phys_pos.z], [1.0, 2.0, 3.0]);
        assert!(!world.has::<TransformDirty>(physics_ent));
    }

    #[test]
    fn test_clear_transform_dirty_and_non_physics_filtering() {
        let mut world = World::new();
        // Negative / empty boundary: clearing empty world must be a safe no-op.
        clear_transform_dirty(&mut world);
        clear_non_physics_transform_dirty(&mut world);

        let visual = world.spawn((Position::new(1.0, 2.0, 3.0), TransformDirty));
        let physics = world.spawn((
            Position::new(4.0, 5.0, 6.0),
            RigidBody::default(),
            TransformDirty,
        ));

        clear_non_physics_transform_dirty(&mut world);
        assert!(!world.has::<TransformDirty>(visual));
        assert!(world.has::<TransformDirty>(physics));

        clear_transform_dirty(&mut world);
        assert!(!world.has::<TransformDirty>(physics));
    }

    #[test]
    fn test_hierarchy_transform_scratch_reuses_buffers_and_handles_empty_world() {
        let mut empty_world = World::new();
        let mut scratch = HierarchyTransformScratch::default();
        update_hierarchy_transforms_with_scratch(&mut empty_world, &mut scratch);
        clear_non_physics_transform_dirty_with_scratch(&mut empty_world, &mut scratch);
        assert!(scratch.dirty_entities.is_empty());

        let mut world = World::new();
        let root = world.spawn((
            Position::new(3.0, 4.0, 5.0),
            Rotation::identity(),
            Scale::one(),
            TransformDirty,
        ));
        let child = world.spawn((
            Parent(root),
            Position::new(1.0, -2.0, 0.5),
            Rotation::identity(),
            Scale::one(),
        ));

        update_hierarchy_transforms_with_scratch(&mut world, &mut scratch);
        clear_non_physics_transform_dirty_with_scratch(&mut world, &mut scratch);
        let child_gt = world
            .get_copied::<GlobalTransform>(child)
            .expect("child gt must exist");
        assert_eq!(
            [child_gt.0.w.x, child_gt.0.w.y, child_gt.0.w.z],
            [4.0, 2.0, 5.5]
        );
        assert!(!world.has::<TransformDirty>(root));

        let dirty_cap = scratch.dirty_entities.capacity();
        let root_cap = scratch.root_entities.capacity();
        world
            .insert_one(root, TransformDirty)
            .expect("re-mark dirty");
        update_hierarchy_transforms_with_scratch(&mut world, &mut scratch);
        assert_eq!(scratch.dirty_entities.capacity(), dirty_cap);
        assert_eq!(scratch.root_entities.capacity(), root_cap);
    }
}
