// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side 2D physics FIFO command buffering with intra-callback write-through shadow tracking
//! and zero-clone guest query resolution across Wasmi and Wasmtime VMs.

use super::buffers::HostStateBuffer;
use ae_ecs::Entity;
use ae_scripting::{MIN_COLLIDER_EXTENT_2D, Physics2DScriptCommand};

pub(super) use super::physics_2d_queries::resolve_wasm_p2d_query;

#[inline]
const fn is_finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

/// Synchronous WASM query requests routed to 2D physics read cache + spatial backend.
#[derive(Debug, Clone, Copy)]
pub enum HostPhysics2DQuery {
    /// Writes effective `[f32; 2]` position to `out_ptr` (`-> i32` bool).
    GetPosition { entity_bits: u64, out_ptr: i32 },
    /// Writes effective `f32` rotation angle to `out_ptr` (`-> i32` bool).
    GetRotation { entity_bits: u64, out_ptr: i32 },
    /// Writes effective `[f32; 2]` linear velocity to `out_ptr` (`-> i32` bool).
    GetVelocity { entity_bits: u64, out_ptr: i32 },
    /// Writes effective `f32` angular velocity to `out_ptr` (`-> i32` bool).
    GetAngularVelocity { entity_bits: u64, out_ptr: i32 },
    /// Returns sleep state (`1=sleeping, 0=awake, -1=untracked`).
    IsSleeping { entity_bits: u64 },
    /// Returns KCC grounded state (`1=grounded, 0=airborne/missing`).
    IsGrounded { entity_bits: u64 },
    /// Returns KCC `time_since_grounded` seconds (`0.0` fallback).
    TimeSinceGrounded { entity_bits: u64 },
    /// Writes active `Joint2D::Target` `[x, y]` anchor to `out_ptr` (`-> i32` bool).
    GetTargetJoint { entity_bits: u64, out_ptr: i32 },
    /// Writes solved `[fx, fy, torque]` joint reaction to `out_ptr` (`-> i32` bool).
    GetJointReaction { entity_bits: u64, out_ptr: i32 },
    /// Executes 2D raycast writing [`WasmRaycastHit2D`] to `out_hit_ptr` (`-> i32` bool).
    Raycast {
        origin: [f32; 2],
        direction: [f32; 2],
        max_dist: f32,
        layer_mask: u32,
        exclude_entity: u64,
        exclude_sensors: bool,
        out_hit_ptr: i32,
    },
    /// Executes 2D linecast writing [`WasmRaycastHit2D`] to `out_hit_ptr` (`-> i32` bool).
    Linecast {
        start: [f32; 2],
        end: [f32; 2],
        layer_mask: u32,
        exclude_entity: u64,
        exclude_sensors: bool,
        out_hit_ptr: i32,
    },
    /// Executes 2D circle sweep writing [`WasmRaycastHit2D`] to `out_hit_ptr` (`-> i32` bool).
    CircleCast {
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_dist: f32,
        layer_mask: u32,
        exclude_entity: u64,
        exclude_sensors: bool,
        out_hit_ptr: i32,
    },
    /// Executes oriented 2D box sweep writing [`WasmRaycastHit2D`] to `out_hit_ptr` (`-> i32` bool).
    BoxCast {
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_dist: f32,
        layer_mask: u32,
        exclude_entity: u64,
        exclude_sensors: bool,
        out_hit_ptr: i32,
    },
    /// Writes overlapping collider entity `u64` bits at `out_ptr`, returning total match count (`-> i32`).
    OverlapPoint {
        point: [f32; 2],
        layer_mask: u32,
        sensor_mode: i32,
        exclude_entity: u64,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Writes circle-overlapping collider entity `u64` bits at `out_ptr`, returning total match count (`-> i32`).
    OverlapCircle {
        center: [f32; 2],
        radius: f32,
        layer_mask: u32,
        sensor_mode: i32,
        exclude_entity: u64,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Writes oriented-box-overlapping collider entity `u64` bits at `out_ptr`, returning total match count (`-> i32`).
    OverlapBox {
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        layer_mask: u32,
        sensor_mode: i32,
        exclude_entity: u64,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Writes capsule-overlapping collider entity `u64` bits at `out_ptr`, returning total match count (`-> i32`).
    OverlapCapsule {
        p0: [f32; 2],
        p1: [f32; 2],
        radius: f32,
        layer_mask: u32,
        sensor_mode: i32,
        exclude_entity: u64,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Reads `Collider2D.enabled` honoring intra-tick write-through shadow (`1`, `0`, or `-1`).
    GetColliderEnabled { entity_bits: u64 },
    /// Writes parametric `[width, height]` extents to `out_ptr` (`-> i32` bool).
    GetColliderSize { entity_bits: u64, out_ptr: i32 },
    /// Writes `Collider2D.offset` `[x, y]` to `out_ptr` (`-> i32` bool).
    GetColliderOffset { entity_bits: u64, out_ptr: i32 },
    /// Writes `RigidBody2D.gravity_scale` (`f32`) to `out_ptr` (`-> i32` bool).
    GetGravityScale { entity_bits: u64, out_ptr: i32 },
    /// Validates `WasmJointAttachDescV1`, allocates deterministic 60-bit `slot_token`, and queues attach (`-> i64`).
    AttachDynamicJoint {
        owner_bits: u64,
        target_bits: u64,
        desc_ptr: i32,
        desc_len: i32,
    },
    /// Returns `1` when `(owner_bits, slot_token)` is alive honoring intra-tick shadow (`0` otherwise).
    IsJointAlive { owner_bits: u64, slot_token: u64 },
    /// Projects `point` onto `entity_bits`'s collider writing `[f32; 2]` to `out_ptr` (`-> i32` bool).
    ClosestPoint {
        entity_bits: u64,
        point: [f32; 2],
        out_ptr: i32,
    },
    /// Computes distance between `entity_a` and `entity_b`, writing `f32` to `out_ptr` (`-> i32` bool).
    Distance {
        entity_a: u64,
        entity_b: u64,
        out_ptr: i32,
    },
    /// Returns `1` when `entity_a` and `entity_b` share an active contact or trigger overlap.
    IsTouching { entity_a: u64, entity_b: u64 },
}

impl HostStateBuffer {
    fn push_p2d(&mut self, cmd: Physics2DScriptCommand) {
        self.physics_2d_shadow.record_command(&cmd);
        self.push_ext_cmd(cmd);
    }

    /// Buffers a `SetVelocity2D` command with immediate write-through shadow update.
    pub fn queue_p2d_set_velocity(&mut self, entity_bits: u64, linear: [f32; 2], angular: f32) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(linear) && angular.is_finite() {
            self.push_p2d(Physics2DScriptCommand::SetVelocity2D {
                entity_bits,
                linear,
                angular,
            });
        }
    }

    /// Buffers a `MovePosition2D` command with immediate write-through shadow update.
    pub fn queue_p2d_move_position(&mut self, entity_bits: u64, position: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(position) {
            self.push_p2d(Physics2DScriptCommand::MovePosition2D {
                entity_bits,
                position,
            });
        }
    }

    /// Buffers a `MoveRotation2D` command with immediate write-through shadow update.
    pub fn queue_p2d_move_rotation(&mut self, entity_bits: u64, angle_rad: f32) {
        if Entity::from_bits(entity_bits).is_some() && angle_rad.is_finite() {
            self.push_p2d(Physics2DScriptCommand::MoveRotation2D {
                entity_bits,
                angle_rad,
            });
        }
    }

    /// Buffers a `MovePose2D` command with immediate write-through shadow update.
    pub fn queue_p2d_move_pose(&mut self, entity_bits: u64, position: [f32; 2], angle_rad: f32) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(position) && angle_rad.is_finite()
        {
            self.push_p2d(Physics2DScriptCommand::MovePose2D {
                entity_bits,
                position,
                angle_rad,
            });
        }
    }

    /// Buffers `AddForce2D` after finite checks.
    pub fn queue_p2d_add_force(&mut self, entity_bits: u64, force: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(force) {
            self.push_p2d(Physics2DScriptCommand::AddForce2D { entity_bits, force });
        }
    }

    /// Buffers `AddForceAtPoint2D` after finite checks.
    pub fn queue_p2d_add_force_at_point(
        &mut self,
        entity_bits: u64,
        force: [f32; 2],
        point: [f32; 2],
    ) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(force) && is_finite2(point) {
            self.push_p2d(Physics2DScriptCommand::AddForceAtPoint2D {
                entity_bits,
                force,
                point,
            });
        }
    }

    /// Buffers `ApplyImpulse2D` after finite checks.
    pub fn queue_p2d_apply_impulse(&mut self, entity_bits: u64, impulse: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(impulse) {
            self.push_p2d(Physics2DScriptCommand::ApplyImpulse2D {
                entity_bits,
                impulse,
            });
        }
    }

    /// Buffers `ApplyImpulseAtPoint2D` after finite checks.
    pub fn queue_p2d_apply_impulse_at_point(
        &mut self,
        entity_bits: u64,
        impulse: [f32; 2],
        point: [f32; 2],
    ) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(impulse) && is_finite2(point) {
            self.push_p2d(Physics2DScriptCommand::ApplyImpulseAtPoint2D {
                entity_bits,
                impulse,
                point,
            });
        }
    }

    /// Buffers `AddTorque2D` after finite check.
    pub fn queue_p2d_add_torque(&mut self, entity_bits: u64, torque: f32) {
        if Entity::from_bits(entity_bits).is_some() && torque.is_finite() {
            self.push_p2d(Physics2DScriptCommand::AddTorque2D {
                entity_bits,
                torque,
            });
        }
    }

    /// Buffers `ApplyAngularImpulse2D` after finite check.
    pub fn queue_p2d_apply_angular_impulse(&mut self, entity_bits: u64, impulse: f32) {
        if Entity::from_bits(entity_bits).is_some() && impulse.is_finite() {
            self.push_p2d(Physics2DScriptCommand::ApplyAngularImpulse2D {
                entity_bits,
                impulse,
            });
        }
    }

    /// Buffers `SetTargetJoint2D` updating anchor shadow (`slot_token = 0`) and waking target.
    pub fn queue_p2d_set_target_joint(&mut self, entity_bits: u64, target: [f32; 2]) {
        self.queue_p2d_set_target_joint_slot(entity_bits, 0, target);
    }

    /// Buffers `SetTargetJoint2D` targeting an authored (`0`) or dynamic (`> 0`) joint slot.
    pub fn queue_p2d_set_target_joint_slot(
        &mut self,
        entity_bits: u64,
        slot_token: u64,
        target: [f32; 2],
    ) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(target) {
            self.push_p2d(Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits,
                slot_token,
                target,
            });
        }
    }

    /// Buffers `SetColliderEnabled2D` with immediate write-through shadow update.
    pub fn queue_p2d_set_collider_enabled(&mut self, entity_bits: u64, enabled: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_p2d(Physics2DScriptCommand::SetColliderEnabled2D {
                entity_bits,
                enabled,
            });
        }
    }

    /// Buffers `SetColliderSize2D` when extents are finite and `>= MIN_COLLIDER_EXTENT_2D`.
    pub fn queue_p2d_set_collider_size(&mut self, entity_bits: u64, size: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some()
            && is_finite2(size)
            && size[0] >= MIN_COLLIDER_EXTENT_2D
            && size[1] >= MIN_COLLIDER_EXTENT_2D
        {
            self.push_p2d(Physics2DScriptCommand::SetColliderSize2D { entity_bits, size });
        }
    }

    /// Buffers `SetColliderOffset2D` with immediate write-through shadow update.
    pub fn queue_p2d_set_collider_offset(&mut self, entity_bits: u64, offset: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(offset) {
            self.push_p2d(Physics2DScriptCommand::SetColliderOffset2D {
                entity_bits,
                offset,
            });
        }
    }

    /// Buffers `SetGravityScale2D` with immediate write-through shadow update.
    pub fn queue_p2d_set_gravity_scale(&mut self, entity_bits: u64, gravity_scale: f32) {
        if Entity::from_bits(entity_bits).is_some() && gravity_scale.is_finite() {
            self.push_p2d(Physics2DScriptCommand::SetGravityScale2D {
                entity_bits,
                gravity_scale,
            });
        }
    }

    /// Buffers `DetachDynamicJoint2D` with immediate shadow removal and dual-body wakeup.
    pub fn queue_p2d_detach_joint(&mut self, owner_bits: u64, slot_token: u64) {
        if Entity::from_bits(owner_bits).is_some() && slot_token != 0 {
            self.push_p2d(Physics2DScriptCommand::DetachDynamicJoint2D {
                owner_bits,
                slot_token,
            });
        }
    }

    /// Buffers `SetJointMotor2D` updating motor velocity and torque/force cap.
    pub fn queue_p2d_set_joint_motor(
        &mut self,
        owner_bits: u64,
        slot_token: u64,
        enabled: bool,
        speed: f32,
        max_force_or_torque: f32,
    ) {
        if Entity::from_bits(owner_bits).is_some()
            && speed.is_finite()
            && max_force_or_torque.is_finite()
            && max_force_or_torque >= 0.0
        {
            self.push_p2d(Physics2DScriptCommand::SetJointMotor2D {
                owner_bits,
                slot_token,
                enabled,
                speed,
                max_force_or_torque,
            });
        }
    }

    /// Buffers `IgnoreCollision2D` pair toggle.
    pub fn queue_p2d_ignore_collision(&mut self, entity_a: u64, entity_b: u64, ignore: bool) {
        if Entity::from_bits(entity_a).is_some() && Entity::from_bits(entity_b).is_some() {
            self.push_p2d(Physics2DScriptCommand::IgnoreCollision2D {
                entity_a_bits: entity_a,
                entity_b_bits: entity_b,
                ignore,
            });
        }
    }

    /// Buffers `SetDropThrough2D` timer window.
    pub fn queue_p2d_set_drop_through(&mut self, entity_bits: u64, duration_secs: f32) {
        if Entity::from_bits(entity_bits).is_some() && duration_secs.is_finite() {
            self.push_p2d(Physics2DScriptCommand::SetDropThrough2D {
                entity_bits,
                duration_secs,
            });
        }
    }

    /// Buffers explicit `BreakJoint2D` rupture.
    pub fn queue_p2d_break_joint(&mut self, entity_bits: u64) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_p2d(Physics2DScriptCommand::BreakJoint2D { entity_bits });
        }
    }

    /// Buffers `Sleep2D` with write-through shadow update.
    pub fn queue_p2d_sleep(&mut self, entity_bits: u64) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_p2d(Physics2DScriptCommand::Sleep2D { entity_bits });
        }
    }

    /// Buffers `WakeUp2D` with write-through shadow update.
    pub fn queue_p2d_wake_up(&mut self, entity_bits: u64) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_p2d(Physics2DScriptCommand::WakeUp2D { entity_bits });
        }
    }

    /// Buffers `SetSimulated2D` toggle with write-through shadow update.
    pub fn queue_p2d_set_simulated(&mut self, entity_bits: u64, simulated: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_p2d(Physics2DScriptCommand::SetSimulated2D {
                entity_bits,
                simulated,
            });
        }
    }

    /// Buffers `MoveCharacter2D` kinematic sweep.
    pub fn queue_p2d_move_character(&mut self, entity_bits: u64, desired: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some() && is_finite2(desired) {
            self.push_p2d(Physics2DScriptCommand::MoveCharacter2D {
                entity_bits,
                desired,
            });
        }
    }

    /// Buffers `StepManual2D` for `ScriptManual` stepping.
    pub fn queue_p2d_step_manual(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            self.push_p2d(Physics2DScriptCommand::StepManual2D { dt });
        }
    }
}
