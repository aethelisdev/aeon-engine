// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! FIFO 2D physics command queue supporting sleep/wake, kinematic sweeps, teleports, and impulses.

use glam::Vec2;
use rapier2d::prelude::{ColliderHandle, Pose, RigidBodyHandle, Rot2};
use serde::{Deserialize, Serialize};

use crate::sync::pose_tracker::InterpBodyPose2D;
use crate::world::Physics2DWorld;

/// Deterministic command queued against a 2D physics entity before stepping the world.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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
    /// Updates a `JointKind2D::Target` world target anchor in place and wakes the attached body.
    SetTargetJoint {
        /// Joint owner entity packed 64-bit ID.
        entity_bits: u64,
        /// New world-space target coordinate.
        target: Vec2,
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
            target,
        } => {
            world.ecs_sync.joints.set_target_anchor_in_place(
                &mut world.impulse_joint_set,
                &mut world.rigid_body_set,
                entity_bits,
                target,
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
    let Some(handle): Option<RigidBodyHandle> = world.ecs_sync.body_handle(entity_bits) else {
        return;
    };
    let Some(rb) = world.rigid_body_set.get_mut(handle) else {
        return;
    };

    if rb.is_kinematic() {
        if let (Some(p), Some(a)) = (pos_opt, angle_opt) {
            rb.set_next_kinematic_position(Pose::from_parts(p, Rot2::from_angle(a)));
        } else if let Some(p) = pos_opt {
            rb.set_next_kinematic_translation(p);
        } else if let Some(a) = angle_opt {
            rb.set_next_kinematic_rotation(Rot2::from_angle(a));
        }
        rb.wake_up(true);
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
}
