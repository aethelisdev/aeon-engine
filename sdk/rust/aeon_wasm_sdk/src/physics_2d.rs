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

/// Updates an active `Joint2D::Target` world target coordinate and wakes the body.
pub fn set_target_joint_2d(entity: impl Into<Entity>, x: f32, y: f32) {
    ffi::ae_p2d_set_target_joint(entity.into().to_bits(), x, y);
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
    /// When `true`, sensor trigger colliders are ignored by the query.
    pub exclude_sensors: bool,
}

impl Default for Physics2DFilter {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            exclude: None,
            exclude_sensors: false,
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
        i32::from(filter.exclude_sensors),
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
        i32::from(filter.exclude_sensors),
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
            exclude_sensors: i32::from(filter.exclude_sensors),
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
            exclude_sensors: i32::from(filter.exclude_sensors),
        },
        &mut hit,
    )
    .then_some(hit)
}

/// Returns up to 128 collider entities overlapping world `point`.
#[must_use]
pub fn overlap_point_2d(point: [f32; 2], filter: Physics2DFilter) -> Vec<Entity> {
    let mut raw = [0u64; 128];
    let n = ffi::p2d_overlap_point_raw(
        point,
        filter.layer_mask,
        i32::from(filter.exclude_sensors),
        raw.as_mut_ptr(),
        raw.len() as i32,
    );
    collect_entities(&raw, n)
}

/// Returns up to 128 collider entities overlapping circle `(center, radius)`.
#[must_use]
pub fn overlap_circle_2d(center: [f32; 2], radius: f32, filter: Physics2DFilter) -> Vec<Entity> {
    let mut raw = [0u64; 128];
    let n = ffi::p2d_overlap_circle_raw(
        center,
        radius,
        filter.layer_mask,
        i32::from(filter.exclude_sensors),
        raw.as_mut_ptr(),
        raw.len() as i32,
    );
    collect_entities(&raw, n)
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
