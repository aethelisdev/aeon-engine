// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pre-step rigid-body kinematic snapshots and single-joint impulse shock reaction estimation.
//!
//! Rapier2D's multi-iteration solver overwrites `ImpulseJoint::impulses` with only the final
//! solver substep's residual, causing instantaneous momentum impulses (`ApplyImpulse`,
//! `SetVelocity`) absorbed on early iterations to drop near zero before post-step readback.
//! Comparing pre-step and post-step body momentum on isolated, contact-free rigid bodies recovers
//! the true constraint impulse without interfering with solver convergence or steady-state forces.

use glam::Vec2;
use rapier2d::prelude::{LockedAxes, RigidBody, RigidBodyHandle};

use crate::determinism::sqrt_f32;
use crate::joints::dynamic::DynamicJointKind2D;
use crate::sync::state::sorted_map_get;
use crate::world::Physics2DWorld;

/// Transient pre-step kinematic state captured on dynamic bodies participating in 2D joints.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PreStepBodyKinematics2D {
    /// Linear velocity immediately prior to `step_with_substeps`.
    pub linvel: Vec2,
    /// Angular velocity immediately prior to `step_with_substeps`.
    pub angvel: f32,
    /// Accumulated user force prior to `step_with_substeps`.
    pub user_force: Vec2,
    /// Accumulated user torque prior to `step_with_substeps`.
    pub user_torque: f32,
    /// Total ECS + dynamic joints attached to this rigid body.
    pub attached_joint_count: u16,
}

#[inline]
fn raw_body_key(handle: RigidBodyHandle) -> u64 {
    let (idx, gen_idx) = handle.into_raw_parts();
    ((u64::from(idx)) << 32) | u64::from(gen_idx)
}

fn record_body_joint_ref(
    table: &mut Vec<(u64, PreStepBodyKinematics2D)>,
    rigid_body_set: &rapier2d::prelude::RigidBodySet,
    sentinel: Option<RigidBodyHandle>,
    handle: RigidBodyHandle,
) {
    if Some(handle) == sentinel {
        return;
    }
    let Some(rb) = rigid_body_set.get(handle) else {
        return;
    };
    if !rb.is_dynamic() || !rb.is_enabled() {
        return;
    }
    let key = raw_body_key(handle);
    match table.binary_search_by_key(&key, |&(k, _)| k) {
        Ok(idx) => {
            table[idx].1.attached_joint_count = table[idx].1.attached_joint_count.saturating_add(1);
        }
        Err(idx) => {
            table.insert(
                idx,
                (
                    key,
                    PreStepBodyKinematics2D {
                        linvel: rb.linvel(),
                        angvel: rb.angvel(),
                        user_force: rb.user_force(),
                        user_torque: rb.user_torque(),
                        attached_joint_count: 1,
                    },
                ),
            );
        }
    }
}

/// Captures pre-step velocity and external force state for all dynamic bodies bound to active
/// ECS or dynamic joints, reusing heap capacity across frames.
pub fn snapshot_pre_step_joint_kinematics(world: &mut Physics2DWorld) {
    let mut table = std::mem::take(&mut world.ecs_sync.joints.pre_step_body_kinematics);
    table.clear();
    if world.ecs_sync.joints.active_joints.is_empty()
        && world.ecs_sync.joints.dynamic_joints.is_empty()
    {
        world.ecs_sync.joints.pre_step_body_kinematics = table;
        return;
    }

    let sentinel = world.ecs_sync.joints.sentinel_anchor_body;
    let bodies = &world.rigid_body_set;
    for rec in world.ecs_sync.joints.active_joints.values() {
        record_body_joint_ref(&mut table, bodies, sentinel, rec.body1);
        if rec.body2 != rec.body1 {
            record_body_joint_ref(&mut table, bodies, sentinel, rec.body2);
        }
    }
    for (_, rec) in &world.ecs_sync.joints.dynamic_joints {
        record_body_joint_ref(&mut table, bodies, sentinel, rec.body1);
        if rec.body2 != rec.body1 {
            record_body_joint_ref(&mut table, bodies, sentinel, rec.body2);
        }
    }
    world.ecs_sync.joints.pre_step_body_kinematics = table;
}

fn body_has_solid_contact(world: &Physics2DWorld, rb: &RigidBody) -> bool {
    for &col_h in rb.colliders() {
        for pair in world.narrow_phase.contact_pairs_with(col_h) {
            if !pair.has_any_active_contact() {
                continue;
            }
            let solid_both = world
                .collider_set
                .get(pair.collider1)
                .is_some_and(|c| !c.is_sensor())
                && world
                    .collider_set
                    .get(pair.collider2)
                    .is_some_and(|c| !c.is_sensor());
            if solid_both {
                return true;
            }
        }
    }
    false
}

fn body_shock_reaction(
    world: &Physics2DWorld,
    handle: RigidBodyHandle,
    measure_torque: bool,
    step_dt: f32,
) -> (Vec2, f32) {
    let Some(pre) = sorted_map_get(
        &world.ecs_sync.joints.pre_step_body_kinematics,
        raw_body_key(handle),
    ) else {
        return (Vec2::ZERO, 0.0);
    };
    if pre.attached_joint_count != 1 {
        return (Vec2::ZERO, 0.0);
    }
    let Some(rb) = world.rigid_body_set.get(handle) else {
        return (Vec2::ZERO, 0.0);
    };
    if !rb.is_dynamic() || !rb.is_enabled() || body_has_solid_contact(world, rb) {
        return (Vec2::ZERO, 0.0);
    }
    let mass = rb.mass();
    if !mass.is_finite() || mass <= 0.0 {
        return (Vec2::ZERO, 0.0);
    }

    let locked = rb.locked_axes();
    let g_vec = world.gravity * rb.gravity_scale();
    let ax = if locked.contains(LockedAxes::TRANSLATION_LOCKED_X) {
        0.0
    } else {
        g_vec.x + pre.user_force.x / mass
    };
    let ay = if locked.contains(LockedAxes::TRANSLATION_LOCKED_Y) {
        0.0
    } else {
        g_vec.y + pre.user_force.y / mass
    };
    let damp_lin = 1.0 / (1.0 + rb.linear_damping().max(0.0) * step_dt);
    let expected_linvel = (pre.linvel + Vec2::new(ax, ay) * step_dt) * damp_lin;
    let post_linvel = rb.linvel();
    let mut f_vec = (post_linvel - expected_linvel) * (mass / step_dt);
    if locked.contains(LockedAxes::TRANSLATION_LOCKED_X) || !f_vec.x.is_finite() {
        f_vec.x = 0.0;
    }
    if locked.contains(LockedAxes::TRANSLATION_LOCKED_Y) || !f_vec.y.is_finite() {
        f_vec.y = 0.0;
    }

    let mut tau_mag = 0.0;
    if measure_torque && !locked.contains(LockedAxes::ROTATION_LOCKED) {
        let inertia = rb.mass_properties().local_mprops.principal_inertia();
        if inertia.is_finite() && inertia > 0.0 {
            let damp_ang = 1.0 / (1.0 + rb.angular_damping().max(0.0) * step_dt);
            let expected_ang = (pre.angvel + (pre.user_torque / inertia) * step_dt) * damp_ang;
            let raw_tau = ((rb.angvel() - expected_ang) * (inertia / step_dt)).abs();
            if raw_tau.is_finite() {
                tau_mag = raw_tau;
            }
        }
    }

    (f_vec, tau_mag)
}

/// Estimates constraint shock force and torque from pre-step vs post-step momentum on an
/// isolated, contact-free rigid body when multi-substep velocity solving absorbed early shocks.
#[must_use]
pub(crate) fn measure_joint_shock_reaction_2d(
    world: &Physics2DWorld,
    body1: RigidBodyHandle,
    body2: RigidBodyHandle,
    kind: DynamicJointKind2D,
    step_dt: f32,
) -> (Vec2, f32) {
    if !step_dt.is_finite() || step_dt <= 0.0 {
        return (Vec2::ZERO, 0.0);
    }
    let constrains_linear = matches!(
        kind,
        DynamicJointKind2D::Fixed
            | DynamicJointKind2D::Revolute
            | DynamicJointKind2D::Prismatic
            | DynamicJointKind2D::Wheel
            | DynamicJointKind2D::Distance
            | DynamicJointKind2D::Relative
    );
    if !constrains_linear {
        return (Vec2::ZERO, 0.0);
    }
    let measure_torque = matches!(kind, DynamicJointKind2D::Fixed);
    let (f1, t1) = body_shock_reaction(world, body1, measure_torque, step_dt);
    let (f2, t2) = if body2 != body1 {
        body_shock_reaction(world, body2, measure_torque, step_dt)
    } else {
        (Vec2::ZERO, 0.0)
    };
    let mag1 = sqrt_f32(f1.length_squared());
    let mag2 = sqrt_f32(f2.length_squared());
    let f_out = if mag1 >= mag2 { f1 } else { f2 };
    (f_out, t1.max(t2))
}
