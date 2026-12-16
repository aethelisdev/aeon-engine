// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime collider enable/disable controller preserving dynamic body mass without doubling,
//! waking overlapping sleepers on reactivation, and invalidating passive pairs on teleports.

use ae_plugin_api::ColliderShape2D;
use glam::Vec2;
use rapier2d::prelude::{ColliderHandle, MassProperties, Pose, QueryFilter, RigidBodyHandle};

use crate::geometry::shapes::build_rapier_shape;
use crate::sync::colliders::compute_shape_digest;
use crate::sync::pose_tracker::Pose2Bits;
use crate::sync::state::{
    SavedMassGuard2D, sorted_map_get, sorted_map_remove, sorted_map_upsert, sorted_vec_contains,
    sorted_vec_insert_key,
};
use crate::world::Physics2DWorld;

/// Updates a registered entity's primary Rapier collider shape in place, synchronizes `shape_digest`,
/// wakes affected bodies, and records the handle for immediate BVH update.
pub fn apply_collider_shape_update(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    shape: &ColliderShape2D,
    world_scale: Vec2,
    moved_colliders: &mut Vec<ColliderHandle>,
) -> bool {
    if !world_scale.x.is_finite() || !world_scale.y.is_finite() {
        return false;
    }
    let Some(handle) = world.ecs_sync.collider_handle(entity_bits) else {
        return false;
    };
    let Ok(new_shape) = build_rapier_shape(shape, world_scale) else {
        return false;
    };
    let Some(parent_handle) = world.collider_set.get_mut(handle).map(|col| {
        col.set_shape(new_shape);
        col.parent()
    }) else {
        return false;
    };
    if let Some(meta) = world.ecs_sync.entity_to_collider.get_mut(&entity_bits) {
        meta.shape_digest = compute_shape_digest(shape);
    }
    if let Some(rb_h) = parent_handle
        && let Some(rb) = world.rigid_body_set.get_mut(rb_h)
    {
        rb.wake_up(true);
    }
    wake_bodies_paired_with_collider(world, handle);
    moved_colliders.push(handle);
    true
}

/// Updates a registered entity's primary Rapier collider pose (relative or world) in place,
/// synchronizes `last_local_pose`, wakes affected bodies, and records it for immediate BVH update.
pub fn apply_collider_pose_update(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    pose: Pose,
    has_parent_body: bool,
    moved_colliders: &mut Vec<ColliderHandle>,
) -> bool {
    if !pose.translation.x.is_finite()
        || !pose.translation.y.is_finite()
        || !pose.rotation.angle().is_finite()
    {
        return false;
    }
    let Some(handle) = world.ecs_sync.collider_handle(entity_bits) else {
        return false;
    };
    let Some(parent_handle) = world.collider_set.get_mut(handle).map(|col| {
        if has_parent_body && col.parent().is_some() {
            col.set_position_wrt_parent(pose);
        } else {
            col.set_position(pose);
        }
        col.parent()
    }) else {
        return false;
    };
    if let Some(meta) = world.ecs_sync.entity_to_collider.get_mut(&entity_bits) {
        meta.last_local_pose = Pose2Bits::from_pose(pose.translation, pose.rotation.angle());
    }
    if parent_handle.is_none() {
        mark_passive_contacts_invalidated(world, entity_bits);
    } else if let Some(rb_h) = parent_handle
        && let Some(rb) = world.rigid_body_set.get_mut(rb_h)
    {
        rb.wake_up(true);
    }
    wake_bodies_paired_with_collider(world, handle);
    moved_colliders.push(handle);
    true
}

/// Enables or disables all Rapier colliders owned by `entity_bits` (single or `CompositeGrid`),
/// guarding dynamic body mass against zeroing/doubling and waking sleepers cleanly.
pub fn apply_collider_enabled_state(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    enabled: bool,
) -> bool {
    let mut updated = false;
    if let Some(handle) = world.ecs_sync.collider_handle(entity_bits) {
        updated |= set_single_collider_enabled(world, handle, enabled);
    }
    if let Some(cache) = world.ecs_sync.composite_caches.get(&entity_bits) {
        let chunk_handles: Vec<ColliderHandle> = cache.chunk_handles().collect();
        for handle in chunk_handles {
            updated |= set_single_collider_enabled(world, handle, enabled);
        }
    }
    updated
}

/// Applies `enabled` to one Rapier collider while upholding dynamic body mass invariants and wakeups.
pub fn set_single_collider_enabled(
    world: &mut Physics2DWorld,
    col_handle: ColliderHandle,
    enabled: bool,
) -> bool {
    let Some((was_enabled, parent_handle)) = world
        .collider_set
        .get(col_handle)
        .map(|c| (c.is_enabled(), c.parent()))
    else {
        return false;
    };
    if was_enabled == enabled {
        return false;
    }

    if !enabled {
        guard_body_mass_before_disable(world, col_handle, parent_handle);
        if let Some(col) = world.collider_set.get_mut(col_handle) {
            col.set_enabled(false);
        }
        world
            .hooks
            .drop_through_colliders
            .remove(&col_handle.into_raw_parts());
        wake_bodies_paired_with_collider(world, col_handle);
    } else {
        if let Some(col) = world.collider_set.get_mut(col_handle) {
            col.set_enabled(true);
        }
        restore_body_mass_after_enable(world, parent_handle);
        wake_overlapping_bodies(world, col_handle, parent_handle);
    }
    true
}

/// Marks `entity_bits` as teleported/moved so passive-sleep contact retention never keeps stale
/// overlaps, and wakes any sleeping dynamic bodies currently touching `entity_bits`.
pub fn mark_passive_contacts_invalidated(world: &mut Physics2DWorld, entity_bits: u64) {
    sorted_vec_insert_key(
        &mut world.ecs_sync.invalidated_passive_entities,
        entity_bits,
    );
    if let Some(col_h) = world.ecs_sync.collider_handle(entity_bits) {
        wake_bodies_paired_with_collider(world, col_h);
    }
    if let Some(cache) = world.ecs_sync.composite_caches.get(&entity_bits) {
        let handles: Vec<ColliderHandle> = cache.chunk_handles().collect();
        for h in handles {
            wake_bodies_paired_with_collider(world, h);
        }
    }
    if let Some(rb_h) = world.ecs_sync.body_handle(entity_bits) {
        let attached: Vec<ColliderHandle> = world
            .rigid_body_set
            .get(rb_h)
            .map(|rb| rb.colliders().to_vec())
            .unwrap_or_default();
        for h in attached {
            wake_bodies_paired_with_collider(world, h);
        }
    }
}

fn guard_body_mass_before_disable(
    world: &mut Physics2DWorld,
    disabling_col: ColliderHandle,
    parent_handle: Option<RigidBodyHandle>,
) {
    let Some(rb_h) = parent_handle else {
        return;
    };
    let Some(&parent_bits) = world.ecs_sync.body_to_entity.get(&rb_h.into_raw_parts()) else {
        return;
    };
    if sorted_vec_contains(&world.ecs_sync.bodies_with_mass_override, parent_bits) {
        return;
    }
    if sorted_map_get(&world.ecs_sync.disabled_mass_guards, parent_bits).is_some() {
        return;
    }
    let Some(rb) = world.rigid_body_set.get_mut(rb_h) else {
        return;
    };
    if !rb.is_dynamic() {
        return;
    }
    let any_other_enabled = rb.colliders().iter().any(|&other_h| {
        other_h != disabling_col
            && world
                .collider_set
                .get(other_h)
                .is_some_and(|c| c.is_enabled())
    });
    if any_other_enabled {
        return;
    }

    rb.recompute_mass_properties_from_colliders(&world.collider_set);
    let saved = SavedMassGuard2D::from_rapier(&rb.mass_properties().local_mprops);
    if saved.mass > 0.0 {
        sorted_map_upsert(&mut world.ecs_sync.disabled_mass_guards, parent_bits, saved);
        rb.set_additional_mass_properties(saved.to_rapier(), false);
    }
}

fn restore_body_mass_after_enable(
    world: &mut Physics2DWorld,
    parent_handle: Option<RigidBodyHandle>,
) {
    let Some(rb_h) = parent_handle else {
        return;
    };
    let Some(&parent_bits) = world.ecs_sync.body_to_entity.get(&rb_h.into_raw_parts()) else {
        return;
    };
    if sorted_map_remove(&mut world.ecs_sync.disabled_mass_guards, parent_bits).is_none() {
        return;
    }
    let authored = sorted_map_get(&world.ecs_sync.authored_additional_mprops, parent_bits)
        .map_or_else(MassProperties::default, SavedMassGuard2D::to_rapier);
    if let Some(rb) = world.rigid_body_set.get_mut(rb_h) {
        rb.set_additional_mass_properties(authored, true);
        rb.recompute_mass_properties_from_colliders(&world.collider_set);
    }
}

fn wake_bodies_paired_with_collider(world: &mut Physics2DWorld, target: ColliderHandle) {
    let target_raw = target.into_raw_parts();
    let mut bodies_to_wake = [None; 8];
    let mut overflow: Vec<RigidBodyHandle> = Vec::new();
    let mut count = 0usize;

    let mut push_body = |h: RigidBodyHandle| {
        if count < bodies_to_wake.len() {
            bodies_to_wake[count] = Some(h);
            count += 1;
        } else {
            overflow.push(h);
        }
    };

    for &(a, b) in world
        .ecs_sync
        .events
        .active_solid_contacts
        .iter()
        .chain(world.ecs_sync.events.active_sensor_overlaps.iter())
    {
        let other_raw = if a == target_raw {
            b
        } else if b == target_raw {
            a
        } else {
            continue;
        };
        let other_h = ColliderHandle::from_raw_parts(other_raw.0, other_raw.1);
        if let Some(p) = world.collider_set.get(other_h).and_then(|c| c.parent()) {
            push_body(p);
        }
    }

    for rb_h in bodies_to_wake.into_iter().flatten().chain(overflow) {
        if let Some(rb) = world.rigid_body_set.get_mut(rb_h) {
            rb.wake_up(true);
        }
    }
}

fn wake_overlapping_bodies(
    world: &mut Physics2DWorld,
    col_handle: ColliderHandle,
    parent_handle: Option<RigidBodyHandle>,
) {
    if let Some(rb_h) = parent_handle
        && let Some(rb) = world.rigid_body_set.get_mut(rb_h)
    {
        rb.wake_up(true);
    }
    let Some(col) = world.collider_set.get(col_handle) else {
        return;
    };
    let pose = *col.position();
    let q_pipeline = world.broad_phase.as_query_pipeline(
        world.narrow_phase.query_dispatcher(),
        &world.rigid_body_set,
        &world.collider_set,
        QueryFilter::default(),
    );

    let mut handles = Vec::new();
    for (other_h, other_col) in q_pipeline.intersect_shape(pose, col.shape()) {
        if other_h != col_handle
            && other_col.is_enabled()
            && let Some(rb_h) = other_col.parent()
        {
            handles.push(rb_h);
        }
    }
    for rb_h in handles {
        if let Some(rb) = world.rigid_body_set.get_mut(rb_h) {
            rb.wake_up(true);
        }
    }
}
