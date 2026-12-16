// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred 2D physics extension commands emitted by Rhai and WASM scripts in strict FIFO order.

use super::types::DynamicJointScriptSpec2D;
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};

/// Deferred 2D physics command pushed into [`ExtensionCommandQueue`] in exact FIFO order.
///
/// Mirrors `ae-2d-physics` [`crate::PhysicsCommand2D`] without coupling `ae_scripting` to Rapier2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Physics2DScriptCommand {
    /// Sets linear and angular velocities immediately on target entity and wakes if non-zero.
    SetVelocity2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear velocity `[vx, vy]` in world units/sec.
        linear: [f32; 2],
        /// Angular velocity around Z in radians/sec.
        angular: f32,
    },
    /// Moves a kinematic body via sweep or teleports a dynamic/fixed body (`prev = curr` on teleport).
    MovePosition2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination world XY coordinate.
        position: [f32; 2],
    },
    /// Rotates a kinematic body cleanly or teleports a dynamic/fixed body rotation.
    MoveRotation2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Moves and rotates a kinematic or dynamic body atomically.
    MovePose2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination world XY coordinate.
        position: [f32; 2],
        /// Destination planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Accumulates continuous world-space force `[fx, fy]` at center of mass.
    AddForce2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: [f32; 2],
    },
    /// Accumulates continuous world-space force at world point `[px, py]`.
    AddForceAtPoint2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: [f32; 2],
        /// World-space application coordinate `[px, py]`.
        point: [f32; 2],
    },
    /// Applies instantaneous linear impulse `[ix, iy]` at center of mass.
    ApplyImpulse2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear impulse vector in N·s.
        impulse: [f32; 2],
    },
    /// Applies instantaneous linear impulse `[ix, iy]` at world coordinate `[px, py]`.
    ApplyImpulseAtPoint2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear impulse vector in N·s.
        impulse: [f32; 2],
        /// World-space application coordinate `[px, py]`.
        point: [f32; 2],
    },
    /// Accumulates planar torque around Z.
    AddTorque2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Torque in N·m.
        torque: f32,
    },
    /// Applies instantaneous angular impulse around Z.
    ApplyAngularImpulse2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Angular impulse in N·m·s.
        impulse: f32,
    },
    /// Updates a `Joint2D::Target` world target anchor (`slot_token == 0` for ECS, else dynamic).
    SetTargetJoint2D {
        /// Joint owner entity packed bits.
        entity_bits: u64,
        /// Slot token (`0` for authored ECS `Joint2D`, else runtime dynamic slot token).
        slot_token: u64,
        /// Target world XY anchor coordinate.
        target: [f32; 2],
    },
    /// Enables or disables `Collider2D.enabled` at runtime while preserving dynamic mass.
    SetColliderEnabled2D {
        /// Collider owner entity packed bits.
        entity_bits: u64,
        /// Target enabled flag.
        enabled: bool,
    },
    /// Resizes parametric `Collider2D.shape` (`Cuboid`, `Circle`, `Capsule`) to full `[width, height]`.
    SetColliderSize2D {
        /// Collider entity packed bits.
        entity_bits: u64,
        /// Target planar `[width, height]` extents.
        size: [f32; 2],
    },
    /// Updates `Collider2D.offset` `[x, y]` relative to entity transform immediately.
    SetColliderOffset2D {
        /// Collider entity packed bits.
        entity_bits: u64,
        /// Target local `[x, y]` positional offset.
        offset: [f32; 2],
    },
    /// Updates `RigidBody2D.gravity_scale` at runtime and wakes the body.
    SetGravityScale2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Signed gravity multiplier (`1.0` default, `0.0` weightless, `< 0.0` inverted).
        gravity_scale: f32,
    },
    /// Attaches a pre-validated multi-slot dynamic joint with deterministic 60-bit `slot_token`.
    AttachDynamicJoint2D {
        /// Owning rigid-body entity packed bits.
        owner_bits: u64,
        /// Target rigid-body entity packed bits (`0` = world sentinel anchor).
        target_bits: u64,
        /// Pre-allocated deterministic 60-bit slot token (`> 0`).
        slot_token: u64,
        /// Constraint parameters validated at attach time.
        spec: DynamicJointScriptSpec2D,
    },
    /// Detaches an active multi-slot dynamic joint and wakes both connected bodies.
    DetachDynamicJoint2D {
        /// Owning rigid-body entity packed bits.
        owner_bits: u64,
        /// Slot token assigned on attachment.
        slot_token: u64,
    },
    /// Updates live motor enablement, speed, and torque/force limit on an authored or dynamic joint.
    SetJointMotor2D {
        /// Owning rigid-body entity packed bits.
        owner_bits: u64,
        /// Target slot token (`0` = authored ECS `Joint2D`, else dynamic joint slot).
        slot_token: u64,
        /// Motor enablement toggle.
        enabled: bool,
        /// Target motor angular/linear velocity.
        speed: f32,
        /// Maximum motor torque or force limit (`>= 0.0`).
        max_force_or_torque: f32,
    },
    /// Enables or disables persistent contact filtering between two collider entities.
    IgnoreCollision2D {
        /// First collider entity packed bits.
        entity_a_bits: u64,
        /// Second collider entity packed bits.
        entity_b_bits: u64,
        /// `true` ignores collisions; `false` re-enables them.
        ignore: bool,
    },
    /// Activates or clears a timed pass-through window against `PlatformOneWay` colliders.
    SetDropThrough2D {
        /// Target character/collider entity packed bits.
        entity_bits: u64,
        /// Duration in seconds (`<= 0.0` clears drop-through immediately).
        duration_secs: f32,
    },
    /// Explicitly removes/breaks an active ECS `Joint2D` owned by `entity_bits`.
    BreakJoint2D {
        /// Joint owner entity packed bits.
        entity_bits: u64,
    },
    /// Forces target rigid body asleep immediately (`vel = 0`).
    Sleep2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
    },
    /// Strongly wakes target rigid body immediately.
    WakeUp2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
    },
    /// Enables or disables simulation participation on target rigid body.
    SetSimulated2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Target enabled flag.
        simulated: bool,
    },
    /// Executes a kinematic 2D character controller sweep by `[dx, dy]`.
    MoveCharacter2D {
        /// Target entity with `CharacterController2D`.
        entity_bits: u64,
        /// Desired planar translation `[dx, dy]` for this step.
        desired: [f32; 2],
    },
    /// Triggers an explicit manual simulation advance (`PhysicsSimulationMode2D::ScriptManual`).
    StepManual2D {
        /// Delta time step in seconds (`0.0 < dt <= 0.1`).
        dt: f32,
    },
}

impl ExtensionCommand for Physics2DScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
