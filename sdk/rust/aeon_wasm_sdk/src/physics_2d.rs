// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for 2D rigid-body kinematics, forces/impulses, joints, sleep
//! control, write-through state reads, and 2D spatial queries.

use crate::ffi::{self, RaycastHit2D};
use crate::world::Entity;
use alloc::vec::Vec;

/// Sets linear velocity `[vx, vy]` and angular velocity around Z (`angular_rad_per_sec`).
pub fn set_velocity_2d(entity: impl Into<Entity>, vx: f32, vy: f32, angular_rad_per_sec: f32) {
    ffi::ae_p2d_set_velocity(entity.into().to_bits(), vx, vy, angular_rad_per_sec);
}

/// Moves a kinematic 2D body cleanly via sweep or teleports a dynamic/fixed body to `[x, y]`.
pub fn move_position_2d(entity: impl Into<Entity>, x: f32, y: f32) {
    ffi::ae_p2d_move_position(entity.into().to_bits(), x, y);
}

/// Rotates a kinematic 2D body or teleports a dynamic/fixed body to `angle_rad`.
pub fn move_rotation_2d(entity: impl Into<Entity>, angle_rad: f32) {
    ffi::ae_p2d_move_rotation(entity.into().to_bits(), angle_rad);
}

/// Atomically moves and rotates a 2D body to `(x, y, angle_rad)`.
pub fn move_pose_2d(entity: impl Into<Entity>, x: f32, y: f32, angle_rad: f32) {
    ffi::ae_p2d_move_pose(entity.into().to_bits(), x, y, angle_rad);
}

/// Accumulates continuous world-space force `[fx, fy]` at center of mass.
pub fn add_force_2d(entity: impl Into<Entity>, fx: f32, fy: f32) {
    ffi::ae_p2d_add_force(entity.into().to_bits(), fx, fy);
}

/// Accumulates continuous world-space force `[fx, fy]` applied at world coordinate `[px, py]`.
pub fn add_force_at_point_2d(entity: impl Into<Entity>, fx: f32, fy: f32, px: f32, py: f32) {
    ffi::ae_p2d_add_force_at_point(entity.into().to_bits(), fx, fy, px, py);
}

/// Applies an instantaneous linear impulse `[ix, iy]` at center of mass.
pub fn apply_impulse_2d(entity: impl Into<Entity>, ix: f32, iy: f32) {
    ffi::ae_p2d_apply_impulse(entity.into().to_bits(), ix, iy);
}

/// Applies an instantaneous linear impulse `[ix, iy]` at world coordinate `[px, py]`.
pub fn apply_impulse_at_point_2d(entity: impl Into<Entity>, ix: f32, iy: f32, px: f32, py: f32) {
    ffi::ae_p2d_apply_impulse_at_point(entity.into().to_bits(), ix, iy, px, py);
}

/// Accumulates continuous planar torque around Z.
pub fn add_torque_2d(entity: impl Into<Entity>, torque: f32) {
    ffi::ae_p2d_add_torque(entity.into().to_bits(), torque);
}

/// Applies instantaneous angular impulse around Z.
pub fn apply_angular_impulse_2d(entity: impl Into<Entity>, impulse: f32) {
    ffi::ae_p2d_apply_angular_impulse(entity.into().to_bits(), impulse);
}

/// Query sensor filter: exclude trigger sensors and hit solid colliders only (`0`).
pub const QUERY_SOLIDS_ONLY: u8 = 0;
/// Query sensor filter: hit both solid colliders and trigger sensors (`1`).
pub const QUERY_ALL: u8 = 1;
/// Query sensor filter: hit trigger sensors only (`2`).
pub const QUERY_SENSORS_ONLY: u8 = 2;

/// Exact C-ABI serialized byte length of [`JointAttachDescV1`].
pub const WASM_JOINT_DESC_V1_BYTES: usize = 100;
/// Joint kind discriminant for `Fixed` welds (`0`).
pub const WASM_JOINT_KIND_FIXED: u32 = 0;
/// Joint kind discriminant for `Revolute` hinges (`1`).
pub const WASM_JOINT_KIND_REVOLUTE: u32 = 1;
/// Joint kind discriminant for `Distance` constraints/ropes (`2`).
pub const WASM_JOINT_KIND_DISTANCE: u32 = 2;
/// Joint kind discriminant for damped `Spring` constraints (`3`).
pub const WASM_JOINT_KIND_SPRING: u32 = 3;
/// Joint kind discriminant for world-anchored `Target` servos (`4`).
pub const WASM_JOINT_KIND_TARGET: u32 = 4;

/// Flag indicating `local_anchor_b` is explicitly specified (`1 << 0`).
pub const WASM_JOINT_FLAG_LOCAL_ANCHOR_B: u32 = 1 << 0;
/// Flag indicating `break_force` is specified and positive finite (`1 << 1`).
pub const WASM_JOINT_FLAG_BREAK_FORCE: u32 = 1 << 1;
/// Flag indicating `break_torque` is specified and positive finite (`1 << 2`).
pub const WASM_JOINT_FLAG_BREAK_TORQUE: u32 = 1 << 2;
/// Flag indicating angular limits are active (`1 << 3`).
pub const WASM_JOINT_FLAG_LIMITS: u32 = 1 << 3;
/// Flag indicating motor drive is active (`1 << 4`).
pub const WASM_JOINT_FLAG_MOTOR: u32 = 1 << 4;
/// Flag indicating explicit `[min_distance, max_distance]` bounds (`1 << 5`).
pub const WASM_JOINT_FLAG_DISTANCE_BOUNDS: u32 = 1 << 5;
/// Flag indicating explicit spring parameters (`1 << 6`).
pub const WASM_JOINT_FLAG_SPRING: u32 = 1 << 6;
/// Flag indicating explicit `target_point` + `max_force` (`1 << 7`).
pub const WASM_JOINT_FLAG_TARGET_POINT: u32 = 1 << 7;

/// Safe builder for the 100-byte versioned runtime 2D joint descriptor (`WasmJointAttachDescV1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointAttachDescV1 {
    /// Joint kind discriminant (`WASM_JOINT_KIND_*`).
    pub kind: u32,
    /// Optional feature flags bitmask (`WASM_JOINT_FLAG_*`).
    pub flags: u32,
    /// Automatically computes connected anchor from current body poses when `true`.
    pub auto_anchor: bool,
    /// Allows contacts between connected bodies while attached.
    pub collide_connected: bool,
    /// Enables angular rotation limits (`Revolute`).
    pub enable_limits: bool,
    /// Enables motor drive (`Revolute`).
    pub enable_motor: bool,
    /// Anchor relative to owner body origin.
    pub local_anchor_a: [f32; 2],
    /// Anchor relative to connected body (used when `WASM_JOINT_FLAG_LOCAL_ANCHOR_B` is set).
    pub local_anchor_b: [f32; 2],
    /// World target point (`Target`).
    pub target_point: [f32; 2],
    /// Optional force rupture limit (`WASM_JOINT_FLAG_BREAK_FORCE`, `> 0.0`).
    pub break_force: f32,
    /// Optional torque rupture limit (`WASM_JOINT_FLAG_BREAK_TORQUE`, `> 0.0`).
    pub break_torque: f32,
    /// Lower angular limit in radians (`Revolute`).
    pub lower_rad: f32,
    /// Upper angular limit in radians (`Revolute`).
    pub upper_rad: f32,
    /// Target angular motor speed in rad/s (`Revolute`).
    pub motor_speed: f32,
    /// Maximum motor torque/force (`>= 0.0`).
    pub max_motor_torque: f32,
    /// Minimum distance (`Distance`).
    pub min_distance: f32,
    /// Maximum distance (`Distance`).
    pub max_distance: f32,
    /// Natural frequency in Hz (`Spring` / `Target`).
    pub frequency: f32,
    /// Damping ratio (`Spring` / `Target`).
    pub damping_ratio: f32,
    /// Spring rest length (`Spring`).
    pub rest_length: f32,
    /// Maximum servo force (`Target`).
    pub max_force: f32,
}

impl JointAttachDescV1 {
    /// Creates a `Fixed` weld joint descriptor with default `auto_anchor = true`.
    #[must_use]
    pub const fn fixed() -> Self {
        Self {
            kind: WASM_JOINT_KIND_FIXED,
            flags: 0,
            auto_anchor: true,
            collide_connected: false,
            enable_limits: false,
            enable_motor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            target_point: [0.0, 0.0],
            break_force: 0.0,
            break_torque: 0.0,
            lower_rad: 0.0,
            upper_rad: 0.0,
            motor_speed: 0.0,
            max_motor_torque: 0.0,
            min_distance: 0.0,
            max_distance: 0.0,
            frequency: 4.0,
            damping_ratio: 0.5,
            rest_length: 0.0,
            max_force: 100.0,
        }
    }

    /// Creates a `Revolute` hinge joint descriptor with default `auto_anchor = true`.
    #[must_use]
    pub const fn revolute() -> Self {
        let mut d = Self::fixed();
        d.kind = WASM_JOINT_KIND_REVOLUTE;
        d
    }

    /// Creates a `Distance` constraint descriptor with `[min_distance, max_distance]`.
    #[must_use]
    pub const fn distance(min_distance: f32, max_distance: f32) -> Self {
        let mut d = Self::fixed();
        d.kind = WASM_JOINT_KIND_DISTANCE;
        d.flags = WASM_JOINT_FLAG_DISTANCE_BOUNDS;
        d.min_distance = min_distance;
        d.max_distance = max_distance;
        d
    }

    /// Creates a damped `Spring` descriptor.
    #[must_use]
    pub const fn spring(rest_length: f32, frequency: f32, damping_ratio: f32) -> Self {
        let mut d = Self::fixed();
        d.kind = WASM_JOINT_KIND_SPRING;
        d.flags = WASM_JOINT_FLAG_SPRING;
        d.rest_length = rest_length;
        d.frequency = frequency;
        d.damping_ratio = damping_ratio;
        d
    }

    /// Creates a world-anchored `Target` servo descriptor.
    #[must_use]
    pub const fn target(
        target_point: [f32; 2],
        max_force: f32,
        frequency: f32,
        damping_ratio: f32,
    ) -> Self {
        let mut d = Self::fixed();
        d.kind = WASM_JOINT_KIND_TARGET;
        d.flags = WASM_JOINT_FLAG_TARGET_POINT;
        d.target_point = target_point;
        d.max_force = max_force;
        d.frequency = frequency;
        d.damping_ratio = damping_ratio;
        d
    }

    /// Encodes the descriptor into the exact 100-byte little-endian C-ABI wire payload.
    #[must_use]
    pub fn encode_le_bytes(&self) -> [u8; WASM_JOINT_DESC_V1_BYTES] {
        let mut out = [0u8; WASM_JOINT_DESC_V1_BYTES];
        write_u32_le(&mut out, 0, 1);
        write_u32_le(&mut out, 4, self.kind);
        write_u32_le(&mut out, 8, self.flags);
        write_u32_le(&mut out, 12, u32::from(self.auto_anchor));
        write_u32_le(&mut out, 16, u32::from(self.collide_connected));
        write_u32_le(&mut out, 20, u32::from(self.enable_limits));
        write_u32_le(&mut out, 24, u32::from(self.enable_motor));
        write_f32_le(&mut out, 28, self.local_anchor_a[0]);
        write_f32_le(&mut out, 32, self.local_anchor_a[1]);
        write_f32_le(&mut out, 36, self.local_anchor_b[0]);
        write_f32_le(&mut out, 40, self.local_anchor_b[1]);
        write_f32_le(&mut out, 44, self.target_point[0]);
        write_f32_le(&mut out, 48, self.target_point[1]);
        write_f32_le(&mut out, 52, self.break_force);
        write_f32_le(&mut out, 56, self.break_torque);
        write_f32_le(&mut out, 60, self.lower_rad);
        write_f32_le(&mut out, 64, self.upper_rad);
        write_f32_le(&mut out, 68, self.motor_speed);
        write_f32_le(&mut out, 72, self.max_motor_torque);
        write_f32_le(&mut out, 76, self.min_distance);
        write_f32_le(&mut out, 80, self.max_distance);
        write_f32_le(&mut out, 84, self.frequency);
        write_f32_le(&mut out, 88, self.damping_ratio);
        write_f32_le(&mut out, 92, self.rest_length);
        write_f32_le(&mut out, 96, self.max_force);
        out
    }
}

fn write_u32_le(buf: &mut [u8], offset: usize, val: u32) {
    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_f32_le(buf: &mut [u8], offset: usize, val: f32) {
    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
}

/// Updates an active `Joint2D::Target` world target coordinate and wakes the body.
pub fn set_target_joint_2d(entity: impl Into<Entity>, x: f32, y: f32) {
    ffi::ae_p2d_set_target_joint(entity.into().to_bits(), x, y);
}

/// Updates a runtime dynamic `Target` joint slot `(entity, slot_token)` world coordinate.
pub fn set_target_joint_slot_2d(entity: impl Into<Entity>, slot_token: u64, x: f32, y: f32) {
    ffi::ae_p2d_set_target_joint_slot(entity.into().to_bits(), slot_token, x, y);
}

/// Enables or disables `Collider2D.enabled` at runtime (honoring write-through shadow).
pub fn set_collider_2d_enabled(entity: impl Into<Entity>, enabled: bool) {
    ffi::ae_p2d_set_collider_enabled(entity.into().to_bits(), i32::from(enabled));
}

/// Reads `Collider2D.enabled` (`None` when entity has no tracked `Collider2D`).
#[must_use]
pub fn get_collider_2d_enabled(entity: impl Into<Entity>) -> Option<bool> {
    match ffi::ae_p2d_get_collider_enabled(entity.into().to_bits()) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Attaches a runtime dynamic 2D joint between `owner` and `target` (`None` = world sentinel),
/// returning a non-zero deterministic `slot_token` or `0` on rejection.
#[must_use]
pub fn attach_joint_2d(
    owner: impl Into<Entity>,
    target: Option<Entity>,
    desc: &JointAttachDescV1,
) -> u64 {
    let bytes = desc.encode_le_bytes();
    ffi::p2d_attach_joint_raw(
        owner.into().to_bits(),
        target.map_or(0, Entity::to_bits),
        &bytes,
    )
}

/// Detaches a runtime dynamic joint `(owner, slot_token)` and wakes both connected bodies.
pub fn detach_joint_2d(owner: impl Into<Entity>, slot_token: u64) {
    ffi::ae_p2d_detach_joint(owner.into().to_bits(), slot_token);
}

/// Returns `true` while runtime dynamic joint `(owner, slot_token)` remains attached/unbroken.
#[must_use]
pub fn is_joint_2d_alive(owner: impl Into<Entity>, slot_token: u64) -> bool {
    ffi::ae_p2d_is_joint_alive(owner.into().to_bits(), slot_token) == 1
}

/// Updates motor enable/speed/max-torque on authored (`slot_token = 0`) or dynamic joint.
pub fn set_joint_motor_2d(
    owner: impl Into<Entity>,
    slot_token: u64,
    enabled: bool,
    speed: f32,
    max_force_or_torque: f32,
) {
    ffi::ae_p2d_set_joint_motor(
        owner.into().to_bits(),
        slot_token,
        i32::from(enabled),
        speed,
        max_force_or_torque,
    );
}

/// Enables or disables persistent collision filtering between `entity_a` and `entity_b`.
pub fn ignore_collision_2d(entity_a: impl Into<Entity>, entity_b: impl Into<Entity>, ignore: bool) {
    ffi::ae_p2d_ignore_collision(
        entity_a.into().to_bits(),
        entity_b.into().to_bits(),
        i32::from(ignore),
    );
}

/// Sets or clears a pass-through duration window against `PlatformOneWay` surfaces.
pub fn set_drop_through_2d(entity: impl Into<Entity>, duration_secs: f32) {
    ffi::ae_p2d_set_drop_through(entity.into().to_bits(), duration_secs);
}

/// Explicitly detaches/breaks the active joint owned by `entity`.
pub fn break_joint_2d(entity: impl Into<Entity>) {
    ffi::ae_p2d_break_joint(entity.into().to_bits());
}

/// Forces `entity` into rigid-body sleep immediately (`vel = 0`).
pub fn sleep_2d(entity: impl Into<Entity>) {
    ffi::ae_p2d_sleep(entity.into().to_bits());
}

/// Strongly wakes `entity` from rigid-body sleep immediately.
pub fn wake_up_2d(entity: impl Into<Entity>) {
    ffi::ae_p2d_wake_up(entity.into().to_bits());
}

/// Toggles `RigidBody2D::simulated` participation on `entity`.
pub fn set_simulated_2d(entity: impl Into<Entity>, simulated: bool) {
    ffi::ae_p2d_set_simulated(entity.into().to_bits(), i32::from(simulated));
}

/// Sweeps a kinematic 2D character controller by `[dx, dy]`.
pub fn move_character_2d(entity: impl Into<Entity>, dx: f32, dy: f32) {
    ffi::ae_p2d_move_character(entity.into().to_bits(), dx, dy);
}

/// Advances the main 2D physics world manually (`PhysicsSimulationMode2D::ScriptManual`).
pub fn physics_2d_step(dt: f32) {
    ffi::ae_p2d_step_manual(dt);
}

/// Reads effective `[x, y]` position honoring same-frame write-through shadow.
#[must_use]
pub fn get_position_2d(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_get_position_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Reads effective planar Z rotation angle in radians honoring same-frame write-through shadow.
#[must_use]
pub fn get_rotation_2d(entity: impl Into<Entity>) -> Option<f32> {
    let mut out = 0.0f32;
    ffi::p2d_get_rotation_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Reads effective linear velocity `[vx, vy]` honoring same-frame write-through shadow.
#[must_use]
pub fn get_velocity_2d(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_get_velocity_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Reads effective angular velocity around Z in rad/s.
#[must_use]
pub fn get_angular_velocity_2d(entity: impl Into<Entity>) -> Option<f32> {
    let mut out = 0.0f32;
    ffi::p2d_get_angular_velocity_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Returns `Some(true/false)` sleep state (`None` if entity is not tracked in 2D physics).
#[must_use]
pub fn is_sleeping_2d(entity: impl Into<Entity>) -> Option<bool> {
    match ffi::ae_p2d_is_sleeping(entity.into().to_bits()) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Returns `true` when `entity`'s 2D character controller is grounded.
#[must_use]
pub fn is_grounded_2d(entity: impl Into<Entity>) -> bool {
    ffi::ae_p2d_is_grounded(entity.into().to_bits()) == 1
}

/// Returns KCC `time_since_grounded` coyote timer in seconds.
#[must_use]
pub fn time_since_grounded_2d(entity: impl Into<Entity>) -> f32 {
    ffi::ae_p2d_time_since_grounded(entity.into().to_bits())
}

/// Reads effective `Joint2D::Target` anchor coordinate `[x, y]` honoring write-through shadow.
#[must_use]
pub fn get_target_joint_2d(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_get_target_joint_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Reads solved `[fx, fy, torque]` joint reaction force and torque on `entity`.
#[must_use]
pub fn get_joint_reaction_2d(entity: impl Into<Entity>) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    ffi::p2d_get_joint_reaction_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Spatial query filter descriptor passed into 2D raycasts, sweeps, and overlaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Physics2DFilter {
    /// 32-bit layer bitmask matched against collider layers (`1 << layer`).
    pub layer_mask: u32,
    /// Optional entity excluded from hits.
    pub exclude: Option<Entity>,
    /// Sensor participation mode (`QUERY_SOLIDS_ONLY = 0`, `QUERY_ALL = 1`, `QUERY_SENSORS_ONLY = 2`).
    pub sensor_mode: u8,
}

impl Default for Physics2DFilter {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            exclude: None,
            sensor_mode: QUERY_ALL,
        }
    }
}

/// Casts a 2D ray against Rapier's authoritative `curr_isometry`.
#[must_use]
pub fn raycast_2d(
    origin: [f32; 2],
    direction: [f32; 2],
    max_dist: f32,
    filter: Physics2DFilter,
) -> Option<RaycastHit2D> {
    let mut hit = RaycastHit2D::default();
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    ffi::p2d_raycast_raw(
        origin,
        direction,
        max_dist,
        filter.layer_mask,
        ex,
        i32::from(filter.sensor_mode == QUERY_SOLIDS_ONLY),
        &mut hit,
    )
    .then_some(hit)
}

/// Casts a line segment between `start` and `end`.
#[must_use]
pub fn linecast_2d(
    start: [f32; 2],
    end: [f32; 2],
    filter: Physics2DFilter,
) -> Option<RaycastHit2D> {
    let mut hit = RaycastHit2D::default();
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    ffi::p2d_linecast_raw(
        start,
        end,
        filter.layer_mask,
        ex,
        i32::from(filter.sensor_mode == QUERY_SOLIDS_ONLY),
        &mut hit,
    )
    .then_some(hit)
}

/// Sweeps a circle of `radius` along `direction * max_dist`.
#[must_use]
pub fn circle_cast_2d(
    origin: [f32; 2],
    radius: f32,
    direction: [f32; 2],
    max_dist: f32,
    filter: Physics2DFilter,
) -> Option<RaycastHit2D> {
    let mut hit = RaycastHit2D::default();
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    ffi::p2d_circle_cast_raw(
        &ffi::SweepCast2DRawParams {
            origin,
            half_extents: [radius, radius],
            radius,
            angle_rad: 0.0,
            direction,
            max_dist,
            layer_mask: filter.layer_mask,
            exclude_entity: ex,
            exclude_sensors: i32::from(filter.sensor_mode == QUERY_SOLIDS_ONLY),
        },
        &mut hit,
    )
    .then_some(hit)
}

/// Sweeps an oriented box `(half_extents, angle_rad)` along `direction * max_dist`.
#[must_use]
pub fn box_cast_2d(
    origin: [f32; 2],
    half_extents: [f32; 2],
    angle_rad: f32,
    direction: [f32; 2],
    max_dist: f32,
    filter: Physics2DFilter,
) -> Option<RaycastHit2D> {
    let mut hit = RaycastHit2D::default();
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    ffi::p2d_box_cast_raw(
        &ffi::SweepCast2DRawParams {
            origin,
            half_extents,
            radius: 0.0,
            angle_rad,
            direction,
            max_dist,
            layer_mask: filter.layer_mask,
            exclude_entity: ex,
            exclude_sensors: i32::from(filter.sensor_mode == QUERY_SOLIDS_ONLY),
        },
        &mut hit,
    )
    .then_some(hit)
}

/// Returns all collider entities overlapping world `point` in deterministic order (`snprintf` retry).
#[must_use]
pub fn overlap_point_2d(point: [f32; 2], filter: Physics2DFilter) -> Vec<Entity> {
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    let mode = i32::from(filter.sensor_mode);
    collect_overlap_unbounded(|ptr, cap| {
        ffi::p2d_overlap_point_raw(point, filter.layer_mask, mode, ex, ptr, cap)
    })
}

/// Returns all collider entities overlapping circle `(center, radius)` in deterministic order.
#[must_use]
pub fn overlap_circle_2d(center: [f32; 2], radius: f32, filter: Physics2DFilter) -> Vec<Entity> {
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    let mode = i32::from(filter.sensor_mode);
    collect_overlap_unbounded(|ptr, cap| {
        ffi::p2d_overlap_circle_raw(center, radius, filter.layer_mask, mode, ex, ptr, cap)
    })
}

/// Returns all collider entities overlapping oriented box `(center, half_extents, angle_rad)`.
#[must_use]
pub fn overlap_box_2d(
    center: [f32; 2],
    half_extents: [f32; 2],
    angle_rad: f32,
    filter: Physics2DFilter,
) -> Vec<Entity> {
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    let mode = i32::from(filter.sensor_mode);
    collect_overlap_unbounded(|ptr, cap| {
        ffi::p2d_overlap_box_raw(
            center,
            half_extents,
            angle_rad,
            ffi::P2dOverlapTarget {
                layer_mask: filter.layer_mask,
                sensor_mode: mode,
                exclude_entity: ex,
                out_ptr: ptr,
                cap,
            },
        )
    })
}

/// Returns all collider entities overlapping capsule segment `([x0, y0]..[x1, y1], radius)`.
#[must_use]
pub fn overlap_capsule_2d(
    p0: [f32; 2],
    p1: [f32; 2],
    radius: f32,
    filter: Physics2DFilter,
) -> Vec<Entity> {
    let ex = filter.exclude.map_or(0, Entity::to_bits);
    let mode = i32::from(filter.sensor_mode);
    collect_overlap_unbounded(|ptr, cap| {
        ffi::p2d_overlap_capsule_raw(
            p0,
            p1,
            radius,
            ffi::P2dOverlapTarget {
                layer_mask: filter.layer_mask,
                sensor_mode: mode,
                exclude_entity: ex,
                out_ptr: ptr,
                cap,
            },
        )
    })
}

/// Projects `point` onto `entity`'s 2D collider surface/interior.
#[must_use]
pub fn closest_point_2d(entity: impl Into<Entity>, point: [f32; 2]) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_closest_point_raw(entity.into().to_bits(), point, &mut out).then_some(out)
}

/// Computes separation distance between two 2D colliders (`<= 0` when intersecting).
#[must_use]
pub fn distance_2d(entity_a: impl Into<Entity>, entity_b: impl Into<Entity>) -> Option<f32> {
    let mut dist = 0.0f32;
    ffi::p2d_distance_raw(
        entity_a.into().to_bits(),
        entity_b.into().to_bits(),
        &mut dist,
    )
    .then_some(dist)
}

/// Returns `true` when two 2D colliders share an active solid contact or sensor overlap.
#[must_use]
pub fn is_touching_2d(entity_a: impl Into<Entity>, entity_b: impl Into<Entity>) -> bool {
    ffi::ae_p2d_is_touching(entity_a.into().to_bits(), entity_b.into().to_bits()) == 1
}

/// Resizes a parametric 2D collider (`Cuboid`, `Circle`, `Capsule`) to full `[width, height]`.
pub fn set_collider_2d_size(entity: impl Into<Entity>, width: f32, height: f32) {
    ffi::ae_p2d_set_collider_size(entity.into().to_bits(), width, height);
}

/// Reads effective parametric 2D collider `[width, height]` extents honoring intra-tick writes.
#[must_use]
pub fn get_collider_2d_size(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_get_collider_size_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Updates `Collider2D.offset` `[x, y]` relative to entity transform.
pub fn set_collider_2d_offset(entity: impl Into<Entity>, x: f32, y: f32) {
    ffi::ae_p2d_set_collider_offset(entity.into().to_bits(), x, y);
}

/// Reads effective `Collider2D.offset` `[x, y]` honoring intra-tick writes.
#[must_use]
pub fn get_collider_2d_offset(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0f32; 2];
    ffi::p2d_get_collider_offset_raw(entity.into().to_bits(), &mut out).then_some(out)
}

/// Updates `RigidBody2D.gravity_scale` multiplier at runtime and wakes the body.
pub fn set_gravity_scale_2d(entity: impl Into<Entity>, gravity_scale: f32) {
    ffi::ae_p2d_set_gravity_scale(entity.into().to_bits(), gravity_scale);
}

/// Reads effective `RigidBody2D.gravity_scale` honoring intra-tick writes.
#[must_use]
pub fn get_gravity_scale_2d(entity: impl Into<Entity>) -> Option<f32> {
    let mut out = 0.0f32;
    ffi::p2d_get_gravity_scale_raw(entity.into().to_bits(), &mut out).then_some(out)
}

fn collect_overlap_unbounded<F>(mut query: F) -> Vec<Entity>
where
    F: FnMut(*mut u64, i32) -> i32,
{
    let mut stack_buf = [0u64; 64];
    let total = query(stack_buf.as_mut_ptr(), stack_buf.len() as i32);
    if total <= 0 {
        return Vec::new();
    }
    let total_usize = total as usize;
    if total_usize <= stack_buf.len() {
        return collect_entities(&stack_buf[..total_usize], total);
    }
    let mut heap_buf = alloc::vec![0u64; total_usize];
    let cap = i32::try_from(heap_buf.len()).unwrap_or(i32::MAX);
    let written = query(heap_buf.as_mut_ptr(), cap);
    collect_entities(&heap_buf, written)
}

fn collect_entities(raw: &[u64], written: i32) -> Vec<Entity> {
    let count = usize::try_from(written.max(0)).unwrap_or(0).min(raw.len());
    let mut out = Vec::with_capacity(count);
    for &bits in &raw[..count] {
        if bits != 0 {
            out.push(Entity::from_bits(bits));
        }
    }
    out
}
