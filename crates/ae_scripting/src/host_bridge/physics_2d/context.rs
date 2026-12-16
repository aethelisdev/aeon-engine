// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`ScriptHostContext`] extension helpers for validated 2D physics write queuing and
//! write-through shadow + spatial query reads.

use super::cache::{
    Physics2DReadCache, allocate_dynamic_joint_token, resolve_body_snapshot,
    resolve_collider_enabled, resolve_collider_offset, resolve_collider_size,
    resolve_gravity_scale, resolve_joint_alive,
};
use super::commands::Physics2DScriptCommand;
use super::shadow::Physics2DWriteShadow;
use super::types::{
    DynamicJointScriptSpec2D, Physics2DBodySnapshot, Physics2DOverlapHit, Physics2DQueryFilter,
    Physics2DRayHit,
};
use crate::host_bridge::write_context::{ScriptHostContext, entity_from_bits};

#[inline]
const fn is_finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

impl<'a> ScriptHostContext<'a> {
    /// Queues a `SetVelocity2D` extension command when inputs are valid and finite.
    pub fn p2d_set_velocity(&mut self, entity_bits: u64, linear: [f32; 2], angular: f32) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(linear) && angular.is_finite() {
            self.push_extension_command(Physics2DScriptCommand::SetVelocity2D {
                entity_bits,
                linear,
                angular,
            });
        }
    }

    /// Queues a `MovePosition2D` kinematic sweep / teleport command.
    pub fn p2d_move_position(&mut self, entity_bits: u64, position: [f32; 2]) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(position) {
            self.push_extension_command(Physics2DScriptCommand::MovePosition2D {
                entity_bits,
                position,
            });
        }
    }

    /// Queues a `MoveRotation2D` kinematic rotation / teleport command.
    pub fn p2d_move_rotation(&mut self, entity_bits: u64, angle_rad: f32) {
        if entity_from_bits(entity_bits).is_some() && angle_rad.is_finite() {
            self.push_extension_command(Physics2DScriptCommand::MoveRotation2D {
                entity_bits,
                angle_rad,
            });
        }
    }

    /// Queues an atomic `MovePose2D` position + angle command.
    pub fn p2d_move_pose(&mut self, entity_bits: u64, position: [f32; 2], angle_rad: f32) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(position) && angle_rad.is_finite()
        {
            self.push_extension_command(Physics2DScriptCommand::MovePose2D {
                entity_bits,
                position,
                angle_rad,
            });
        }
    }

    /// Queues a world-space continuous force `[fx, fy]` at center of mass.
    pub fn p2d_add_force(&mut self, entity_bits: u64, force: [f32; 2]) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(force) {
            self.push_extension_command(Physics2DScriptCommand::AddForce2D { entity_bits, force });
        }
    }

    /// Queues a world-space continuous force `[fx, fy]` applied at world point `[px, py]`.
    pub fn p2d_add_force_at_point(&mut self, entity_bits: u64, force: [f32; 2], point: [f32; 2]) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(force) && is_finite2(point) {
            self.push_extension_command(Physics2DScriptCommand::AddForceAtPoint2D {
                entity_bits,
                force,
                point,
            });
        }
    }

    /// Queues an instantaneous linear impulse `[ix, iy]` at center of mass.
    pub fn p2d_apply_impulse(&mut self, entity_bits: u64, impulse: [f32; 2]) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(impulse) {
            self.push_extension_command(Physics2DScriptCommand::ApplyImpulse2D {
                entity_bits,
                impulse,
            });
        }
    }

    /// Queues an instantaneous linear impulse `[ix, iy]` applied at world point `[px, py]`.
    pub fn p2d_apply_impulse_at_point(
        &mut self,
        entity_bits: u64,
        impulse: [f32; 2],
        point: [f32; 2],
    ) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(impulse) && is_finite2(point) {
            self.push_extension_command(Physics2DScriptCommand::ApplyImpulseAtPoint2D {
                entity_bits,
                impulse,
                point,
            });
        }
    }

    /// Queues a planar torque around Z.
    pub fn p2d_add_torque(&mut self, entity_bits: u64, torque: f32) {
        if entity_from_bits(entity_bits).is_some() && torque.is_finite() {
            self.push_extension_command(Physics2DScriptCommand::AddTorque2D {
                entity_bits,
                torque,
            });
        }
    }

    /// Queues an instantaneous angular impulse around Z.
    pub fn p2d_apply_angular_impulse(&mut self, entity_bits: u64, impulse: f32) {
        if entity_from_bits(entity_bits).is_some() && impulse.is_finite() {
            self.push_extension_command(Physics2DScriptCommand::ApplyAngularImpulse2D {
                entity_bits,
                impulse,
            });
        }
    }

    /// Queues a `Joint2D::Target` world target anchor update and wakes the body (`slot_token = 0`).
    pub fn p2d_set_target_joint(&mut self, entity_bits: u64, target: [f32; 2]) {
        self.p2d_set_target_joint_slot(entity_bits, 0, target);
    }

    /// Queues a `Joint2D::Target` update on an authored (`slot_token = 0`) or dynamic slot (`> 0`).
    pub fn p2d_set_target_joint_slot(
        &mut self,
        entity_bits: u64,
        slot_token: u64,
        target: [f32; 2],
    ) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(target) {
            self.push_extension_command(Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits,
                slot_token,
                target,
            });
        }
    }

    /// Queues `Collider2D.enabled` runtime toggle while preserving dynamic body mass.
    pub fn p2d_set_collider_enabled(&mut self, entity_bits: u64, enabled: bool) {
        if entity_from_bits(entity_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::SetColliderEnabled2D {
                entity_bits,
                enabled,
            });
        }
    }

    /// Reads effective `Collider2D.enabled` honoring intra-tick write-through `shadow`.
    #[must_use]
    pub fn p2d_get_collider_enabled(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<bool> {
        entity_from_bits(entity_bits)?;
        resolve_collider_enabled(entity_bits, self.extension::<Physics2DReadCache>(), shadow)
    }

    /// Queues resizing a parametric `Collider2D.shape` (`Cuboid`, `Circle`, `Capsule`) to full `[width, height]`.
    pub fn p2d_set_collider_size(&mut self, entity_bits: u64, size: [f32; 2]) -> bool {
        if entity_from_bits(entity_bits).is_none()
            || !is_finite2(size)
            || size[0] < ae_plugin_api::MIN_COLLIDER_EXTENT_2D
            || size[1] < ae_plugin_api::MIN_COLLIDER_EXTENT_2D
        {
            return false;
        }
        if let Some(cache) = self.extension::<Physics2DReadCache>()
            && !cache
                .collider(entity_bits)
                .is_some_and(|c| c.size.is_some())
        {
            return false;
        }
        self.push_extension_command(Physics2DScriptCommand::SetColliderSize2D {
            entity_bits,
            size,
        });
        true
    }

    /// Reads effective parametric collider full `[width, height]` extents honoring `shadow`.
    #[must_use]
    pub fn p2d_get_collider_size(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<[f32; 2]> {
        entity_from_bits(entity_bits)?;
        resolve_collider_size(entity_bits, self.extension::<Physics2DReadCache>(), shadow)
    }

    /// Queues updating `Collider2D.offset` `[x, y]` for `entity_bits`.
    pub fn p2d_set_collider_offset(&mut self, entity_bits: u64, offset: [f32; 2]) -> bool {
        if entity_from_bits(entity_bits).is_none() || !is_finite2(offset) {
            return false;
        }
        if let Some(cache) = self.extension::<Physics2DReadCache>()
            && cache.collider(entity_bits).is_none()
        {
            return false;
        }
        self.push_extension_command(Physics2DScriptCommand::SetColliderOffset2D {
            entity_bits,
            offset,
        });
        true
    }

    /// Reads effective `Collider2D.offset` `[x, y]` honoring `shadow`.
    #[must_use]
    pub fn p2d_get_collider_offset(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<[f32; 2]> {
        entity_from_bits(entity_bits)?;
        resolve_collider_offset(entity_bits, self.extension::<Physics2DReadCache>(), shadow)
    }

    /// Queues updating `RigidBody2D.gravity_scale` on `entity_bits` when finite.
    pub fn p2d_set_gravity_scale(&mut self, entity_bits: u64, gravity_scale: f32) -> bool {
        if entity_from_bits(entity_bits).is_none() || !gravity_scale.is_finite() {
            return false;
        }
        if let Some(cache) = self.extension::<Physics2DReadCache>()
            && !cache
                .snapshot(entity_bits)
                .is_some_and(|b| b.has_rigid_body)
        {
            return false;
        }
        self.push_extension_command(Physics2DScriptCommand::SetGravityScale2D {
            entity_bits,
            gravity_scale,
        });
        true
    }

    /// Reads effective `RigidBody2D.gravity_scale` honoring intra-tick `shadow`.
    #[must_use]
    pub fn p2d_get_gravity_scale(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<f32> {
        entity_from_bits(entity_bits)?;
        resolve_gravity_scale(entity_bits, self.extension::<Physics2DReadCache>(), shadow)
    }

    /// Allocates a collision-free deterministic 60-bit `slot_token` and queues `AttachDynamicJoint2D`.
    ///
    /// Returns `0` when validation fails (`owner == target`, RB missing, or slot exhaustion).
    pub fn p2d_attach_dynamic_joint(
        &mut self,
        owner_bits: u64,
        target_bits: u64,
        spec: DynamicJointScriptSpec2D,
        shadow: &mut Physics2DWriteShadow,
    ) -> u64 {
        let token = allocate_dynamic_joint_token(
            owner_bits,
            target_bits,
            self.read.self_lane_idx,
            self.extension::<Physics2DReadCache>(),
            shadow,
        );
        if token == 0 {
            return 0;
        }
        let cmd = Physics2DScriptCommand::AttachDynamicJoint2D {
            owner_bits,
            target_bits,
            slot_token: token,
            spec,
        };
        shadow.record_command(&cmd);
        self.push_extension_command(cmd);
        token
    }

    /// Queues `DetachDynamicJoint2D` and updates `shadow` so same-tick `is_joint_alive` returns `false`.
    pub fn p2d_detach_dynamic_joint(
        &mut self,
        owner_bits: u64,
        slot_token: u64,
        shadow: Option<&mut Physics2DWriteShadow>,
    ) {
        if entity_from_bits(owner_bits).is_some() && slot_token != 0 {
            let cmd = Physics2DScriptCommand::DetachDynamicJoint2D {
                owner_bits,
                slot_token,
            };
            if let Some(sh) = shadow {
                sh.record_command(&cmd);
            }
            self.push_extension_command(cmd);
        }
    }

    /// Returns `true` when dynamic joint `(owner_bits, slot_token)` is alive honoring `shadow`.
    #[must_use]
    pub fn p2d_is_joint_alive(
        &self,
        owner_bits: u64,
        slot_token: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> bool {
        if entity_from_bits(owner_bits).is_none() || slot_token == 0 {
            return false;
        }
        resolve_joint_alive(
            owner_bits,
            slot_token,
            self.extension::<Physics2DReadCache>(),
            shadow,
        )
    }

    /// Queues motor drive updates for authored (`slot_token = 0`) or dynamic (`slot_token > 0`) joints.
    pub fn p2d_set_joint_motor(
        &mut self,
        owner_bits: u64,
        slot_token: u64,
        enabled: bool,
        speed: f32,
        max_force_or_torque: f32,
    ) {
        if entity_from_bits(owner_bits).is_some()
            && speed.is_finite()
            && max_force_or_torque.is_finite()
            && max_force_or_torque >= 0.0
        {
            self.push_extension_command(Physics2DScriptCommand::SetJointMotor2D {
                owner_bits,
                slot_token,
                enabled,
                speed,
                max_force_or_torque,
            });
        }
    }

    /// Queues persistent collision filtering between `entity_a_bits` and `entity_b_bits`.
    pub fn p2d_ignore_collision(&mut self, entity_a_bits: u64, entity_b_bits: u64, ignore: bool) {
        if entity_from_bits(entity_a_bits).is_some() && entity_from_bits(entity_b_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::IgnoreCollision2D {
                entity_a_bits,
                entity_b_bits,
                ignore,
            });
        }
    }

    /// Queues a timed pass-through window against `PlatformOneWay` surfaces.
    pub fn p2d_set_drop_through(&mut self, entity_bits: u64, duration_secs: f32) {
        if entity_from_bits(entity_bits).is_some() && duration_secs.is_finite() {
            self.push_extension_command(Physics2DScriptCommand::SetDropThrough2D {
                entity_bits,
                duration_secs,
            });
        }
    }

    /// Queues explicit joint removal/rupture for `entity_bits`.
    pub fn p2d_break_joint(&mut self, entity_bits: u64) {
        if entity_from_bits(entity_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::BreakJoint2D { entity_bits });
        }
    }

    /// Queues immediate sleep (`vel = 0`) on `entity_bits`.
    pub fn p2d_sleep(&mut self, entity_bits: u64) {
        if entity_from_bits(entity_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::Sleep2D { entity_bits });
        }
    }

    /// Queues immediate wake-up on `entity_bits`.
    pub fn p2d_wake_up(&mut self, entity_bits: u64) {
        if entity_from_bits(entity_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::WakeUp2D { entity_bits });
        }
    }

    /// Queues toggling `RigidBody2D::simulated` on `entity_bits`.
    pub fn p2d_set_simulated(&mut self, entity_bits: u64, simulated: bool) {
        if entity_from_bits(entity_bits).is_some() {
            self.push_extension_command(Physics2DScriptCommand::SetSimulated2D {
                entity_bits,
                simulated,
            });
        }
    }

    /// Queues a kinematic 2D character controller sweep `[dx, dy]`.
    pub fn p2d_move_character(&mut self, entity_bits: u64, desired: [f32; 2]) {
        if entity_from_bits(entity_bits).is_some() && is_finite2(desired) {
            self.push_extension_command(Physics2DScriptCommand::MoveCharacter2D {
                entity_bits,
                desired,
            });
        }
    }

    /// Queues an explicit manual step (`PhysicsSimulationMode2D::ScriptManual`).
    pub fn p2d_step_manual(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            self.push_extension_command(Physics2DScriptCommand::StepManual2D { dt });
        }
    }

    /// Resolves effective body snapshot combining [`Physics2DReadCache`] and optional local `shadow`.
    #[must_use]
    pub fn p2d_snapshot(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<Physics2DBodySnapshot> {
        entity_from_bits(entity_bits)?;
        resolve_body_snapshot(entity_bits, self.extension::<Physics2DReadCache>(), shadow)
    }

    /// Returns effective 2D position `[x, y]` honoring intra-frame write-through shadow.
    #[must_use]
    pub fn p2d_get_position(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<[f32; 2]> {
        self.p2d_snapshot(entity_bits, shadow).map(|s| s.position)
    }

    /// Returns effective planar angle in radians honoring intra-frame write-through shadow.
    #[must_use]
    pub fn p2d_get_rotation(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<f32> {
        self.p2d_snapshot(entity_bits, shadow).map(|s| s.angle_rad)
    }

    /// Returns effective linear velocity `[vx, vy]` honoring intra-frame write-through shadow.
    #[must_use]
    pub fn p2d_get_velocity(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<[f32; 2]> {
        self.p2d_snapshot(entity_bits, shadow)
            .map(|s| s.linear_velocity)
    }

    /// Returns effective angular velocity in rad/s honoring intra-frame write-through shadow.
    #[must_use]
    pub fn p2d_get_angular_velocity(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<f32> {
        self.p2d_snapshot(entity_bits, shadow)
            .map(|s| s.angular_velocity)
    }

    /// Returns effective sleep state (`true` if sleeping) honoring write-through shadow.
    #[must_use]
    pub fn p2d_is_sleeping(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<bool> {
        self.p2d_snapshot(entity_bits, shadow)
            .map(|s| s.is_sleeping)
    }

    /// Returns KCC grounded predicate for `entity_bits`.
    #[must_use]
    pub fn p2d_is_grounded(&self, entity_bits: u64) -> Option<bool> {
        self.p2d_snapshot(entity_bits, None).map(|s| s.is_grounded)
    }

    /// Returns KCC `time_since_grounded` coyote timer in seconds.
    #[must_use]
    pub fn p2d_time_since_grounded(&self, entity_bits: u64) -> Option<f32> {
        self.p2d_snapshot(entity_bits, None)
            .map(|s| s.time_since_grounded)
    }

    /// Returns effective `Joint2D::Target` world target coordinate honoring write-through shadow.
    #[must_use]
    pub fn p2d_get_target_joint(
        &self,
        entity_bits: u64,
        shadow: Option<&Physics2DWriteShadow>,
    ) -> Option<[f32; 2]> {
        self.p2d_snapshot(entity_bits, shadow)
            .and_then(|s| s.target_joint_anchor)
    }

    /// Returns latest solved `Joint2D` reaction force `[fx, fy]` and torque for `entity_bits`.
    #[must_use]
    pub fn p2d_get_joint_reaction(&self, entity_bits: u64) -> Option<([f32; 2], f32)> {
        self.p2d_snapshot(entity_bits, None)
            .map(|s| (s.reaction_force, s.reaction_torque))
    }

    /// Performs a synchronous 2D raycast against the active spatial backend.
    #[must_use]
    pub fn p2d_raycast(
        &self,
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .raycast_2d(origin, direction, max_distance, filter)
    }

    /// Performs a synchronous 2D linecast between `start` and `end`.
    #[must_use]
    pub fn p2d_linecast(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .linecast_2d(start, end, filter)
    }

    /// Performs a synchronous 2D circle sweep.
    #[must_use]
    pub fn p2d_circle_cast(
        &self,
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .circle_cast_2d(origin, radius, direction, max_distance, filter)
    }

    /// Performs a synchronous 2D oriented box sweep.
    #[must_use]
    pub fn p2d_box_cast(
        &self,
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .box_cast_2d(
                origin,
                half_extents,
                angle_rad,
                direction,
                max_distance,
                filter,
            )
    }

    /// Queries all 2D colliders overlapping world `point`.
    #[must_use]
    pub fn p2d_overlap_point(
        &self,
        point: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.extension::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .map(|b| b.overlap_point_2d(point, filter))
            .unwrap_or_default()
    }

    /// Queries all 2D colliders overlapping a circle `(center, radius)`.
    #[must_use]
    pub fn p2d_overlap_circle(
        &self,
        center: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.extension::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .map(|b| b.overlap_circle_2d(center, radius, filter))
            .unwrap_or_default()
    }

    /// Queries all 2D colliders overlapping an oriented box `(center, half_extents, angle_rad)`.
    #[must_use]
    pub fn p2d_overlap_box(
        &self,
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.extension::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .map(|b| b.overlap_box_2d(center, half_extents, angle_rad, filter))
            .unwrap_or_default()
    }

    /// Queries all 2D colliders overlapping capsule `(p0, p1, radius)`.
    #[must_use]
    pub fn p2d_overlap_capsule(
        &self,
        p0: [f32; 2],
        p1: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.extension::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .map(|b| b.overlap_capsule_2d(p0, p1, radius, filter))
            .unwrap_or_default()
    }

    /// Projects `point` onto `entity_bits`'s collider surface/interior.
    #[must_use]
    pub fn p2d_closest_point(&self, entity_bits: u64, point: [f32; 2]) -> Option<[f32; 2]> {
        entity_from_bits(entity_bits)?;
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .closest_point_2d(entity_bits, point)
    }

    /// Computes closest surface distance between two 2D colliders.
    #[must_use]
    pub fn p2d_distance(&self, entity_a_bits: u64, entity_b_bits: u64) -> Option<f32> {
        entity_from_bits(entity_a_bits)?;
        entity_from_bits(entity_b_bits)?;
        self.extension::<Physics2DReadCache>()?
            .query_backend()?
            .distance_2d(entity_a_bits, entity_b_bits)
    }

    /// Returns `true` when two 2D colliders currently share an active contact or sensor overlap.
    #[must_use]
    pub fn p2d_is_touching(&self, entity_a_bits: u64, entity_b_bits: u64) -> bool {
        if entity_from_bits(entity_a_bits).is_none() || entity_from_bits(entity_b_bits).is_none() {
            return false;
        }
        self.extension::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .is_some_and(|b| b.is_touching_2d(entity_a_bits, entity_b_bits))
    }
}
