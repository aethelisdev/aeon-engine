// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! FIFO 2D physics command queue supporting sleep/wake, kinematic sweeps, teleports, and impulses.

use ae_plugin_api::{ColliderShape2D, JointKind2D};
use glam::Vec2;
use rapier2d::prelude::{ColliderHandle, Pose, Rot2};
use serde::{Deserialize, Serialize};

use crate::joints::dynamic::{
    DynamicJointAttachSpec2D, attach_dynamic_joint, detach_dynamic_joint, set_joint_motor_params,
    set_target_joint_anchor,
};

use crate::sync::collider_control::{
    apply_collider_enabled_state, apply_collider_pose_update, apply_collider_shape_update,
    mark_passive_contacts_invalidated,
};
use crate::sync::pose_tracker::InterpBodyPose2D;
use crate::world::Physics2DWorld;

/// Deterministic command queued against a 2D physics entity before stepping the world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PhysicsCommand2D {
    /// Moves a kinematic body cleanly via `set_next_kinematic_translation`, or teleports dynamic/fixed bodies.
    MovePosition {
        /// Target entity packed 64-bit ID (`Entity::to_bits().get()`).
        entity_bits: u64,
        /// Target world XY position.
        position: Vec2,
    },
    /// Rotates a kinematic body cleanly via `set_next_kinematic_rotation`, or teleports dynamic/fixed bodies.
    MoveRotation {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Target planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Moves and rotates a kinematic or dynamic body atomically (`prev = curr` on teleport).
    MovePose {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Target world XY position.
        position: Vec2,
        /// Target planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Sets linear and angular velocities immediately on the rigid body (waking if non-zero).
    SetVelocity {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Linear velocity in world units/sec.
        linear: Vec2,
        /// Angular velocity in radians/sec.
        angular: f32,
    },
    /// Forces a rigid body into sleep state immediately (`vel = 0`).
    Sleep {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
    },
    /// Strongly wakes a sleeping rigid body immediately.
    WakeUp {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
    },
    /// Enables or disables simulation participation for the target rigid body.
    SetSimulated {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Target enabled state.
        simulated: bool,
    },
    /// Accumulates a world-space force at the body center of mass.
    AddForce {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: Vec2,
    },
    /// Accumulates a world-space force at a world-space point (generating torque about CoM).
    AddForceAtPoint {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: Vec2,
        /// World-space application point.
        point: Vec2,
    },
    /// Applies an instantaneous linear momentum impulse at center of mass.
    ApplyImpulse {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Impulse vector in N·s.
        impulse: Vec2,
    },
    /// Applies an instantaneous linear momentum impulse at a world-space point.
    ApplyImpulseAtPoint {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Impulse vector in N·s.
        impulse: Vec2,
        /// World-space application point.
        point: Vec2,
    },
    /// Accumulates a planar torque around Z.
    AddTorque {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Torque in N·m.
        torque: f32,
    },
    /// Applies an instantaneous angular impulse around Z.
    ApplyAngularImpulse {
        /// Target entity packed 64-bit ID.
        entity_bits: u64,
        /// Angular impulse in N·m·s.
        impulse: f32,
    },
    /// Updates a `JointKind2D::Target` world target anchor in place and wakes attached bodies.
    SetTargetJoint {
        /// Joint owner entity packed 64-bit ID.
        entity_bits: u64,
        /// Target slot token (`0` = authored ECS `Joint2D`, `>0` = runtime dynamic slot).
        slot_token: u64,
        /// New world-space target coordinate.
        target: Vec2,
    },
    /// Attaches a runtime dynamic multi-slot joint between `owner_bits` and `target_bits` (`0` = world).
    AttachDynamicJoint {
        /// Owning rigid-body entity packed 64-bit ID.
        owner_bits: u64,
        /// Pre-validated deterministic 60-bit slot token (`> 0`).
        slot_token: u64,
        /// Target rigid-body entity packed 64-bit ID (`0` = world sentinel anchor).
        target_bits: u64,
        /// Automatically derives connected anchor coordinates from live body poses when true.
        auto_configure_connected_anchor: bool,
        /// Enables contacts between the two connected bodies while attached.
        collide_connected: bool,
        /// Optional positive force rupture threshold (`Newtons`).
        break_force: Option<f32>,
        /// Optional positive torque rupture threshold (`N·m`).
        break_torque: Option<f32>,
        /// Variant-specific constraint configuration.
        kind: JointKind2D,
    },
    /// Detaches a runtime dynamic joint `(owner_bits, slot_token)` and wakes both connected bodies.
    DetachDynamicJoint {
        /// Owning rigid-body entity packed 64-bit ID.
        owner_bits: u64,
        /// Runtime slot token assigned at attachment.
        slot_token: u64,
    },
    /// Updates motor speed/drive state on an authored (`slot_token == 0`) or dynamic joint.
    SetJointMotor {
        /// Owning rigid-body entity packed 64-bit ID.
        entity_bits: u64,
        /// Target slot token (`0` = authored ECS `Joint2D`, `>0` = runtime dynamic slot).
        slot_token: u64,
        /// Enables or disables active motor drive.
        enable_motor: bool,
        /// Target angular (`rad/s`) or linear (`units/s`) motor velocity.
        motor_speed: f32,
        /// Maximum motor torque (`N·m`) or force (`Newtons`).
        max_force_or_torque: f32,
    },
    /// Enables or disables a persistent collision-ignore relationship between two collider entities.
    IgnoreCollision {
        /// First entity packed 64-bit ID.
        entity_a_bits: u64,
        /// Second entity packed 64-bit ID.
        entity_b_bits: u64,
        /// When true, contacts between A and B are suppressed in `PhysicsHooks::filter_contact_pair`.
        ignore: bool,
    },
    /// Temporarily passes an entity's colliders through `PlatformOneWay` surfaces for `duration_secs`.
    SetDropThrough {
        /// Dropping entity packed 64-bit ID.
        entity_bits: u64,
        /// Drop-through window in seconds (`<= 0.0` clears active drop-through).
        duration_secs: f32,
    },
    /// Explicitly removes/breaks an active joint by owner entity.
    BreakJoint {
        /// Joint owner entity packed 64-bit ID.
        entity_bits: u64,
    },
    /// Enables or suspends all colliders owned by `entity_bits` without detaching components.
    SetColliderEnabled {
        /// Target collider owner entity packed 64-bit ID.
        entity_bits: u64,
        /// Target active collider state.
        enabled: bool,
    },
    /// Updates runtime rigid-body gravity multiplier immediately and wakes the body.
    SetGravityScale {
        /// Target rigid body entity packed 64-bit ID.
        entity_bits: u64,
        /// Signed gravity scale multiplier (`1.0` default, `0.0` weightless, `< 0.0` inverted).
        gravity_scale: f32,
    },
    /// Replaces a registered collider's shape in place (e.g. runtime box/circle/capsule resize).
    SetColliderShape {
        /// Target collider entity packed 64-bit ID.
        entity_bits: u64,
        /// Updated shape specification.
        shape: ColliderShape2D,
        /// World planar scale `[sx, sy]` applied during Rapier shape construction.
        world_scale: Vec2,
    },
    /// Updates a registered collider's local pose relative to owning rigid body (or world pose if static).
    SetColliderPose {
        /// Target collider entity packed 64-bit ID.
        entity_bits: u64,
        /// Target Rapier pose.
        pose: Pose,
        /// `true` when relative to an owning rigid body, `false` for standalone world pose.
        has_parent_body: bool,
    },
}

/// Returns the deterministic intra-tick flush phase rank (`0..=4`) preserving FIFO order
/// inside each phase (`Body/Move -> SetColliderEnabled -> AttachDynamicJoint -> SetMotor/Target -> DetachDynamicJoint`).
#[must_use]
pub const fn command_phase_rank(cmd: &PhysicsCommand2D) -> u8 {
    match cmd {
        PhysicsCommand2D::SetColliderEnabled { .. } => 1,
        PhysicsCommand2D::AttachDynamicJoint { .. } => 2,
        PhysicsCommand2D::SetTargetJoint { .. } | PhysicsCommand2D::SetJointMotor { .. } => 3,
        PhysicsCommand2D::DetachDynamicJoint { .. } | PhysicsCommand2D::BreakJoint { .. } => 4,
        _ => 0,
    }
}

/// Applies a single queued [`PhysicsCommand2D`] onto `world`, collecting any teleported collider handles
/// that require immediate BVH AABB synchronization.
pub fn execute_physics_command(
    world: &mut Physics2DWorld,
    cmd: PhysicsCommand2D,
    moved_colliders: &mut Vec<ColliderHandle>,
) {
    match cmd {
        PhysicsCommand2D::MovePosition {
            entity_bits,
            position,
        } => {
            if !position.x.is_finite() || !position.y.is_finite() {
                return;
            }
            apply_move_pose(world, entity_bits, Some(position), None, moved_colliders);
        }
        PhysicsCommand2D::MoveRotation {
            entity_bits,
            angle_rad,
        } => {
            if !angle_rad.is_finite() {
                return;
            }
            apply_move_pose(world, entity_bits, None, Some(angle_rad), moved_colliders);
        }
        PhysicsCommand2D::MovePose {
            entity_bits,
            position,
            angle_rad,
        } => {
            if !position.x.is_finite() || !position.y.is_finite() || !angle_rad.is_finite() {
                return;
            }
            apply_move_pose(
                world,
                entity_bits,
                Some(position),
                Some(angle_rad),
                moved_colliders,
            );
        }
        PhysicsCommand2D::SetVelocity {
            entity_bits,
            linear,
            angular,
        } => {
            if !linear.x.is_finite() || !linear.y.is_finite() || !angular.is_finite() {
                return;
            }
            let Some(handle) = world.ecs_sync.body_handle(entity_bits) else {
                return;
            };
            if let Some(rb) = world.rigid_body_set.get_mut(handle) {
                let wake = linear != Vec2::ZERO || angular != 0.0;
                rb.set_linvel(linear, wake);
                rb.set_angvel(angular, wake);
                world
                    .ecs_sync
                    .pose_tracker
                    .record_velocity(entity_bits, linear, angular);
            }
        }
        PhysicsCommand2D::Sleep { entity_bits } => {
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.sleep();
            }
        }
        PhysicsCommand2D::WakeUp { entity_bits } => {
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.wake_up(true);
            }
        }
        PhysicsCommand2D::SetSimulated {
            entity_bits,
            simulated,
        } => {
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.set_enabled(simulated);
            }
        }
        PhysicsCommand2D::AddForce { entity_bits, force } => {
            if !force.x.is_finite() || !force.y.is_finite() {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.add_force(force, force != Vec2::ZERO);
            }
        }
        PhysicsCommand2D::AddForceAtPoint {
            entity_bits,
            force,
            point,
        } => {
            if !force.x.is_finite()
                || !force.y.is_finite()
                || !point.x.is_finite()
                || !point.y.is_finite()
            {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.add_force_at_point(force, point, force != Vec2::ZERO);
            }
        }
        PhysicsCommand2D::ApplyImpulse {
            entity_bits,
            impulse,
        } => {
            if !impulse.x.is_finite() || !impulse.y.is_finite() {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.apply_impulse(impulse, impulse != Vec2::ZERO);
            }
        }
        PhysicsCommand2D::ApplyImpulseAtPoint {
            entity_bits,
            impulse,
            point,
        } => {
            if !impulse.x.is_finite()
                || !impulse.y.is_finite()
                || !point.x.is_finite()
                || !point.y.is_finite()
            {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.apply_impulse_at_point(impulse, point, impulse != Vec2::ZERO);
            }
        }
        PhysicsCommand2D::AddTorque {
            entity_bits,
            torque,
        } => {
            if !torque.is_finite() {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.add_torque(torque, torque != 0.0);
            }
        }
        PhysicsCommand2D::ApplyAngularImpulse {
            entity_bits,
            impulse,
        } => {
            if !impulse.is_finite() {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.apply_torque_impulse(impulse, impulse != 0.0);
            }
        }
        PhysicsCommand2D::SetTargetJoint {
            entity_bits,
            slot_token,
            target,
        } => {
            set_target_joint_anchor(world, entity_bits, slot_token, target);
        }
        PhysicsCommand2D::AttachDynamicJoint {
            owner_bits,
            slot_token,
            target_bits,
            auto_configure_connected_anchor,
            collide_connected,
            break_force,
            break_torque,
            kind,
        } => {
            attach_dynamic_joint(
                world,
                DynamicJointAttachSpec2D {
                    owner_bits,
                    slot_token,
                    target_bits,
                    auto_configure_connected_anchor,
                    collide_connected,
                    break_force,
                    break_torque,
                    kind,
                },
            );
        }
        PhysicsCommand2D::DetachDynamicJoint {
            owner_bits,
            slot_token,
        } => {
            detach_dynamic_joint(world, owner_bits, slot_token);
        }
        PhysicsCommand2D::SetJointMotor {
            entity_bits,
            slot_token,
            enable_motor,
            motor_speed,
            max_force_or_torque,
        } => {
            set_joint_motor_params(
                world,
                entity_bits,
                slot_token,
                enable_motor,
                motor_speed,
                max_force_or_torque,
            );
        }
        PhysicsCommand2D::IgnoreCollision {
            entity_a_bits,
            entity_b_bits,
            ignore,
        } => {
            apply_ignore_collision(world, entity_a_bits, entity_b_bits, ignore);
        }
        PhysicsCommand2D::SetDropThrough {
            entity_bits,
            duration_secs,
        } => {
            apply_drop_through(world, entity_bits, duration_secs);
        }
        PhysicsCommand2D::BreakJoint { entity_bits } => {
            world.ecs_sync.joints.manually_broken.insert(entity_bits);
            world
                .ecs_sync
                .joints
                .remove_joint(&mut world.impulse_joint_set, entity_bits);
        }
        PhysicsCommand2D::SetColliderEnabled {
            entity_bits,
            enabled,
        } => {
            apply_collider_enabled_state(world, entity_bits, enabled);
        }
        PhysicsCommand2D::SetGravityScale {
            entity_bits,
            gravity_scale,
        } => {
            if !gravity_scale.is_finite() {
                return;
            }
            if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
                && let Some(rb) = world.rigid_body_set.get_mut(handle)
            {
                rb.set_gravity_scale(gravity_scale, true);
            }
        }
        PhysicsCommand2D::SetColliderShape {
            entity_bits,
            shape,
            world_scale,
        } => {
            apply_collider_shape_update(world, entity_bits, &shape, world_scale, moved_colliders);
        }
        PhysicsCommand2D::SetColliderPose {
            entity_bits,
            pose,
            has_parent_body,
        } => {
            apply_collider_pose_update(world, entity_bits, pose, has_parent_body, moved_colliders);
        }
    }
}

fn collect_entity_colliders(world: &Physics2DWorld, entity_bits: u64) -> Vec<ColliderHandle> {
    let mut handles = Vec::new();
    if let Some(col) = world.ecs_sync.collider_handle(entity_bits) {
        handles.push(col);
    }
    if let Some(cache) = world.ecs_sync.composite_caches.get(&entity_bits) {
        handles.extend(cache.chunk_handles());
    }
    if let Some(rb_handle) = world.ecs_sync.body_handle(entity_bits)
        && let Some(rb) = world.rigid_body_set.get(rb_handle)
    {
        for &ch in rb.colliders() {
            if !handles.contains(&ch) {
                handles.push(ch);
            }
        }
    }
    handles
}

fn apply_ignore_collision(
    world: &mut Physics2DWorld,
    entity_a_bits: u64,
    entity_b_bits: u64,
    ignore: bool,
) {
    let cols_a = collect_entity_colliders(world, entity_a_bits);
    let cols_b = collect_entity_colliders(world, entity_b_bits);
    for col_a in cols_a {
        for &col_b in &cols_b {
            world
                .hooks
                .set_pair_ignored(&mut world.collider_set, col_a, col_b, ignore);
        }
    }
}

fn apply_drop_through(world: &mut Physics2DWorld, entity_bits: u64, duration_secs: f32) {
    let cols = collect_entity_colliders(world, entity_bits);
    for col in cols {
        world
            .hooks
            .set_drop_through(&mut world.collider_set, col, duration_secs);
    }
}

fn apply_move_pose(
    world: &mut Physics2DWorld,
    entity_bits: u64,
    pos_opt: Option<Vec2>,
    angle_opt: Option<f32>,
    moved_colliders: &mut Vec<ColliderHandle>,
) {
    if let Some(handle) = world.ecs_sync.body_handle(entity_bits)
        && let Some(rb) = world.rigid_body_set.get_mut(handle)
    {
        if rb.is_kinematic() {
            if let (Some(p), Some(a)) = (pos_opt, angle_opt) {
                rb.set_next_kinematic_position(Pose::from_parts(p, Rot2::from_angle(a)));
            } else if let Some(p) = pos_opt {
                rb.set_next_kinematic_translation(p);
            } else if let Some(a) = angle_opt {
                rb.set_next_kinematic_rotation(Rot2::from_angle(a));
            }
            rb.wake_up(true);
            mark_passive_contacts_invalidated(world, entity_bits);
            return;
        }

        let current = *rb.position();
        let next_pos = pos_opt.unwrap_or(current.translation);
        let next_rot = angle_opt.map_or(current.rotation, Rot2::from_angle);
        let target_pose = Pose::from_parts(next_pos, next_rot);
        rb.set_position(target_pose, true);
        moved_colliders.extend_from_slice(rb.colliders());
        world.ecs_sync.pose_tracker.interp_poses.insert(
            entity_bits,
            InterpBodyPose2D::from_rapier_pose(&target_pose),
        );
        mark_passive_contacts_invalidated(world, entity_bits);
        return;
    }

    if let Some(col_h) = world.ecs_sync.collider_handle(entity_bits)
        && let Some(col) = world.collider_set.get_mut(col_h)
        && col.parent().is_none()
    {
        let current = *col.position();
        let next_pos = pos_opt.unwrap_or(current.translation);
        let next_rot = angle_opt.map_or(current.rotation, Rot2::from_angle);
        col.set_position(Pose::from_parts(next_pos, next_rot));
        moved_colliders.push(col_h);
        mark_passive_contacts_invalidated(world, entity_bits);
    }
}
