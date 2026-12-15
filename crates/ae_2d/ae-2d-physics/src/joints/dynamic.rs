// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime multi-slot dynamic 2D impulse joints: deterministic 60-bit token packing,
//! pre-validated rigid-body attachment, dual-body waking, live motor control, and despawn cleanup.

use ae_ecs::Entity;
use ae_plugin_api::{Joint2D, JointBroken2D, JointKind2D};
use glam::Vec2;
use rapier2d::prelude::{
    ImpulseJointHandle, ImpulseJointSet, JointAxis, Pose, RigidBodyHandle, RigidBodySet,
};
use serde::{Deserialize, Serialize};

use crate::determinism::sqrt_f32;
use crate::joints::anchor_config::auto_configure_joint_from_poses;
use crate::joints::builders::build_rapier_joint;
use crate::joints::system::{JointSystem2D, measure_joint_reaction_2d};
use crate::world::Physics2DWorld;

/// Maximum 24-bit deterministic epoch before wraparound (`1..=16_777_215`).
pub const MAX_DYNAMIC_JOINT_EPOCH: u32 = 0x00FF_FFFF;
/// Maximum 20-bit deterministic script lane index (`0..=1_048_575`).
pub const MAX_DYNAMIC_JOINT_LANE: u32 = 0x000F_FFFF;
/// Maximum 16-bit per-lane sequence index (`0..=65_535`).
pub const MAX_DYNAMIC_JOINT_SEQ: u32 = 0x0000_FFFF;

/// Constraint family tag cached on a runtime dynamic joint for motor and telemetry lookups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicJointKind2D {
    /// Rigid 2D weld locking translation and rotation.
    Fixed,
    /// Planar hinge joint supporting angular limits and `JointAxis::AngX` motors.
    Revolute,
    /// Min/max distance tether or rigid rod.
    Distance,
    /// Acceleration-based damped spring.
    Spring,
    /// World-anchored compliant servo pulling an anchor toward a target coordinate.
    Target,
    /// Linear slider supporting `JointAxis::LinX` motors.
    Prismatic,
    /// Suspension wheel combining spring travel and `JointAxis::AngX` drive.
    Wheel,
    /// Linear/angular surface damper.
    Friction,
    /// Relative linear/angular offset servo.
    Relative,
}

impl DynamicJointKind2D {
    /// Extracts the lightweight tag matching [`JointKind2D`].
    #[must_use]
    pub const fn from_kind(kind: &JointKind2D) -> Self {
        match kind {
            JointKind2D::Fixed { .. } => Self::Fixed,
            JointKind2D::Revolute { .. } => Self::Revolute,
            JointKind2D::Distance { .. } => Self::Distance,
            JointKind2D::Spring { .. } => Self::Spring,
            JointKind2D::Target { .. } => Self::Target,
            JointKind2D::Prismatic { .. } => Self::Prismatic,
            JointKind2D::Wheel { .. } => Self::Wheel,
            JointKind2D::Friction { .. } => Self::Friction,
            JointKind2D::Relative { .. } => Self::Relative,
        }
    }
}

/// Tracked runtime binding for a single dynamically attached Rapier2D impulse joint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DynamicJointRecord2D {
    /// Deterministic 60-bit `(epoch_24 | lane_20 | seq_16)` slot token (`>= (1 << 36)`).
    pub slot_token: u64,
    /// Active Rapier impulse joint handle.
    pub joint_handle: ImpulseJointHandle,
    /// Primary owning rigid body handle.
    pub body1: RigidBodyHandle,
    /// Connected target rigid body handle (or world sentinel fixed anchor).
    pub body2: RigidBodyHandle,
    /// Owning ECS entity packed 64-bit ID.
    pub owner_entity_bits: u64,
    /// Connected target ECS entity packed ID, or `None` when anchored to the world (`target == 0`).
    pub target_entity_bits: Option<u64>,
    /// Joint family tag used for motor axis dispatch and angular vs linear speed telemetry.
    pub kind: DynamicJointKind2D,
    /// Optional force rupture limit (`Newtons > 0.0`).
    pub break_force: Option<f32>,
    /// Optional torque rupture limit (`N·m > 0.0`).
    pub break_torque: Option<f32>,
}

/// Parameters specifying a runtime dynamic joint attachment command.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicJointAttachSpec2D {
    /// Owning rigid-body entity packed 64-bit ID.
    pub owner_bits: u64,
    /// Deterministic non-zero 60-bit slot token allocated on the calling lane.
    pub slot_token: u64,
    /// Connected rigid-body entity packed 64-bit ID, or `0` to bind to the world sentinel anchor.
    pub target_bits: u64,
    /// Automatically derives `local_anchor_b` (and target/rest lengths) from live poses when true.
    pub auto_configure_connected_anchor: bool,
    /// Allows contacts between the two connected bodies while attached.
    pub collide_connected: bool,
    /// Optional validated positive break force limit (`Newtons`).
    pub break_force: Option<f32>,
    /// Optional validated positive break torque limit (`N·m`).
    pub break_torque: Option<f32>,
    /// Variant-specific anchors, limits, motors, springs, and target geometry.
    pub kind: JointKind2D,
}

/// Packs `(epoch, lane_idx, local_seq)` into a non-zero 60-bit slot token.
///
/// Returns `None` without silent truncation if `epoch == 0`, `epoch > MAX_DYNAMIC_JOINT_EPOCH`,
/// `lane_idx > MAX_DYNAMIC_JOINT_LANE`, or `local_seq > MAX_DYNAMIC_JOINT_SEQ`.
#[must_use]
pub const fn pack_dynamic_joint_token(epoch: u32, lane_idx: u32, local_seq: u32) -> Option<u64> {
    if epoch == 0
        || epoch > MAX_DYNAMIC_JOINT_EPOCH
        || lane_idx > MAX_DYNAMIC_JOINT_LANE
        || local_seq > MAX_DYNAMIC_JOINT_SEQ
    {
        return None;
    }
    let e = (epoch as u64) << 36;
    let l = (lane_idx as u64) << 16;
    let s = local_seq as u64;
    Some(e | l | s)
}

/// Advances a 24-bit joint epoch by one step, skipping `0` to `1` on wraparound.
#[must_use]
pub const fn next_dynamic_joint_epoch(current: u32) -> (u32, bool) {
    let masked = (current.wrapping_add(1)) & MAX_DYNAMIC_JOINT_EPOCH;
    if masked == 0 || current >= MAX_DYNAMIC_JOINT_EPOCH {
        (1, true)
    } else {
        (masked, false)
    }
}

/// Attaches a runtime dynamic joint onto `world` after validating bodies and finite parameters,
/// waking both connected rigid bodies immediately.
pub fn attach_dynamic_joint(world: &mut Physics2DWorld, spec: DynamicJointAttachSpec2D) -> bool {
    if spec.slot_token == 0 || spec.owner_bits == 0 || spec.owner_bits == spec.target_bits {
        return false;
    }
    if spec.break_force.is_some_and(|v| !v.is_finite() || v <= 0.0)
        || spec
            .break_torque
            .is_some_and(|v| !v.is_finite() || v <= 0.0)
    {
        return false;
    }
    let Some(body1) = world.ecs_sync.body_handle(spec.owner_bits) else {
        return false;
    };
    if !world.rigid_body_set.contains(body1) {
        return false;
    }
    let (body2, target_entity_bits) = if spec.target_bits == 0 {
        (
            world
                .ecs_sync
                .joints
                .ensure_sentinel_anchor(&mut world.rigid_body_set),
            None,
        )
    } else {
        let Some(b2) = world.ecs_sync.body_handle(spec.target_bits) else {
            return false;
        };
        if !world.rigid_body_set.contains(b2) {
            return false;
        }
        (b2, Some(spec.target_bits))
    };

    let key = (spec.owner_bits, spec.slot_token);
    if world.ecs_sync.joints.find_dynamic_joint(key).is_some() {
        log::warn!(
            "Rejecting duplicate dynamic joint slot token {} on owner {}",
            spec.slot_token,
            spec.owner_bits
        );
        return false;
    }

    let mut cfg = Joint2D {
        connected_entity: None,
        auto_configure_connected_anchor: spec.auto_configure_connected_anchor,
        collide_connected: spec.collide_connected,
        break_force: spec.break_force,
        break_torque: spec.break_torque,
        kind: spec.kind,
        ..Default::default()
    };
    if spec.auto_configure_connected_anchor {
        let pose_a = world
            .rigid_body_set
            .get(body1)
            .map_or(Pose::IDENTITY, |rb| *rb.position());
        let pose_b = world
            .rigid_body_set
            .get(body2)
            .map_or(Pose::IDENTITY, |rb| *rb.position());
        auto_configure_joint_from_poses(&mut cfg, pose_a, pose_b);
    }

    let kind_tag = DynamicJointKind2D::from_kind(&cfg.kind);
    let generic = build_rapier_joint(&cfg, body1, body2, &world.rigid_body_set);
    let joint_handle = world.impulse_joint_set.insert(body1, body2, generic, true);

    wake_joint_bodies(&mut world.rigid_body_set, body1, body2);
    world.ecs_sync.joints.insert_dynamic_joint(
        key,
        DynamicJointRecord2D {
            slot_token: spec.slot_token,
            joint_handle,
            body1,
            body2,
            owner_entity_bits: spec.owner_bits,
            target_entity_bits,
            kind: kind_tag,
            break_force: spec.break_force,
            break_torque: spec.break_torque,
        },
    );
    world.ecs_sync.joints.dynamic_attach_seen_this_tick = true;
    true
}

/// Detaches a dynamic joint `(owner_bits, slot_token)` and wakes both connected bodies cleanly.
pub fn detach_dynamic_joint(world: &mut Physics2DWorld, owner_bits: u64, slot_token: u64) -> bool {
    if slot_token == 0 {
        return false;
    }
    let Some(rec) = world
        .ecs_sync
        .joints
        .remove_dynamic_joint((owner_bits, slot_token))
    else {
        return false;
    };
    world.impulse_joint_set.remove(rec.joint_handle, true);
    wake_joint_bodies(&mut world.rigid_body_set, rec.body1, rec.body2);
    true
}

/// Updates target anchor coordinates for either an ECS `Target` joint (`slot_token == 0`) or a
/// dynamic `Target` slot (`slot_token > 0`), waking both connected bodies.
pub fn set_target_joint_anchor(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    slot_token: u64,
    target: Vec2,
) -> bool {
    if !target.x.is_finite() || !target.y.is_finite() {
        return false;
    }
    if slot_token == 0 {
        return world.ecs_sync.joints.set_target_anchor_in_place(
            &mut world.impulse_joint_set,
            &mut world.rigid_body_set,
            entity_bits,
            target,
        );
    }
    let Some(rec) = world
        .ecs_sync
        .joints
        .find_dynamic_joint((entity_bits, slot_token))
    else {
        return false;
    };
    if rec.kind != DynamicJointKind2D::Target {
        return false;
    }
    let Some(joint) = world.impulse_joint_set.get_mut(rec.joint_handle, false) else {
        return false;
    };
    joint.data.set_local_anchor2(target);
    wake_joint_bodies(&mut world.rigid_body_set, rec.body1, rec.body2);
    true
}

/// Updates joint motor parameters on either an ECS joint (`slot_token == 0`) or a dynamic slot
/// (`slot_token > 0`), waking both connected rigid bodies immediately.
pub fn set_joint_motor_params(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    slot_token: u64,
    enable_motor: bool,
    motor_speed: f32,
    max_force_or_torque: f32,
) -> bool {
    if !motor_speed.is_finite() || !max_force_or_torque.is_finite() || max_force_or_torque < 0.0 {
        return false;
    }
    let (joint_handle, body1, body2, is_prismatic) = if slot_token == 0 {
        let Some(rec) = world
            .ecs_sync
            .joints
            .active_joints
            .get(&entity_bits)
            .copied()
        else {
            return false;
        };
        let is_pris = world
            .impulse_joint_set
            .get(rec.joint_handle)
            .is_some_and(|j| {
                !j.data
                    .locked_axes
                    .contains(rapier2d::prelude::JointAxesMask::LIN_X)
            });
        (rec.joint_handle, rec.body1, rec.body2, is_pris)
    } else {
        let Some(rec) = world
            .ecs_sync
            .joints
            .find_dynamic_joint((entity_bits, slot_token))
        else {
            return false;
        };
        if !matches!(
            rec.kind,
            DynamicJointKind2D::Revolute
                | DynamicJointKind2D::Wheel
                | DynamicJointKind2D::Prismatic
        ) {
            return false;
        }
        (
            rec.joint_handle,
            rec.body1,
            rec.body2,
            rec.kind == DynamicJointKind2D::Prismatic,
        )
    };

    let Some(joint) = world.impulse_joint_set.get_mut(joint_handle, false) else {
        return false;
    };
    let axis = if is_prismatic {
        JointAxis::LinX
    } else {
        JointAxis::AngX
    };
    if enable_motor {
        joint.data.set_motor_velocity(axis, motor_speed, 1.0);
        joint.data.set_motor_max_force(axis, max_force_or_torque);
    } else {
        joint.data.set_motor_velocity(axis, 0.0, 0.0);
        joint.data.set_motor_max_force(axis, 0.0);
    }
    wake_joint_bodies(&mut world.rigid_body_set, body1, body2);
    true
}

/// Updates reactions and evaluates `break_force` / `break_torque` ruptures across all dynamic joints.
pub fn update_dynamic_joint_reactions_and_breakages(
    world: &mut Physics2DWorld,
    substep_dt: f32,
    full_step_dt: f32,
) {
    let mut broken_indices: Vec<usize> = Vec::new();
    let count = world.ecs_sync.joints.dynamic_joints.len();
    for idx in 0..count {
        let rec = world.ecs_sync.joints.dynamic_joints[idx].1;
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
        let force_mag =
            sqrt_f32(m.reaction_force.length_squared()).max(sqrt_f32(shock_force.length_squared()));
        let torque_mag = m.reaction_torque.abs().max(shock_torque);
        let over_force = rec
            .break_force
            .is_some_and(|limit| limit.is_finite() && limit > 0.0 && force_mag > limit);
        let over_torque = rec
            .break_torque
            .is_some_and(|limit| limit.is_finite() && limit > 0.0 && torque_mag > limit);
        if over_force || over_torque {
            broken_indices.push(idx);
            let Some(joint_ent) = Entity::from_bits(rec.owner_entity_bits) else {
                continue;
            };
            world
                .ecs_sync
                .joints
                .joint_broken_events
                .push(JointBroken2D {
                    joint_entity: joint_ent,
                    body_a: joint_ent,
                    body_b: rec.target_entity_bits.and_then(Entity::from_bits),
                    peak_force: force_mag,
                    peak_torque: torque_mag,
                    dynamic_joint_id: Some(rec.slot_token),
                });
        }
    }

    for idx in broken_indices.into_iter().rev() {
        let (_, rec) = world.ecs_sync.joints.dynamic_joints.remove(idx);
        world.impulse_joint_set.remove(rec.joint_handle, true);
        wake_joint_bodies(&mut world.rigid_body_set, rec.body1, rec.body2);
    }
}

/// Removes every dynamic joint attached as owner or target of despawned `entity_bits`, waking the
/// surviving connected rigid body cleanly.
pub fn remove_dynamic_joints_for_entity(
    joints: &mut JointSystem2D,
    impulse_joint_set: &mut ImpulseJointSet,
    rigid_body_set: &mut RigidBodySet,
    entity_bits: u64,
) {
    let mut idx = joints.dynamic_joints.len();
    while idx > 0 {
        idx -= 1;
        let rec = joints.dynamic_joints[idx].1;
        if rec.owner_entity_bits == entity_bits || rec.target_entity_bits == Some(entity_bits) {
            joints.dynamic_joints.remove(idx);
            impulse_joint_set.remove(rec.joint_handle, true);
            wake_joint_bodies(rigid_body_set, rec.body1, rec.body2);
        }
    }
}

#[inline]
pub(crate) fn wake_joint_bodies(
    rigid_body_set: &mut RigidBodySet,
    body1: RigidBodyHandle,
    body2: RigidBodyHandle,
) {
    if let Some(rb1) = rigid_body_set.get_mut(body1) {
        rb1.wake_up(true);
    }
    if let Some(rb2) = rigid_body_set.get_mut(body2) {
        rb2.wake_up(true);
    }
}
