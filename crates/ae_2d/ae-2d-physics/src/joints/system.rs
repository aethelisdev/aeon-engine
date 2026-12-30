// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live ECS synchronization of Rapier2D `ImpulseJointSet`, sentinel fixed anchor lifecycle,
//! Spike-1 analytical reaction telemetry, and `JointBroken2D` break detection.

use std::collections::{BTreeMap, BTreeSet};

use ae_ecs::{Entity, World};
use ae_plugin_api::{Joint2D, JointBroken2D, JointKind2D};
use glam::Vec2;
use rapier2d::prelude::{
    ImpulseJoint, ImpulseJointHandle, ImpulseJointSet, JointAxesMask, RigidBody, RigidBodyBuilder,
    RigidBodyHandle, RigidBodySet,
};
use serde::{Deserialize, Serialize};

use crate::determinism::sqrt_f32;
use crate::joints::builders::{build_rapier_joint, compute_joint_digest};
use crate::joints::dynamic::{
    DynamicJointKind2D, DynamicJointRecord2D, next_dynamic_joint_epoch,
    update_dynamic_joint_reactions_and_breakages, wake_joint_bodies,
};
use crate::sync::pose_tracker::{normalize_angle_rad, shortest_angle_delta};
use crate::world::Physics2DWorld;

/// Tracked runtime binding for a materialized Rapier2D impulse joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveJointRecord2D {
    /// Active Rapier impulse joint handle.
    pub joint_handle: ImpulseJointHandle,
    /// Primary connected rigid body handle (owner entity body).
    pub body1: RigidBodyHandle,
    /// Secondary rigid body handle (connected target or world sentinel anchor).
    pub body2: RigidBodyHandle,
    /// Secondary entity handle when connected to a live target entity (`None` for sentinel world).
    pub target_entity_bits: Option<u64>,
    /// Joint constraint family tag used for live motor dispatch.
    pub kind: DynamicJointKind2D,
    /// Structural digest used to detect live ECS parameter edits and in-place target updates.
    pub digest: u64,
}

/// Manages active 2D Rapier joints, runtime dynamic joint slots, sentinel fixed anchor, and break telemetry.
#[derive(Clone, Serialize, Deserialize)]
pub struct JointSystem2D {
    /// Lazy collisionless fixed rigid body anchoring single-body joints (`Target`, world `Friction`).
    pub sentinel_anchor_body: Option<RigidBodyHandle>,
    /// Active materialized Rapier joints keyed deterministically by owner `entity_bits`.
    pub active_joints: BTreeMap<u64, LiveJointRecord2D>,
    /// Capacity-preserving sorted runtime dynamic joints keyed by `(owner_bits, slot_token)`.
    pub dynamic_joints: Vec<((u64, u64), DynamicJointRecord2D)>,
    /// Monotonic 24-bit epoch counter (`1..=MAX_DYNAMIC_JOINT_EPOCH`) advanced once per tick with attaches.
    pub dynamic_joint_epoch: u32,
    /// Becomes `true` once `dynamic_joint_epoch` has wrapped around 24-bit bounds.
    pub epoch_wrapped: bool,
    /// Transient flag set when at least one `AttachDynamicJoint` ran during the active flush.
    #[serde(skip)]
    pub dynamic_attach_seen_this_tick: bool,
    /// Owner `entity_bits` explicitly broken via `PhysicsCommand2D::BreakJoint`.
    pub manually_broken: BTreeSet<u64>,
    /// Pending break notifications drained or forwarded to `DynamicEventBus`.
    #[serde(skip)]
    pub joint_broken_events: Vec<JointBroken2D>,
    /// Transient capacity-preserving pre-step kinematics for single-joint impulse shock detection.
    #[serde(skip)]
    pub pre_step_body_kinematics: Vec<(u64, crate::joints::PreStepBodyKinematics2D)>,
}

impl Default for JointSystem2D {
    fn default() -> Self {
        Self {
            sentinel_anchor_body: None,
            active_joints: BTreeMap::new(),
            dynamic_joints: Vec::new(),
            dynamic_joint_epoch: 1,
            epoch_wrapped: false,
            dynamic_attach_seen_this_tick: false,
            manually_broken: BTreeSet::new(),
            joint_broken_events: Vec::new(),
            pre_step_body_kinematics: Vec::new(),
        }
    }
}

impl JointSystem2D {
    /// Returns (creating lazily if absent) the fixed sentinel world body for single-body joints.
    pub fn ensure_sentinel_anchor(&mut self, rigid_body_set: &mut RigidBodySet) -> RigidBodyHandle {
        if let Some(handle) = self.sentinel_anchor_body
            && rigid_body_set.get(handle).is_some()
        {
            return handle;
        }
        let body = RigidBodyBuilder::fixed().translation(Vec2::ZERO).build();
        let handle = rigid_body_set.insert(body);
        self.sentinel_anchor_body = Some(handle);
        handle
    }

    /// Removes any active joint bound to `entity_bits`.
    pub fn remove_joint(&mut self, impulse_joint_set: &mut ImpulseJointSet, entity_bits: u64) {
        if let Some(rec) = self.active_joints.remove(&entity_bits) {
            impulse_joint_set.remove(rec.joint_handle, true);
        }
    }

    /// Removes all active authored joints whose secondary `target_entity_bits` matches
    /// `target_bits` (preventing cross-scene dangling joint handles when a target entity unloads).
    pub fn remove_joints_targeting(
        &mut self,
        impulse_joint_set: &mut ImpulseJointSet,
        target_bits: u64,
    ) -> Vec<u64> {
        let owners: Vec<u64> = self
            .active_joints
            .iter()
            .filter_map(|(&owner, rec)| {
                (rec.target_entity_bits == Some(target_bits)).then_some(owner)
            })
            .collect();
        for owner in &owners {
            self.remove_joint(impulse_joint_set, *owner);
        }
        owners
    }

    /// Updates a `JointKind2D::Target` joint anchor in place and wakes its attached dynamic body.
    pub fn set_target_anchor_in_place(
        &mut self,
        impulse_joint_set: &mut ImpulseJointSet,
        rigid_body_set: &mut RigidBodySet,
        entity_bits: u64,
        target: Vec2,
    ) -> bool {
        if !target.x.is_finite() || !target.y.is_finite() {
            return false;
        }
        let Some(rec) = self.active_joints.get(&entity_bits).copied() else {
            return false;
        };
        let Some(joint) = impulse_joint_set.get_mut(rec.joint_handle, false) else {
            return false;
        };
        joint.data.set_local_anchor2(target);
        if let Some(rb1) = rigid_body_set.get_mut(rec.body1) {
            rb1.wake_up(true);
        }
        if let Some(rb2) = rigid_body_set.get_mut(rec.body2) {
            rb2.wake_up(true);
        }
        true
    }

    /// Looks up a dynamic joint record by `(owner_bits, slot_token)` via binary search.
    #[must_use]
    pub fn find_dynamic_joint(&self, key: (u64, u64)) -> Option<&DynamicJointRecord2D> {
        self.dynamic_joints
            .binary_search_by_key(&key, |&(k, _)| k)
            .ok()
            .map(|idx| &self.dynamic_joints[idx].1)
    }

    /// Inserts or replaces a dynamic joint record preserving deterministic `(owner, slot)` sort order.
    pub fn insert_dynamic_joint(&mut self, key: (u64, u64), record: DynamicJointRecord2D) {
        match self.dynamic_joints.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(idx) => self.dynamic_joints[idx] = (key, record),
            Err(idx) => self.dynamic_joints.insert(idx, (key, record)),
        }
    }

    /// Removes a dynamic joint record by `(owner_bits, slot_token)` if present.
    pub fn remove_dynamic_joint(&mut self, key: (u64, u64)) -> Option<DynamicJointRecord2D> {
        self.dynamic_joints
            .binary_search_by_key(&key, |&(k, _)| k)
            .ok()
            .map(|idx| self.dynamic_joints.remove(idx).1)
    }

    /// Advances `dynamic_joint_epoch` once at the end of a tick flush if dynamic attaches ran.
    pub fn finish_command_flush(&mut self) {
        if !self.dynamic_attach_seen_this_tick {
            return;
        }
        self.dynamic_attach_seen_this_tick = false;
        let (next, wrapped) = next_dynamic_joint_epoch(self.dynamic_joint_epoch);
        self.dynamic_joint_epoch = next;
        if wrapped {
            self.epoch_wrapped = true;
        }
    }

    /// Clears all tracked joints and break buffers.
    pub fn clear(&mut self) {
        self.sentinel_anchor_body = None;
        self.active_joints.clear();
        self.dynamic_joints.clear();
        self.dynamic_joint_epoch = 1;
        self.epoch_wrapped = false;
        self.dynamic_attach_seen_this_tick = false;
        self.manually_broken.clear();
        self.joint_broken_events.clear();
        self.pre_step_body_kinematics.clear();
    }
}

/// Synchronizes all resolved [`crate::ResolvedJointLink2D`] entries into `ImpulseJointSet`,
/// cleaning up removed/broken joints and performing in-place updates for `Target` joints.
pub fn sync_materialized_joints(world: &mut Physics2DWorld, ecs: &World) {
    // 1. Remove joints whose owner vanished, broke, or is no longer resolved.
    let stale: Vec<u64> = world
        .ecs_sync
        .joints
        .active_joints
        .keys()
        .filter(|bits| !world.ecs_sync.resolved_joints.contains_key(*bits))
        .copied()
        .collect();
    for bits in stale {
        world
            .ecs_sync
            .joints
            .remove_joint(&mut world.impulse_joint_set, bits);
    }

    // 2. Materialize or update resolved joints in deterministic entity_bits order.
    let resolved: Vec<(u64, crate::ResolvedJointLink2D)> = world
        .ecs_sync
        .resolved_joints
        .iter()
        .map(|(&k, &v)| (k, v))
        .collect();

    for (entity_bits, link) in resolved {
        let Some(entity) = Entity::from_bits(entity_bits) else {
            continue;
        };
        let Ok(joint_comp) = ecs.inspect::<Joint2D, _>(entity, Clone::clone) else {
            continue;
        };
        if joint_comp.broken || world.ecs_sync.joints.manually_broken.contains(&entity_bits) {
            world
                .ecs_sync
                .joints
                .remove_joint(&mut world.impulse_joint_set, entity_bits);
            continue;
        }

        let body1 = link.body_a;
        let body2 = match link.body_b {
            Some(b) => b,
            None => world
                .ecs_sync
                .joints
                .ensure_sentinel_anchor(&mut world.rigid_body_set),
        };
        let target_entity_bits = link.body_b.and_then(|b| {
            world
                .ecs_sync
                .body_to_entity
                .get(&b.into_raw_parts())
                .copied()
        });

        let digest = compute_joint_digest(&joint_comp);
        if let Some(existing) = world
            .ecs_sync
            .joints
            .active_joints
            .get(&entity_bits)
            .copied()
        {
            if existing.body1 == body1 && existing.body2 == body2 {
                if existing.digest == digest {
                    continue;
                }
                if let JointKind2D::Target { target, .. } = joint_comp.kind
                    && let Some(prev_joint) = world
                        .impulse_joint_set
                        .get_mut(existing.joint_handle, false)
                    && prev_joint.data.locked_axes == JointAxesMask::empty()
                    && prev_joint.data.coupled_axes == JointAxesMask::LIN_AXES
                {
                    let tgt = Vec2::new(target[0], target[1]);
                    if tgt.x.is_finite() && tgt.y.is_finite() {
                        prev_joint.data.set_local_anchor2(tgt);
                        if let Some(rb1) = world.rigid_body_set.get_mut(body1) {
                            rb1.wake_up(true);
                        }
                        if let Some(rec) = world.ecs_sync.joints.active_joints.get_mut(&entity_bits)
                        {
                            rec.digest = digest;
                        }
                        continue;
                    }
                }
                world
                    .ecs_sync
                    .joints
                    .remove_joint(&mut world.impulse_joint_set, entity_bits);
            } else {
                world
                    .ecs_sync
                    .joints
                    .remove_joint(&mut world.impulse_joint_set, entity_bits);
            }
        }

        let kind_tag = DynamicJointKind2D::from_kind(&joint_comp.kind);
        let generic = build_rapier_joint(&joint_comp, body1, body2, &world.rigid_body_set);
        let handle = world.impulse_joint_set.insert(body1, body2, generic, true);
        world.ecs_sync.joints.active_joints.insert(
            entity_bits,
            LiveJointRecord2D {
                joint_handle: handle,
                body1,
                body2,
                target_entity_bits,
                kind: kind_tag,
                digest,
            },
        );
    }
}

/// Measured reaction forces, relative pose telemetry, and speed across one active joint.
pub(crate) struct MeasuredJointReaction2D {
    /// Reaction force vector in world space (`Newtons`).
    pub reaction_force: Vec2,
    /// Reaction torque around planar Z (`N·m`).
    pub reaction_torque: f32,
    /// Relative joint angle in radians.
    pub current_angle: f32,
    /// Relative linear translation along axis 1.
    pub current_translation: f32,
    /// Relative angular or linear joint speed.
    pub joint_speed: f32,
}

/// Measures world reaction force/torque, relative angle/translation, and joint speed.
pub(crate) fn measure_joint_reaction_2d(
    joint: &ImpulseJoint,
    rb1: &RigidBody,
    rb2: &RigidBody,
    is_revolute_or_wheel: bool,
    substep_dt: f32,
) -> MeasuredJointReaction2D {
    let net_frame1_rot = *rb1.rotation() * joint.data.local_frame1.rotation;
    let local_lin_impulse = Vec2::new(
        joint.impulses[0] + joint.data.limits[0].impulse + joint.data.motors[0].impulse,
        joint.impulses[1] + joint.data.limits[1].impulse + joint.data.motors[1].impulse,
    );
    let world_impulse = Vec2::new(
        net_frame1_rot.cos() * local_lin_impulse.x - net_frame1_rot.sin() * local_lin_impulse.y,
        net_frame1_rot.sin() * local_lin_impulse.x + net_frame1_rot.cos() * local_lin_impulse.y,
    );
    let ang_impulse =
        joint.impulses[2] + joint.data.limits[2].impulse + joint.data.motors[2].impulse;

    let reaction_force = world_impulse / substep_dt;
    let reaction_torque = ang_impulse / substep_dt;

    let frame1_world = *rb1.position() * joint.data.local_frame1;
    let frame2_world = *rb2.position() * joint.data.local_frame2;
    let current_angle = normalize_angle_rad(shortest_angle_delta(
        frame1_world.rotation.angle(),
        frame2_world.rotation.angle(),
    ));
    let delta_anchor_world = frame2_world.translation - frame1_world.translation;
    let axis_world = *rb1.rotation() * joint.data.local_axis1();
    let current_translation = delta_anchor_world.dot(axis_world);
    let rel_linvel = rb2.linvel() - rb1.linvel();
    let joint_speed = if is_revolute_or_wheel {
        rb2.angvel() - rb1.angvel()
    } else {
        rel_linvel.dot(axis_world)
    };
    MeasuredJointReaction2D {
        reaction_force,
        reaction_torque,
        current_angle,
        current_translation,
        joint_speed,
    }
}

/// Evaluates Spike-1 reaction force & torque (`frame1 -> world` divided by `substep_dt`) merged
/// with pre-step/post-step impulse shock detection across `full_step_dt`, writes readback telemetry
/// onto ECS `Joint2D`, and breaks joints exceeding `break_force`/`break_torque`.
pub fn update_joint_reactions_and_breakages(
    world: &mut Physics2DWorld,
    ecs: &mut World,
    pipeline_dt: f32,
    full_step_dt: f32,
) {
    if !pipeline_dt.is_finite() || pipeline_dt <= 0.0 {
        return;
    }
    let solver_iters = world.integration_parameters.num_solver_iterations.max(1) as f32;
    let substep_dt = (pipeline_dt / solver_iters).max(1e-7);

    let records: Vec<(u64, LiveJointRecord2D)> = world
        .ecs_sync
        .joints
        .active_joints
        .iter()
        .map(|(&k, &v)| (k, v))
        .collect();

    for (entity_bits, rec) in records {
        let Some(entity) = Entity::from_bits(entity_bits) else {
            continue;
        };
        if !ecs.contains(entity) {
            continue;
        }
        let Some(joint) = world.impulse_joint_set.get(rec.joint_handle) else {
            continue;
        };
        let (Some(rb1), Some(rb2)) = (
            world.rigid_body_set.get(rec.body1),
            world.rigid_body_set.get(rec.body2),
        ) else {
            continue;
        };

        let is_rev = matches!(
            rec.kind,
            DynamicJointKind2D::Revolute | DynamicJointKind2D::Wheel
        );
        let m = measure_joint_reaction_2d(joint, rb1, rb2, is_rev, substep_dt);
        let (shock_force, shock_torque) =
            crate::joints::shock_reaction::measure_joint_shock_reaction_2d(
                world,
                rec.body1,
                rec.body2,
                rec.kind,
                full_step_dt,
            );

        let steady_force_mag = sqrt_f32(m.reaction_force.length_squared());
        let shock_force_mag = sqrt_f32(shock_force.length_squared());
        let force_mag = steady_force_mag.max(shock_force_mag);
        let torque_mag = m.reaction_torque.abs().max(shock_torque);
        let effective_reaction = if shock_force_mag > steady_force_mag {
            shock_force
        } else {
            m.reaction_force
        };

        let mut broke = false;
        let _ = ecs.mutate::<Joint2D, _>(entity, |j| {
            j.reaction_force = [effective_reaction.x, effective_reaction.y];
            j.reaction_torque = if shock_torque > m.reaction_torque.abs() {
                shock_torque
            } else {
                m.reaction_torque
            };
            j.current_angle_rad = m.current_angle;
            j.current_translation = m.current_translation;
            j.joint_speed = m.joint_speed;

            let over_force = j
                .break_force
                .is_some_and(|limit| limit.is_finite() && limit >= 0.0 && force_mag > limit);
            let over_torque = j
                .break_torque
                .is_some_and(|limit| limit.is_finite() && limit >= 0.0 && torque_mag > limit);
            if over_force || over_torque {
                j.broken = true;
                broke = true;
            }
        });

        if broke {
            world
                .ecs_sync
                .joints
                .remove_joint(&mut world.impulse_joint_set, entity_bits);
            wake_joint_bodies(&mut world.rigid_body_set, rec.body1, rec.body2);
            let body_b_ent = rec.target_entity_bits.and_then(Entity::from_bits);
            world
                .ecs_sync
                .joints
                .joint_broken_events
                .push(JointBroken2D {
                    joint_entity: entity,
                    body_a: entity,
                    body_b: body_b_ent,
                    peak_force: force_mag,
                    peak_torque: torque_mag,
                    dynamic_joint_id: None,
                });
        }
    }

    update_dynamic_joint_reactions_and_breakages(world, substep_dt, full_step_dt);
}
