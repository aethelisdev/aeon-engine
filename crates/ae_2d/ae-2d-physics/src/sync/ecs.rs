// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS -> Rapier2D orchestration: rigid bodies, teleports, commands, and pending joint resolution.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    BodyConstraints2D, Collider2D, ColliderShape2D, ConstantForce2D, EntityGuid, Joint2D,
    Physics2DSettings, RigidBody2D, RigidBodyType2D, Velocity2D,
};
use glam::Vec2;
use rapier2d::prelude::{
    ColliderHandle, LockedAxes, MassProperties, Pose, RigidBody, RigidBodyBuilder, RigidBodyHandle,
    RigidBodyType, Rot2,
};

use crate::determinism::sincos_f32;
use crate::joints::dynamic::remove_dynamic_joints_for_entity;
use crate::sync::collider_control::mark_passive_contacts_invalidated;
use crate::sync::commands::{command_phase_rank, execute_physics_command};
use crate::sync::pose_tracker::InterpBodyPose2D;
use crate::sync::scale_shear::{
    PlanarTransform2D, record_and_warn_shear_once, resolve_entity_planar_transform,
};
use crate::sync::state::{
    PendingJointEntry2D, ResolvedJointLink2D, SavedMassGuard2D, sorted_map_get, sorted_map_remove,
    sorted_map_upsert, sorted_vec_remove_key,
};
use crate::world::Physics2DWorld;

impl Physics2DWorld {
    /// Applies project-wide [`Physics2DSettings`] solver tolerances and gravity onto this world.
    pub fn apply_settings(&mut self, settings: &Physics2DSettings) {
        if settings.gravity[0].is_finite() && settings.gravity[1].is_finite() {
            self.gravity = Vec2::new(settings.gravity[0], settings.gravity[1]);
        }
        if settings.length_unit.is_finite() && settings.length_unit > 1e-4 {
            self.integration_parameters.length_unit = settings.length_unit;
        }
        self.integration_parameters.num_solver_iterations = settings.solver_iterations.max(1);
        self.integration_parameters.num_internal_pgs_iterations = settings.pgs_iterations.max(1);
        self.integration_parameters
            .num_internal_stabilization_iterations = settings.stabilization_iterations;
        self.integration_parameters.max_ccd_substeps = settings.max_ccd_substeps;
    }

    /// Synchronizes ECS `RigidBody2D`, `Collider2D` (self, child-of-body, or static), materials,
    /// broad-phase layer matrix, queued commands, and `pending_joints` into Rapier2D.
    ///
    /// Preserves deterministic ordering via `BTreeMap`, detects teleports strictly via bitwise
    /// comparison against `last_written_visual_pose`, and runs `BroadPhaseBvh::set_aabb` when
    /// `settings.auto_sync_transforms` is active so same-frame spatial queries reflect teleports.
    pub fn sync_ecs(&mut self, ecs: &mut World, settings: &Physics2DSettings) {
        self.apply_settings(settings);

        let matrix_changed = self.ecs_sync.last_layer_matrix != Some(settings.layer_matrix);
        self.ecs_sync.last_layer_matrix = Some(settings.layer_matrix);

        self.cleanup_removed_entities(ecs);

        self.ecs_sync.scratch_moved_colliders.clear();
        self.sync_rigid_bodies_ecs(ecs);
        self.sync_colliders_ecs(ecs, settings, matrix_changed);
        self.reapply_body_mass_overrides(ecs);
        self.sync_joints_ecs(ecs);
        crate::joints::sync_materialized_joints(self, ecs);
        self.flush_queued_commands_internal();

        if settings.auto_sync_transforms {
            self.sync_moved_colliders_bvh();
        } else {
            self.ecs_sync.scratch_moved_colliders.clear();
        }
    }

    /// Flushes any queued FIFO [`crate::PhysicsCommand2D`] entries onto Rapier and updates BVH AABBs.
    pub fn flush_commands(&mut self, auto_sync_transforms: bool) {
        self.flush_queued_commands_internal();
        if auto_sync_transforms {
            self.sync_moved_colliders_bvh();
        } else {
            self.ecs_sync.scratch_moved_colliders.clear();
        }
    }

    fn flush_queued_commands_internal(&mut self) {
        let mut cmds = std::mem::take(&mut self.ecs_sync.command_queue);
        let mut moved = std::mem::take(&mut self.ecs_sync.scratch_moved_colliders);
        if !cmds.is_empty() {
            cmds.make_contiguous().sort_by_key(command_phase_rank);
            while let Some(cmd) = cmds.pop_front() {
                execute_physics_command(self, cmd, &mut moved);
            }
            self.ecs_sync.joints.finish_command_flush();
        }
        self.ecs_sync.command_queue = cmds;
        self.ecs_sync.scratch_moved_colliders = moved;
    }

    /// Synchronizes all modified rigid-body colliders into `BroadPhaseBvh` without advancing time
    /// (`Spike 3`: `propagate_modified_body_positions_to_colliders` + `BroadPhaseBvh::set_aabb`).
    pub fn sync_moved_colliders_bvh(&mut self) {
        self.rigid_body_set
            .propagate_modified_body_positions_to_colliders(&mut self.collider_set);
        for &col_handle in &self.ecs_sync.scratch_moved_colliders {
            if let Some(col) = self.collider_set.get(col_handle) {
                let aabb = col.compute_aabb();
                self.broad_phase
                    .set_aabb(&self.integration_parameters, col_handle, aabb);
            }
        }
        self.ecs_sync.scratch_moved_colliders.clear();
    }

    fn remove_composite_cache_for(&mut self, bits: u64) -> bool {
        let Some(mut cache) = self.ecs_sync.composite_caches.remove(&bits) else {
            return false;
        };
        let handles: Vec<ColliderHandle> = cache.chunk_handles().collect();
        for h in handles {
            self.ecs_sync.events.emit_despawn_exits_and_remove(
                &self.collider_set,
                &self.ecs_sync.collider_to_entity,
                &self.ecs_sync.body_to_entity,
                h,
            );
            self.hooks.remove_collider(h);
            self.ecs_sync.collider_to_entity.remove(&h.into_raw_parts());
        }
        cache.clear_world(self);
        self.ecs_sync.scale_cache.remove(bits);
        self.ecs_sync.pose_tracker.remove_entity(bits);
        true
    }

    fn remove_body_and_joints_for(&mut self, bits: u64) -> bool {
        let had_joint = self.ecs_sync.joints.active_joints.contains_key(&bits);
        self.ecs_sync
            .joints
            .remove_joint(&mut self.impulse_joint_set, bits);
        let removed_incoming = self
            .ecs_sync
            .joints
            .remove_joints_targeting(&mut self.impulse_joint_set, bits);
        self.ecs_sync.pending_joints.remove(&bits);
        self.ecs_sync.resolved_joints.remove(&bits);
        self.ecs_sync.joints.manually_broken.remove(&bits);
        self.ecs_sync
            .joints
            .pre_step_body_kinematics
            .retain(|(k, _)| *k != bits);
        self.ecs_sync.kcc_platform_states.remove(&bits);
        for owner in &removed_incoming {
            self.ecs_sync.resolved_joints.remove(owner);
        }
        remove_dynamic_joints_for_entity(
            &mut self.ecs_sync.joints,
            &mut self.impulse_joint_set,
            &mut self.rigid_body_set,
            bits,
        );
        sorted_map_remove(&mut self.ecs_sync.disabled_mass_guards, bits);
        sorted_map_remove(&mut self.ecs_sync.authored_additional_mprops, bits);
        sorted_vec_remove_key(&mut self.ecs_sync.bodies_with_mass_override, bits);
        sorted_vec_remove_key(&mut self.ecs_sync.invalidated_passive_entities, bits);
        if let Some(rb_handle) = self.ecs_sync.entity_to_body.remove(&bits) {
            self.ecs_sync
                .body_to_entity
                .remove(&rb_handle.into_raw_parts());
            self.ecs_sync.pose_tracker.remove_entity(bits);
            self.ecs_sync.shear_warned_entities.remove(&bits);
            self.rigid_body_set.remove(
                rb_handle,
                &mut self.island_manager,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                &mut self.soft_body_set,
                true,
            );
            true
        } else {
            had_joint || !removed_incoming.is_empty()
        }
    }

    /// Incrementally removes rigid bodies, colliders, composite caches, authored/dynamic joints
    /// (including cross-scene joints targeting a despawned entity), contact exit events, and pose
    /// caches strictly for `despawned` entities without resetting other loaded scenes.
    ///
    /// Returns the number of entities for which physics state was removed.
    pub fn remove_despawned_entities(&mut self, despawned: &[Entity]) -> usize {
        let mut removed = 0usize;
        for &entity in despawned {
            let bits = entity.to_bits().get();
            let had_col = self.ecs_sync.entity_to_collider.contains_key(&bits);
            if had_col {
                self.remove_single_collider(bits);
            }
            let had_comp = self.remove_composite_cache_for(bits);
            let had_body = self.remove_body_and_joints_for(bits);
            if had_col || had_comp || had_body {
                removed += 1;
            }
        }
        removed
    }

    fn cleanup_removed_entities(&mut self, ecs: &World) {
        let mut to_remove = std::mem::take(&mut self.ecs_sync.scratch_to_remove);
        to_remove.clear();

        for &entity_bits in self.ecs_sync.entity_to_collider.keys() {
            let keep = Entity::from_bits(entity_bits)
                .is_some_and(|e| ecs.contains(e) && ecs.has::<Collider2D>(e));
            if !keep {
                to_remove.push(entity_bits);
            }
        }
        for &bits in &to_remove {
            self.remove_single_collider(bits);
        }

        to_remove.clear();
        for &entity_bits in self.ecs_sync.composite_caches.keys() {
            let keep = Entity::from_bits(entity_bits).is_some_and(|e| {
                ecs.contains(e)
                    && ecs
                        .inspect::<Collider2D, _>(e, |c| {
                            matches!(c.shape, ColliderShape2D::CompositeGrid { .. })
                        })
                        .unwrap_or(false)
            });
            if !keep {
                to_remove.push(entity_bits);
            }
        }
        for &bits in &to_remove {
            self.remove_composite_cache_for(bits);
        }

        to_remove.clear();
        for &entity_bits in self.ecs_sync.entity_to_body.keys() {
            let keep = Entity::from_bits(entity_bits)
                .is_some_and(|e| ecs.contains(e) && ecs.has::<RigidBody2D>(e));
            if !keep {
                to_remove.push(entity_bits);
            }
        }
        for &bits in &to_remove {
            self.remove_body_and_joints_for(bits);
        }
        to_remove.clear();
        self.ecs_sync.scratch_to_remove = to_remove;
    }

    fn sync_rigid_bodies_ecs(&mut self, ecs: &World) {
        let mut active_entities = std::mem::take(&mut self.ecs_sync.scratch_children_queue);
        active_entities.clear();
        self.ecs_sync.bodies_with_mass_override.clear();
        for (entity, _) in ecs.query::<(Entity, &RigidBody2D)>().iter() {
            active_entities.push(entity);
        }
        active_entities.sort_by_key(|e| e.to_bits().get());

        for &entity in &active_entities {
            let Ok(rb_comp) = ecs.get_copied::<RigidBody2D>(entity) else {
                continue;
            };
            let vel_opt = ecs.get_copied::<Velocity2D>(entity).ok();
            let cf_opt = ecs.get_copied::<ConstantForce2D>(entity).ok();
            let entity_bits = entity.to_bits().get();
            if rb_comp
                .mass_override
                .is_some_and(|m| m.is_finite() && m > 0.0)
            {
                self.ecs_sync.bodies_with_mass_override.push(entity_bits);
            }
            let Some(tf) = resolve_entity_planar_transform(ecs, entity) else {
                continue;
            };
            record_and_warn_shear_once(
                &mut self.ecs_sync.shear_warned_entities,
                entity_bits,
                tf.had_shear,
            );

            if let Some(&handle) = self.ecs_sync.entity_to_body.get(&entity_bits) {
                self.update_existing_body(entity_bits, handle, &rb_comp, vel_opt, cf_opt, tf);
            } else {
                self.spawn_ecs_rigid_body(entity_bits, &rb_comp, vel_opt, cf_opt, tf);
            }
        }
        active_entities.clear();
        self.ecs_sync.scratch_children_queue = active_entities;
    }

    fn spawn_ecs_rigid_body(
        &mut self,
        entity_bits: u64,
        rb_comp: &RigidBody2D,
        vel_opt: Option<Velocity2D>,
        cf_opt: Option<ConstantForce2D>,
        tf: PlanarTransform2D,
    ) {
        let mut builder = RigidBodyBuilder::new(map_body_type(rb_comp.body_type))
            .translation(tf.position)
            .rotation(tf.angle_rad)
            .linear_damping(sanitize_non_negative(rb_comp.linear_damping, 0.0))
            .angular_damping(sanitize_non_negative(rb_comp.angular_damping, 0.05))
            .gravity_scale(sanitize_finite(rb_comp.gravity_scale, 1.0))
            .ccd_enabled(rb_comp.ccd_enabled)
            .sleeping(rb_comp.start_asleep)
            .can_sleep(rb_comp.sleep_enabled)
            .enabled(rb_comp.simulated)
            .locked_axes(map_constraints(rb_comp.constraints));

        if let Some(vel) = vel_opt {
            let lv = Vec2::new(
                sanitize_finite(vel.linear[0], 0.0),
                sanitize_finite(vel.linear[1], 0.0),
            );
            let av = sanitize_finite(vel.angular, 0.0);
            builder = builder.linvel(lv).angvel(av);
        }

        let mut body = builder.build();
        apply_sleep_thresholds(&mut body, rb_comp);
        if let Some(cf) = cf_opt {
            apply_constant_force(&mut body, cf, tf.angle_rad);
        }

        let handle = self.rigid_body_set.insert(body);
        self.ecs_sync.entity_to_body.insert(entity_bits, handle);
        self.ecs_sync
            .body_to_entity
            .insert(handle.into_raw_parts(), entity_bits);
        self.ecs_sync
            .pose_tracker
            .record_visual_pose(entity_bits, tf.position, tf.angle_rad);
        self.ecs_sync.pose_tracker.interp_poses.insert(
            entity_bits,
            InterpBodyPose2D::stationary(tf.position, tf.angle_rad),
        );
        if let Some(vel) = vel_opt {
            self.ecs_sync.pose_tracker.record_velocity(
                entity_bits,
                Vec2::new(vel.linear[0], vel.linear[1]),
                vel.angular,
            );
        }
    }

    fn update_existing_body(
        &mut self,
        entity_bits: u64,
        handle: RigidBodyHandle,
        rb_comp: &RigidBody2D,
        vel_opt: Option<Velocity2D>,
        cf_opt: Option<ConstantForce2D>,
        tf: PlanarTransform2D,
    ) {
        let is_teleport =
            self.ecs_sync
                .pose_tracker
                .is_external_teleport(entity_bits, tf.position, tf.angle_rad);

        let Some(body) = self.rigid_body_set.get_mut(handle) else {
            return;
        };

        let target_type = map_body_type(rb_comp.body_type);
        if body.body_type() != target_type {
            body.set_body_type(target_type, true);
        }
        body.set_enabled(rb_comp.simulated);
        body.set_locked_axes(map_constraints(rb_comp.constraints), true);
        if body.is_dynamic() && body.locked_axes().contains(LockedAxes::ROTATION_LOCKED) {
            for &col_h in body.colliders() {
                if let Some(col) = self.collider_set.get_mut(col_h)
                    && !col.is_sensor()
                {
                    col.set_active_hooks(
                        col.active_hooks() | rapier2d::prelude::ActiveHooks::MODIFY_SOLVER_CONTACTS,
                    );
                }
            }
        }
        body.set_linear_damping(sanitize_non_negative(rb_comp.linear_damping, 0.0));
        body.set_angular_damping(sanitize_non_negative(rb_comp.angular_damping, 0.05));
        body.set_gravity_scale(sanitize_finite(rb_comp.gravity_scale, 1.0), false);
        body.enable_ccd(rb_comp.ccd_enabled);
        apply_sleep_thresholds(body, rb_comp);

        if is_teleport {
            let target_pose = Pose::from_parts(tf.position, Rot2::from_angle(tf.angle_rad));
            if body.is_kinematic()
                && matches!(rb_comp.body_type, RigidBodyType2D::KinematicPosition)
            {
                body.set_next_kinematic_position(target_pose);
            } else {
                body.set_position(target_pose, true);
                self.ecs_sync
                    .scratch_moved_colliders
                    .extend_from_slice(body.colliders());
            }
            self.ecs_sync.pose_tracker.interp_poses.insert(
                entity_bits,
                InterpBodyPose2D::from_rapier_pose(&target_pose),
            );
            self.ecs_sync
                .pose_tracker
                .record_visual_pose(entity_bits, tf.position, tf.angle_rad);
            self.ecs_sync.teleport_count = self.ecs_sync.teleport_count.saturating_add(1);
        }

        if let Some(vel) = vel_opt {
            let lv = Vec2::new(
                sanitize_finite(vel.linear[0], 0.0),
                sanitize_finite(vel.linear[1], 0.0),
            );
            let av = sanitize_finite(vel.angular, 0.0);
            if self
                .ecs_sync
                .pose_tracker
                .is_external_velocity_edit(entity_bits, lv, av)
            {
                let wake = lv != Vec2::ZERO || av != 0.0;
                body.set_linvel(lv, wake);
                body.set_angvel(av, wake);
                self.ecs_sync
                    .pose_tracker
                    .record_velocity(entity_bits, lv, av);
            }
        }

        body.reset_forces(false);
        body.reset_torques(false);
        if let Some(cf) = cf_opt {
            let body_angle = body.rotation().angle();
            apply_constant_force(body, cf, body_angle);
        }
        if is_teleport {
            mark_passive_contacts_invalidated(self, entity_bits);
        }
    }

    fn reapply_body_mass_overrides(&mut self, ecs: &World) {
        for (&entity_bits, &handle) in &self.ecs_sync.entity_to_body {
            let Some(entity) = Entity::from_bits(entity_bits) else {
                continue;
            };
            let Ok(rb_comp) = ecs.get_copied::<RigidBody2D>(entity) else {
                continue;
            };
            let has_override = rb_comp.mass_override.is_some()
                || rb_comp.center_of_mass_override.is_some()
                || rb_comp.inertia_override.is_some();
            if !has_override {
                sorted_map_remove(&mut self.ecs_sync.authored_additional_mprops, entity_bits);
                continue;
            }
            let mass = rb_comp
                .mass_override
                .filter(|m| m.is_finite() && *m > 0.0)
                .unwrap_or(0.0);
            let only_mass_override = rb_comp.mass_override.is_some()
                && rb_comp.center_of_mass_override.is_none()
                && rb_comp.inertia_override.is_none();
            if only_mass_override && mass > 0.0 {
                // Delegate mass-only overrides to `set_additional_mass` so Rapier derives
                // rotational inertia from attached shapes when colliders contribute zero mass.
                sorted_map_remove(&mut self.ecs_sync.authored_additional_mprops, entity_bits);
                if sorted_map_get(&self.ecs_sync.disabled_mass_guards, entity_bits).is_some() {
                    continue;
                }
                if let Some(body) = self.rigid_body_set.get_mut(handle) {
                    body.set_additional_mass(mass, false);
                }
                continue;
            }
            let com = rb_comp
                .center_of_mass_override
                .filter(|c| c[0].is_finite() && c[1].is_finite())
                .map_or(Vec2::ZERO, |c| Vec2::new(c[0], c[1]));
            let inertia = rb_comp
                .inertia_override
                .filter(|i| i.is_finite() && *i >= 0.0)
                .unwrap_or(0.0);
            let mprops = MassProperties::new(com, mass, inertia);
            sorted_map_upsert(
                &mut self.ecs_sync.authored_additional_mprops,
                entity_bits,
                SavedMassGuard2D::from_rapier(&mprops),
            );
            if sorted_map_get(&self.ecs_sync.disabled_mass_guards, entity_bits).is_some() {
                continue;
            }
            let Some(body) = self.rigid_body_set.get_mut(handle) else {
                continue;
            };
            body.set_additional_mass_properties(mprops, false);
        }
    }

    fn sync_joints_ecs(&mut self, ecs: &World) {
        self.ecs_sync.scratch_guid_map.clear();
        for (entity, guid) in ecs.query::<(Entity, &EntityGuid)>().iter() {
            if !guid.is_nil() {
                self.ecs_sync
                    .scratch_guid_map
                    .insert(*guid, entity.to_bits().get());
            }
        }

        self.ecs_sync.pending_joints.clear();
        self.ecs_sync.resolved_joints.clear();

        let mut joint_entities = std::mem::take(&mut self.ecs_sync.scratch_children_queue);
        joint_entities.clear();
        for (entity, _) in ecs.query::<(Entity, &Joint2D)>().iter() {
            joint_entities.push(entity);
        }
        joint_entities.sort_by_key(|e| e.to_bits().get());

        for &entity in &joint_entities {
            let Ok((broken, target_guid_opt)) =
                ecs.inspect::<Joint2D, _>(entity, |j| (j.broken, j.connected_entity))
            else {
                continue;
            };
            if broken {
                continue;
            }
            let self_guid = ecs.get_copied::<EntityGuid>(entity).ok();
            let entity_bits = entity.to_bits().get();
            let Some(body_a) = self.ecs_sync.entity_to_body.get(&entity_bits).copied() else {
                if let Some(target_guid) = target_guid_opt {
                    self.ecs_sync.pending_joints.insert(
                        entity_bits,
                        PendingJointEntry2D {
                            entity_bits,
                            entity_guid: self_guid,
                            target_guid,
                        },
                    );
                }
                continue;
            };

            let Some(target_guid) = target_guid_opt else {
                self.ecs_sync.resolved_joints.insert(
                    entity_bits,
                    ResolvedJointLink2D {
                        body_a,
                        body_b: None,
                    },
                );
                continue;
            };

            let body_b_opt = self
                .ecs_sync
                .scratch_guid_map
                .get(&target_guid)
                .and_then(|target_bits| self.ecs_sync.entity_to_body.get(target_bits).copied());

            if let Some(body_b) = body_b_opt {
                self.ecs_sync.resolved_joints.insert(
                    entity_bits,
                    ResolvedJointLink2D {
                        body_a,
                        body_b: Some(body_b),
                    },
                );
            } else {
                self.ecs_sync.pending_joints.insert(
                    entity_bits,
                    PendingJointEntry2D {
                        entity_bits,
                        entity_guid: self_guid,
                        target_guid,
                    },
                );
            }
        }
        joint_entities.clear();
        self.ecs_sync.scratch_children_queue = joint_entities;
    }
}

fn map_body_type(body_type: RigidBodyType2D) -> RigidBodyType {
    match body_type {
        RigidBodyType2D::Dynamic => RigidBodyType::Dynamic,
        RigidBodyType2D::Fixed => RigidBodyType::Fixed,
        RigidBodyType2D::KinematicVelocity => RigidBodyType::KinematicVelocityBased,
        RigidBodyType2D::KinematicPosition => RigidBodyType::KinematicPositionBased,
    }
}

fn map_constraints(c: BodyConstraints2D) -> LockedAxes {
    let mut locked = LockedAxes::empty();
    if c.freeze_x {
        locked |= LockedAxes::TRANSLATION_LOCKED_X;
    }
    if c.freeze_y {
        locked |= LockedAxes::TRANSLATION_LOCKED_Y;
    }
    if c.freeze_rotation {
        locked |= LockedAxes::ROTATION_LOCKED;
    }
    locked
}

fn apply_sleep_thresholds(body: &mut RigidBody, cfg: &RigidBody2D) {
    let (target_lin, target_ang, target_time) = if !cfg.sleep_enabled {
        (-1.0_f32, -1.0_f32, body.activation().time_until_sleep)
    } else {
        (
            sanitize_non_negative(cfg.sleep_linear_threshold, 0.4),
            sanitize_non_negative(cfg.sleep_angular_threshold, 0.5),
            sanitize_non_negative(cfg.sleep_time_until_sleep, 2.0),
        )
    };
    let cur = body.activation();
    let changed = cur.normalized_linear_threshold.to_bits() != target_lin.to_bits()
        || cur.angular_threshold.to_bits() != target_ang.to_bits()
        || cur.time_until_sleep.to_bits() != target_time.to_bits();
    if changed {
        let act = body.activation_mut();
        act.normalized_linear_threshold = target_lin;
        act.angular_threshold = target_ang;
        act.time_until_sleep = target_time;
    }
    if !cfg.sleep_enabled && body.activation().sleeping {
        body.wake_up(true);
    }
}

fn apply_constant_force(body: &mut RigidBody, cf: ConstantForce2D, body_angle: f32) {
    if !cf.enabled || !body.is_dynamic() {
        return;
    }
    let fx = sanitize_finite(cf.force[0], 0.0);
    let fy = sanitize_finite(cf.force[1], 0.0);
    let rfx = sanitize_finite(cf.relative_force[0], 0.0);
    let rfy = sanitize_finite(cf.relative_force[1], 0.0);
    let torque = sanitize_finite(cf.torque, 0.0);

    let (s, c) = sincos_f32(body_angle);
    let world_rel = Vec2::new(c * rfx - s * rfy, s * rfx + c * rfy);
    let total_force = Vec2::new(fx, fy) + world_rel;
    if total_force != Vec2::ZERO {
        body.add_force(total_force, false);
    }
    if torque != 0.0 {
        body.add_torque(torque, false);
    }
}

fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn sanitize_non_negative(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { fallback }
}
