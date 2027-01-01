// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS -> Rapier2D collider hierarchy, negative-scale pose mirroring, material hot-reload, and shape caching.

use std::collections::BTreeMap;

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Collider2D, ColliderMaterial2D, ColliderShape2D, Effector2D, EffectorKind2D, Parent,
    Physics2DSettings, RigidBody2D,
};
use glam::Vec2;
use rapier2d::prelude::{
    ActiveCollisionTypes, ActiveEvents, ActiveHooks, ColliderBuilder, ColliderHandle, LockedAxes,
    Pose, RigidBodyHandle, RigidBodySet, Rot2,
};

use crate::determinism::sincos_f32;
use crate::geometry::shapes::build_rapier_shape;
use crate::hooks::{
    ConveyorSurfaceConfig2D, OneWaySurfaceConfig2D, PhysicsHooks2D, enable_collider_hook_flags,
};
use crate::sync::broadphase::collision_groups_for_collider;
use crate::sync::collider_control::{
    mark_passive_contacts_invalidated, set_single_collider_enabled,
};
use crate::sync::materials::{
    MaterialBinding2D, apply_material_to_collider, configure_collider_material,
};
use crate::sync::pose_tracker::{Pose2Bits, normalize_angle_rad};
use crate::sync::scale_shear::{
    PlanarTransform2D, record_and_warn_shear_once, resolve_entity_planar_transform,
};
use crate::sync::state::{ColliderMeta2D, sorted_map_get, sorted_map_remove};
use crate::world::Physics2DWorld;

const MAX_ANCESTOR_WALK: usize = 1024;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

struct ColliderSyncDesc<'a> {
    entity_bits: u64,
    parent_bits: Option<u64>,
    parent_handle: Option<RigidBodyHandle>,
    collider: &'a Collider2D,
    settings: &'a Physics2DSettings,
    world_scale: Vec2,
    shape_digest: u64,
    scale_changed: bool,
    matrix_changed: bool,
    target_pose: Pose,
    local_bits: Pose2Bits,
    effective_material_override: Option<ColliderMaterial2D>,
    effector: Option<Effector2D>,
}

impl Physics2DWorld {
    pub(crate) fn remove_single_collider(&mut self, entity_bits: u64) {
        if let Some(meta) = self.ecs_sync.entity_to_collider.remove(&entity_bits) {
            self.ecs_sync.events.emit_despawn_exits_and_remove(
                &self.collider_set,
                &self.ecs_sync.collider_to_entity,
                &self.ecs_sync.body_to_entity,
                meta.handle,
            );
            self.hooks.remove_collider(meta.handle);
            self.ecs_sync
                .collider_to_entity
                .remove(&meta.handle.into_raw_parts());
            self.collider_set.remove(
                meta.handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
        }
        self.ecs_sync.scale_cache.remove(entity_bits);
        self.ecs_sync
            .pose_tracker
            .last_written_visual_pose
            .remove(&entity_bits);
    }

    pub(crate) fn sync_colliders_ecs(
        &mut self,
        ecs: &World,
        settings: &Physics2DSettings,
        matrix_changed: bool,
    ) {
        let mut collider_entities = std::mem::take(&mut self.ecs_sync.scratch_children_queue);
        collider_entities.clear();
        self.ecs_sync.ecs_stay_collision_entities.clear();
        self.ecs_sync.ecs_stay_trigger_entities.clear();
        for (entity, _) in ecs.query::<(Entity, &Collider2D)>().iter() {
            collider_entities.push(entity);
        }
        collider_entities.sort_by_key(|e| e.to_bits().get());

        for &entity in &collider_entities {
            let Ok(col_comp) = ecs.inspect::<Collider2D, _>(entity, Clone::clone) else {
                continue;
            };
            let entity_bits = entity.to_bits().get();
            if col_comp.report_stay_events {
                if col_comp.is_sensor {
                    self.ecs_sync.ecs_stay_trigger_entities.push(entity_bits);
                } else {
                    self.ecs_sync.ecs_stay_collision_entities.push(entity_bits);
                }
            }
            let Some(tf) = resolve_entity_planar_transform(ecs, entity) else {
                continue;
            };
            record_and_warn_shear_once(
                &mut self.ecs_sync.shear_warned_entities,
                entity_bits,
                tf.had_shear,
            );

            let parent_body_info =
                find_owning_body_ancestor(ecs, entity, &self.ecs_sync.entity_to_body);
            let (parent_bits, parent_handle) = match parent_body_info {
                Some((bits, handle)) => (Some(bits), Some(handle)),
                None => (None, None),
            };
            let target_pose = compute_collider_pose(ecs, &col_comp, &tf, parent_bits);
            let effective_material_override =
                resolve_collider_density_override(ecs, parent_bits, &col_comp, settings);

            let shape_digest = compute_shape_digest(&col_comp.shape);
            let scale_changed = self
                .ecs_sync
                .scale_cache
                .check_and_update(entity_bits, tf.scale);
            let local_bits =
                Pose2Bits::from_pose(target_pose.translation, target_pose.rotation.angle());
            let effector = ecs.get_copied::<Effector2D>(entity).ok();

            let mut desc = ColliderSyncDesc {
                entity_bits,
                parent_bits,
                parent_handle,
                collider: &col_comp,
                settings,
                world_scale: tf.scale,
                shape_digest,
                scale_changed,
                matrix_changed,
                target_pose,
                local_bits,
                effective_material_override,
                effector,
            };

            if matches!(col_comp.shape, ColliderShape2D::CompositeGrid { .. }) {
                self.sync_composite_collider(&desc, tf.position, tf.angle_rad);
                continue;
            }

            if let Some(existing) = self.ecs_sync.entity_to_collider.get(&entity_bits).cloned() {
                if existing.parent_body_entity_bits != parent_bits {
                    self.remove_single_collider(entity_bits);
                    desc.scale_changed = self
                        .ecs_sync
                        .scale_cache
                        .check_and_update(entity_bits, tf.scale);
                    self.spawn_single_collider(&desc);
                } else {
                    self.update_existing_collider(&existing, &desc);
                }
            } else {
                self.spawn_single_collider(&desc);
            }

            self.ecs_sync
                .pose_tracker
                .record_visual_pose(entity_bits, tf.position, tf.angle_rad);
        }

        collider_entities.clear();
        self.ecs_sync.scratch_children_queue = collider_entities;
    }

    fn sync_composite_collider(
        &mut self,
        desc: &ColliderSyncDesc<'_>,
        world_pos: Vec2,
        world_angle: f32,
    ) {
        let entity_bits = desc.entity_bits;
        if self.ecs_sync.entity_to_collider.contains_key(&entity_bits) {
            self.remove_single_collider(entity_bits);
        }
        let mut cache = self
            .ecs_sync
            .composite_caches
            .remove(&entity_bits)
            .unwrap_or_default();
        let old_handles: Vec<ColliderHandle> = cache.chunk_handles().collect();
        for h in old_handles {
            self.hooks.remove_collider(h);
            self.ecs_sync.events.remove_collider(h);
            self.ecs_sync.collider_to_entity.remove(&h.into_raw_parts());
        }

        let mut col_cfg = desc.collider.clone();
        if desc.effective_material_override.is_some() {
            col_cfg.material_override = desc.effective_material_override;
        }
        cache.sync_grid_with_pose(
            self,
            desc.parent_handle,
            &col_cfg,
            desc.settings,
            desc.world_scale.abs(),
            desc.target_pose,
        );
        let (active_events, force_threshold, active_col_types) = collider_event_flags(&col_cfg);
        for h in cache.chunk_handles() {
            self.ecs_sync
                .collider_to_entity
                .insert(h.into_raw_parts(), entity_bits);
            if let Some(col) = self.collider_set.get_mut(h) {
                col.set_enabled(col_cfg.enabled);
                col.set_active_events(active_events);
                col.set_contact_force_event_threshold(force_threshold);
                col.set_active_collision_types(active_col_types);
            }
            sync_collider_hooks(
                &mut self.hooks,
                &mut self.collider_set,
                &self.rigid_body_set,
                h,
                col_cfg.layer,
                col_cfg.is_sensor,
                desc.effector,
            );
            if desc.parent_handle.is_none() {
                self.ecs_sync.scratch_moved_colliders.push(h);
            }
        }
        self.ecs_sync.composite_caches.insert(entity_bits, cache);
        self.ecs_sync
            .pose_tracker
            .record_visual_pose(entity_bits, world_pos, world_angle);
    }

    fn spawn_single_collider(&mut self, desc: &ColliderSyncDesc<'_>) {
        let shape = match build_rapier_shape(&desc.collider.shape, desc.world_scale) {
            Ok(s) => s,
            Err(err) => {
                log::warn!(
                    "Skipping invalid 2D collider on entity {}: {err}",
                    desc.entity_bits
                );
                return;
            }
        };

        let mut effective_col = desc.collider.clone();
        if desc.effective_material_override.is_some() {
            effective_col.material_override = desc.effective_material_override;
        }
        let mat_binding = MaterialBinding2D::resolve(&effective_col, desc.settings);
        let groups = collision_groups_for_collider(&effective_col, desc.settings);

        let (active_events, force_threshold, active_col_types) =
            collider_event_flags(&effective_col);
        let mut rapier_col = ColliderBuilder::new(shape)
            .collision_groups(groups)
            .sensor(effective_col.is_sensor)
            .enabled(effective_col.enabled)
            .active_events(active_events)
            .contact_force_event_threshold(force_threshold)
            .active_collision_types(active_col_types)
            .position(desc.target_pose)
            .build();
        configure_collider_material(&mut rapier_col, mat_binding.resolved);

        let handle = match desc.parent_handle {
            Some(rb) => {
                if effective_col.enabled
                    && let Some(p_bits) = desc.parent_bits
                    && sorted_map_remove(&mut self.ecs_sync.disabled_mass_guards, p_bits).is_some()
                    && let Some(body) = self.rigid_body_set.get_mut(rb)
                {
                    let reset = sorted_map_get(&self.ecs_sync.authored_additional_mprops, p_bits)
                        .map_or_else(rapier2d::prelude::MassProperties::default, |g| {
                            g.to_rapier()
                        });
                    body.set_additional_mass_properties(reset, false);
                }
                self.collider_set
                    .insert_with_parent(rapier_col, rb, &mut self.rigid_body_set)
            }
            None => self.collider_set.insert(rapier_col),
        };

        self.ecs_sync
            .collider_to_entity
            .insert(handle.into_raw_parts(), desc.entity_bits);
        sync_collider_hooks(
            &mut self.hooks,
            &mut self.collider_set,
            &self.rigid_body_set,
            handle,
            effective_col.layer,
            effective_col.is_sensor,
            desc.effector,
        );
        self.ecs_sync.entity_to_collider.insert(
            desc.entity_bits,
            ColliderMeta2D {
                handle,
                parent_body_entity_bits: desc.parent_bits,
                shape_digest: desc.shape_digest,
                material_binding: mat_binding,
                layer: effective_col.layer,
                filter_override: effective_col.filter_override,
                last_local_pose: desc.local_bits,
            },
        );
        self.ecs_sync.scratch_moved_colliders.push(handle);
    }

    fn update_existing_collider(&mut self, existing: &ColliderMeta2D, desc: &ColliderSyncDesc<'_>) {
        let handle = existing.handle;
        let shape_changed = existing.shape_digest != desc.shape_digest || desc.scale_changed;
        if shape_changed {
            match build_rapier_shape(&desc.collider.shape, desc.world_scale) {
                Ok(new_shape) => {
                    if let Some(col) = self.collider_set.get_mut(handle) {
                        col.set_shape(new_shape);
                    }
                    self.ecs_sync.scratch_moved_colliders.push(handle);
                }
                Err(err) => {
                    log::warn!(
                        "Keeping previous shape on entity {} after invalid update: {err}",
                        desc.entity_bits
                    );
                }
            }
        }

        let mut effective_col = desc.collider.clone();
        if desc.effective_material_override.is_some() {
            effective_col.material_override = desc.effective_material_override;
        }
        let updated_mat = existing
            .material_binding
            .check_dirty(&effective_col, desc.settings);
        if let Some(new_binding) = updated_mat {
            apply_material_to_collider(
                &mut self.collider_set,
                &mut self.rigid_body_set,
                handle,
                new_binding.resolved,
                true,
            );
        }

        let groups_changed = desc.matrix_changed
            || existing.layer != effective_col.layer
            || existing.filter_override != effective_col.filter_override;
        let pose_changed = existing.last_local_pose != desc.local_bits;

        let (active_events, force_threshold, active_col_types) =
            collider_event_flags(&effective_col);
        set_single_collider_enabled(self, handle, effective_col.enabled);
        if let Some(col) = self.collider_set.get_mut(handle) {
            if groups_changed {
                col.set_collision_groups(collision_groups_for_collider(
                    &effective_col,
                    desc.settings,
                ));
            }
            if col.is_sensor() != effective_col.is_sensor {
                col.set_sensor(effective_col.is_sensor);
            }
            if col.active_events() != active_events {
                col.set_active_events(active_events);
            }
            if (col.contact_force_event_threshold() - force_threshold).abs() > f32::EPSILON {
                col.set_contact_force_event_threshold(force_threshold);
            }
            if col.active_collision_types() != active_col_types {
                col.set_active_collision_types(active_col_types);
            }
            if pose_changed {
                if desc.parent_handle.is_some() {
                    col.set_position_wrt_parent(desc.target_pose);
                } else {
                    col.set_position(desc.target_pose);
                }
                self.ecs_sync.scratch_moved_colliders.push(handle);
            }
        }
        if pose_changed && desc.parent_handle.is_none() {
            mark_passive_contacts_invalidated(self, desc.entity_bits);
        }

        if let Some(meta) = self.ecs_sync.entity_to_collider.get_mut(&desc.entity_bits) {
            meta.shape_digest = desc.shape_digest;
            if let Some(new_binding) = updated_mat {
                meta.material_binding = new_binding;
            }
            meta.layer = effective_col.layer;
            meta.filter_override = effective_col.filter_override;
            meta.last_local_pose = desc.local_bits;
        }
        sync_collider_hooks(
            &mut self.hooks,
            &mut self.collider_set,
            &self.rigid_body_set,
            handle,
            effective_col.layer,
            effective_col.is_sensor,
            desc.effector,
        );
    }
}

fn collider_event_flags(col: &Collider2D) -> (ActiveEvents, f32, ActiveCollisionTypes) {
    let all_dynamic_or_kinematic = ActiveCollisionTypes::default()
        | ActiveCollisionTypes::KINEMATIC_FIXED
        | ActiveCollisionTypes::KINEMATIC_KINEMATIC;
    if col.is_sensor {
        return (
            ActiveEvents::COLLISION_EVENTS,
            0.0,
            all_dynamic_or_kinematic,
        );
    }
    if col.report_collision_events {
        let threshold = if col.contact_force_threshold.is_finite() {
            col.contact_force_threshold.max(0.0)
        } else {
            0.0
        };
        return (
            ActiveEvents::COLLISION_EVENTS | ActiveEvents::CONTACT_FORCE_EVENTS,
            threshold,
            all_dynamic_or_kinematic,
        );
    }
    (ActiveEvents::empty(), 0.0, ActiveCollisionTypes::default())
}

fn sync_collider_hooks(
    hooks: &mut PhysicsHooks2D,
    collider_set: &mut rapier2d::prelude::ColliderSet,
    rigid_body_set: &RigidBodySet,
    handle: ColliderHandle,
    layer: u8,
    is_sensor: bool,
    effector: Option<Effector2D>,
) {
    let raw = handle.into_raw_parts();
    hooks.collider_layers.insert(raw, layer);
    hooks.oneway_surfaces.remove(&raw);
    hooks.conveyor_surfaces.remove(&raw);

    if !is_sensor
        && collider_set
            .get(handle)
            .and_then(|c| c.parent())
            .and_then(|rb_h| rigid_body_set.get(rb_h))
            .is_some_and(|rb| {
                rb.is_dynamic() && rb.locked_axes().contains(LockedAxes::ROTATION_LOCKED)
            })
    {
        enable_collider_hook_flags(collider_set, handle, ActiveHooks::MODIFY_SOLVER_CONTACTS);
    }

    let Some(eff) = effector else {
        return;
    };
    if !eff.enabled || is_sensor {
        return;
    }
    match eff.kind {
        EffectorKind2D::PlatformOneWay { .. } => {
            if let Some(cfg) = OneWaySurfaceConfig2D::from_effector(&eff) {
                hooks.oneway_surfaces.insert(raw, cfg);
                enable_collider_hook_flags(
                    collider_set,
                    handle,
                    ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::MODIFY_SOLVER_CONTACTS,
                );
            }
        }
        EffectorKind2D::SurfaceConveyor { .. } => {
            if let Some(cfg) = ConveyorSurfaceConfig2D::from_effector(&eff) {
                hooks.conveyor_surfaces.insert(raw, cfg);
                enable_collider_hook_flags(
                    collider_set,
                    handle,
                    ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::MODIFY_SOLVER_CONTACTS,
                );
            }
        }
        _ => {}
    }
}

/// Computes Rapier collider pose (`wrt_parent` if attached to a rigid body, else world),
/// entity world planar scale, and whether a rigid-body owner exists.
#[must_use]
pub fn compute_collider_pose_for_entity(
    ecs: &World,
    entity: Entity,
    collider: &Collider2D,
    entity_to_body: &BTreeMap<u64, RigidBodyHandle>,
) -> Option<(Pose, Vec2, bool)> {
    let tf = resolve_entity_planar_transform(ecs, entity)?;
    let parent = find_owning_body_ancestor(ecs, entity, entity_to_body);
    let parent_bits = parent.map(|(bits, _)| bits);
    let pose = compute_collider_pose(ecs, collider, &tf, parent_bits);
    Some((pose, tf.scale, parent.is_some()))
}

fn find_owning_body_ancestor(
    ecs: &World,
    collider_entity: Entity,
    entity_to_body: &BTreeMap<u64, RigidBodyHandle>,
) -> Option<(u64, RigidBodyHandle)> {
    let self_bits = collider_entity.to_bits().get();
    if let Some(&handle) = entity_to_body.get(&self_bits) {
        return Some((self_bits, handle));
    }

    let mut steps = 0usize;
    let mut cursor = ecs.get_copied::<Parent>(collider_entity).ok().map(|p| p.0);
    while let Some(ancestor) = cursor {
        if !ecs.contains(ancestor) || steps >= MAX_ANCESTOR_WALK {
            break;
        }
        steps += 1;
        let bits = ancestor.to_bits().get();
        if let Some(&handle) = entity_to_body.get(&bits) {
            return Some((bits, handle));
        }
        cursor = ecs.get_copied::<Parent>(ancestor).ok().map(|p| p.0);
    }
    None
}

fn compute_collider_pose(
    ecs: &World,
    collider_col: &Collider2D,
    col_tf: &PlanarTransform2D,
    parent_bits: Option<u64>,
) -> Pose {
    let mirror_sign = if col_tf.scale.x * col_tf.scale.y < 0.0 {
        -1.0_f32
    } else {
        1.0_f32
    };
    let ox = if collider_col.offset[0].is_finite() {
        collider_col.offset[0] * col_tf.scale.x
    } else {
        0.0
    };
    let oy = if collider_col.offset[1].is_finite() {
        collider_col.offset[1] * col_tf.scale.y
    } else {
        0.0
    };
    let offset_rot = if collider_col.rotation_offset_rad.is_finite() {
        mirror_sign * collider_col.rotation_offset_rad
    } else {
        0.0
    };

    let p_tf = parent_bits
        .and_then(Entity::from_bits)
        .and_then(|p_ent| resolve_entity_planar_transform(ecs, p_ent));
    let Some(p_tf) = p_tf else {
        let (s, c) = sincos_f32(col_tf.angle_rad);
        let world_pos = col_tf.position + Vec2::new(c * ox - s * oy, s * ox + c * oy);
        let world_angle = normalize_angle_rad(col_tf.angle_rad + offset_rot);
        return Pose::from_parts(world_pos, Rot2::from_angle(world_angle));
    };

    let d_world = col_tf.position - p_tf.position;
    let (s_neg, c_neg) = sincos_f32(-p_tf.angle_rad);
    let d_local_to_p = Vec2::new(
        c_neg * d_world.x - s_neg * d_world.y,
        s_neg * d_world.x + c_neg * d_world.y,
    );
    let rel_angle = normalize_angle_rad(col_tf.angle_rad - p_tf.angle_rad);
    let (s_rel, c_rel) = sincos_f32(rel_angle);
    let pos_wrt_parent = d_local_to_p + Vec2::new(c_rel * ox - s_rel * oy, s_rel * ox + c_rel * oy);
    let rot_wrt_parent = normalize_angle_rad(rel_angle + offset_rot);
    Pose::from_parts(pos_wrt_parent, Rot2::from_angle(rot_wrt_parent))
}

fn resolve_collider_density_override(
    ecs: &World,
    parent_bits: Option<u64>,
    collider: &Collider2D,
    settings: &Physics2DSettings,
) -> Option<ColliderMaterial2D> {
    let p_bits = parent_bits?;
    let p_ent = Entity::from_bits(p_bits)?;
    let has_mass_override = ecs
        .inspect::<RigidBody2D, _>(p_ent, |rb| rb.mass_override.is_some())
        .unwrap_or(false);
    if !has_mass_override {
        return None;
    }
    let mut resolved =
        settings.resolve_material(collider.material_asset, collider.material_override);
    resolved.density = 0.0;
    Some(resolved)
}

#[inline]
fn fnv_u32(hash: &mut u64, val: u32) {
    for b in val.to_le_bytes() {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

#[inline]
fn fnv_f32(hash: &mut u64, val: f32) {
    fnv_u32(hash, val.to_bits());
}

fn hash_points(hash: &mut u64, pts: &[[f32; 2]]) {
    fnv_u32(hash, pts.len() as u32);
    for p in pts {
        fnv_f32(hash, p[0]);
        fnv_f32(hash, p[1]);
    }
}

pub(crate) fn compute_shape_digest(shape: &ColliderShape2D) -> u64 {
    let mut hash = FNV_OFFSET;
    hash_shape_into(&mut hash, shape);
    hash
}

fn hash_shape_into(hash: &mut u64, shape: &ColliderShape2D) {
    match shape {
        ColliderShape2D::Cuboid {
            half_extents,
            edge_radius,
        } => {
            fnv_u32(hash, 1);
            fnv_f32(hash, half_extents[0]);
            fnv_f32(hash, half_extents[1]);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            fnv_u32(hash, 2);
            fnv_f32(hash, *radius);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Capsule {
            half_height,
            radius,
            horizontal,
            edge_radius,
        } => {
            fnv_u32(hash, 3);
            fnv_f32(hash, *half_height);
            fnv_f32(hash, *radius);
            fnv_u32(hash, u32::from(*horizontal));
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Segment { a, b, edge_radius } => {
            fnv_u32(hash, 4);
            fnv_f32(hash, a[0]);
            fnv_f32(hash, a[1]);
            fnv_f32(hash, b[0]);
            fnv_f32(hash, b[1]);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Triangle {
            a,
            b,
            c,
            edge_radius,
        } => {
            fnv_u32(hash, 5);
            fnv_f32(hash, a[0]);
            fnv_f32(hash, a[1]);
            fnv_f32(hash, b[0]);
            fnv_f32(hash, b[1]);
            fnv_f32(hash, c[0]);
            fnv_f32(hash, c[1]);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::ConvexPolygon {
            points,
            edge_radius,
        } => {
            fnv_u32(hash, 6);
            hash_points(hash, points);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Polygon {
            points,
            edge_radius,
        } => {
            fnv_u32(hash, 7);
            hash_points(hash, points);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            fnv_u32(hash, 8);
            hash_points(hash, vertices);
            fnv_u32(hash, u32::from(*closed));
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::CompositeGrid { edge_radius, .. } => {
            fnv_u32(hash, 9);
            fnv_f32(hash, *edge_radius);
        }
        ColliderShape2D::Compound { parts } => {
            fnv_u32(hash, 10);
            fnv_u32(hash, parts.len() as u32);
            for part in parts {
                fnv_f32(hash, part.position[0]);
                fnv_f32(hash, part.position[1]);
                fnv_f32(hash, part.rotation_rad);
                hash_shape_into(hash, &part.shape);
            }
        }
    }
}
