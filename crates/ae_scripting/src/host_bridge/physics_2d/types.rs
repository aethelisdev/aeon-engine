// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-Rust POD read snapshots, spatial query contracts, sensor-mode constants, dynamic
//! joint descriptor structs, and 60-bit deterministic token packing for `ae-2d-physics`.

/// Spatial query sensor filter matching only solid colliders (`0`).
pub const QUERY_SOLIDS_ONLY: u8 = 0;
/// Spatial query sensor filter matching both solid and trigger/sensor colliders (`1`).
pub const QUERY_ALL: u8 = 1;
/// Spatial query sensor filter matching only trigger/sensor colliders (`2`).
pub const QUERY_SENSORS_ONLY: u8 = 2;

/// Maximum 24-bit deterministic epoch (`1..=16_777_215`) encoded in dynamic joint tokens.
pub const MAX_DYNAMIC_JOINT_EPOCH: u32 = 0x00FF_FFFF;
/// Maximum 20-bit deterministic script lane ordinal (`0..=1_048_575`) encoded in dynamic joint tokens.
pub const MAX_DYNAMIC_JOINT_LANE: u32 = 0x000F_FFFF;
/// Maximum 16-bit per-lane sequence ordinal (`0..=65_535`) encoded in dynamic joint tokens.
pub const MAX_DYNAMIC_JOINT_SEQ: u32 = 0x0000_FFFF;

/// Packs a validated `(epoch, lane_idx, local_seq)` triple into a strictly non-zero 60-bit token.
///
/// Matches `ae-2d-physics::pack_dynamic_joint_token` bit-for-bit without masking out-of-range
/// `lane_idx` or `local_seq` silently. Returns `None` when `epoch == 0` or any component overflows
/// its bit budget.
#[must_use]
pub const fn pack_dynamic_joint_token(epoch: u32, lane_idx: u32, local_seq: u32) -> Option<u64> {
    if epoch == 0
        || epoch > MAX_DYNAMIC_JOINT_EPOCH
        || lane_idx > MAX_DYNAMIC_JOINT_LANE
        || local_seq > MAX_DYNAMIC_JOINT_SEQ
    {
        return None;
    }
    Some(((epoch as u64) << 36) | ((lane_idx as u64) << 16) | (local_seq as u64))
}

/// Decodes a raw numeric `sensor_mode` (`0=SolidsOnly, 1=All, 2=SensorsOnly`), rejecting others.
#[must_use]
pub const fn is_valid_sensor_mode(mode: u8) -> bool {
    mode <= QUERY_SENSORS_ONLY
}

/// Closest or swept spatial query hit returned synchronously to scripting runtimes in `Mode2D`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Physics2DRayHit {
    /// Hit collider entity packed 64-bit bits (`0` when invalid).
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits when the collider belongs to a body, else `None`.
    pub body_entity_bits: Option<u64>,
    /// World-space surface contact point `[x, y]`.
    pub point: [f32; 2],
    /// World-space outward contact normal `[x, y]`.
    pub normal: [f32; 2],
    /// Distance or time-of-impact along the ray/sweep direction.
    pub distance: f32,
    /// Normalized fraction `[0.0, 1.0]` along maximum sweep distance.
    pub fraction: f32,
    /// Query shape centroid `[x, y]` at contact time.
    pub centroid: [f32; 2],
}

/// Collider overlap hit returned synchronously to scripting runtimes in `Mode2D`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Physics2DOverlapHit {
    /// Overlapping collider entity packed 64-bit bits.
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits when attached to a rigid body.
    pub body_entity_bits: Option<u64>,
    /// `true` when the overlapping collider is configured as a sensor trigger.
    pub is_sensor: bool,
}

/// Scripting-safe 2D spatial query filter matching `ae-2d-physics` [`ContactFilter2D`] semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Physics2DQueryFilter {
    /// 32-bit layer bitmask matched against collider layers (`1 << layer`).
    pub layer_mask: u32,
    /// Optional legacy trigger override (`None` defers to `sensor_mode` or `Physics2DSettings`).
    pub use_triggers: Option<bool>,
    /// Explicit sensor mode (`QUERY_SOLIDS_ONLY=0`, `QUERY_ALL=1`, `QUERY_SENSORS_ONLY=2`).
    pub sensor_mode: Option<u8>,
    /// Optional override for start-in-collider hits (`None` defers to `Physics2DSettings`).
    pub start_in_colliders: Option<bool>,
    /// Optional collider entity excluded from query hits.
    pub exclude_entity_bits: Option<u64>,
    /// Optional rigid-body entity whose colliders are excluded from query hits.
    pub exclude_body_bits: Option<u64>,
    /// Includes colliders owned by dynamic rigid bodies when `true`.
    pub include_dynamic: bool,
    /// Includes colliders owned by kinematic rigid bodies when `true`.
    pub include_kinematic: bool,
    /// Includes fixed bodies and body-less static colliders when `true`.
    pub include_fixed: bool,
}

impl Default for Physics2DQueryFilter {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            use_triggers: None,
            sensor_mode: None,
            start_in_colliders: None,
            exclude_entity_bits: None,
            exclude_body_bits: None,
            include_dynamic: true,
            include_kinematic: true,
            include_fixed: true,
        }
    }
}

/// Runtime dynamic joint family discriminants exposed uniformly to Rhai and WASM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DynamicJointKind2D {
    /// Rigid 2D weld locking translation and rotation (`0`).
    Fixed = 0,
    /// Planar hinge supporting angular limits and angular velocity motor (`1`).
    Revolute = 1,
    /// Min/max distance constraint or rigid rod (`2`).
    Distance = 2,
    /// Acceleration-based damped spring (`3`).
    Spring = 3,
    /// World-anchored compliant servo (`4`).
    Target = 4,
}

impl DynamicJointKind2D {
    /// Converts a raw C-ABI discriminant (`0..=4`) into [`DynamicJointKind2D`].
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Fixed),
            1 => Some(Self::Revolute),
            2 => Some(Self::Distance),
            3 => Some(Self::Spring),
            4 => Some(Self::Target),
            _ => None,
        }
    }
}

/// Engine-agnostic specification describing a runtime dynamic joint attachment command (`Copy`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicJointScriptSpec2D {
    /// Constraint family discriminant (`Fixed`, `Revolute`, `Distance`, `Spring`, or `Target`).
    pub kind: DynamicJointKind2D,
    /// Anchor relative to owner body origin.
    pub local_anchor_a: [f32; 2],
    /// Anchor relative to connected body (or world coordinate when `target_bits == 0`).
    pub local_anchor_b: [f32; 2],
    /// World target anchor used exclusively by `Target` joints.
    pub target_point: [f32; 2],
    /// Automatically derives connected anchor coordinates from live body poses when `true`.
    pub auto_anchor: bool,
    /// Allows contacts between the two connected bodies while attached.
    pub collide_connected: bool,
    /// Optional positive rupture force limit (`Newtons > 0.0`).
    pub break_force: Option<f32>,
    /// Optional positive rupture torque limit (`N·m > 0.0`).
    pub break_torque: Option<f32>,
    /// Enables angular rotation limits (`Revolute`).
    pub enable_limits: bool,
    /// Lower angular limit in radians (`<= upper_rad`).
    pub lower_rad: f32,
    /// Upper angular limit in radians (`>= lower_rad`).
    pub upper_rad: f32,
    /// Enables motor drive (`Revolute`).
    pub enable_motor: bool,
    /// Motor target angular speed in radians/sec (`Revolute`).
    pub motor_speed: f32,
    /// Maximum motor torque/force (`>= 0.0`).
    pub max_motor_torque: f32,
    /// Optional minimum separation distance (`Distance`).
    pub min_distance: Option<f32>,
    /// Optional maximum separation distance (`Distance`).
    pub max_distance: Option<f32>,
    /// Spring rest length (`Spring`, `>= 0.0`).
    pub rest_length: f32,
    /// Undamped natural frequency in Hz (`Spring` / `Target`, `> 0.0`).
    pub frequency: f32,
    /// Damping ratio `ζ` (`Spring` / `Target`, `>= 0.0`).
    pub damping_ratio: f32,
    /// Maximum servo force in Newtons (`Target`, `> 0.0`).
    pub max_force: f32,
}

impl Default for DynamicJointScriptSpec2D {
    fn default() -> Self {
        Self {
            kind: DynamicJointKind2D::Fixed,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            target_point: [0.0, 0.0],
            auto_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            enable_limits: false,
            lower_rad: 0.0,
            upper_rad: 0.0,
            enable_motor: false,
            motor_speed: 0.0,
            max_motor_torque: 0.0,
            min_distance: None,
            max_distance: None,
            rest_length: 1.0,
            frequency: 6.0,
            damping_ratio: 0.7,
            max_force: 1000.0,
        }
    }
}

/// Thread-safe (`Sync`) spatial query adapter registered inside [`crate::Physics2DReadCache`].
///
/// Keeps `ae_scripting` strictly decoupled from `rapier2d` and `ae-2d-physics` feature flags.
pub trait Physics2DQueryBackend: Send + Sync {
    /// Casts a 2D ray from `origin` along `direction` up to `max_distance`.
    fn raycast_2d(
        &self,
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Casts a line segment between `start` and `end`.
    fn linecast_2d(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Linearly sweeps a circle of `radius` from `origin` along `direction * max_distance`.
    fn circle_cast_2d(
        &self,
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Linearly sweeps an oriented box from `origin` (`angle_rad`) along `direction * max_distance`.
    fn box_cast_2d(
        &self,
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Returns all colliders intersecting `point` sorted deterministically by entity.
    fn overlap_point_2d(
        &self,
        point: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Returns all colliders intersecting a circle `(center, radius)` sorted deterministically.
    fn overlap_circle_2d(
        &self,
        center: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Returns all colliders intersecting an oriented box `(center, half_extents, angle_rad)`.
    fn overlap_box_2d(
        &self,
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Returns all colliders intersecting capsule `(p0, p1, radius)` sorted deterministically.
    fn overlap_capsule_2d(
        &self,
        p0: [f32; 2],
        p1: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Projects `point` onto `entity_bits`'s collider surface/interior.
    fn closest_point_2d(&self, entity_bits: u64, point: [f32; 2]) -> Option<[f32; 2]>;

    /// Computes closest surface distance between two collider entities.
    fn distance_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> Option<f32>;

    /// Returns `true` when two collider entities currently share an active contact or sensor overlap.
    fn is_touching_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> bool;
}

/// Authoritative per-entity 2D collider snapshot published into [`crate::Physics2DReadCache`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DColliderSnapshot {
    /// Active collider enabled flag.
    pub enabled: bool,
    /// Full planar `[width, height]` extents for parametric shapes (`None` for polygons/grids).
    pub size: Option<[f32; 2]>,
    /// Local positional `[x, y]` offset relative to entity transform.
    pub offset: [f32; 2],
}

impl Default for Physics2DColliderSnapshot {
    fn default() -> Self {
        Self {
            enabled: true,
            size: None,
            offset: [0.0, 0.0],
        }
    }
}

/// Authoritative per-entity 2D physics snapshot published into [`crate::Physics2DReadCache`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DBodySnapshot {
    /// `true` when the entity owns an active `RigidBody2D` handle (`false` for bodyless KCC/static).
    pub has_rigid_body: bool,
    /// Authoritative simulation XY pose (`curr_isometry` in physics world).
    pub position: [f32; 2],
    /// Authoritative simulation planar angle in radians.
    pub angle_rad: f32,
    /// Linear velocity `[vx, vy]` in world units/sec.
    pub linear_velocity: [f32; 2],
    /// Angular velocity around Z in radians/sec.
    pub angular_velocity: f32,
    /// `true` when the rigid body is currently asleep.
    pub is_sleeping: bool,
    /// `true` when rigid body simulation participation is enabled.
    pub simulated: bool,
    /// Signed gravity multiplier (`1.0` default, `0.0` zero-gravity, `< 0.0` inverted).
    pub gravity_scale: f32,
    /// KCC grounded predicate (`false` if entity has no `CharacterController2D`).
    pub is_grounded: bool,
    /// KCC ceiling-blocked predicate.
    pub ceiling_blocked: bool,
    /// KCC coyote-time elapsed airborne duration (`0.0` when grounded).
    pub time_since_grounded: f32,
    /// Active `Joint2D::Target` world target anchor if attached.
    pub target_joint_anchor: Option<[f32; 2]>,
    /// Joint constraint reaction force vector `[fx, fy]` if entity owns a `Joint2D`.
    pub reaction_force: [f32; 2],
    /// Joint constraint reaction torque around Z if entity owns a `Joint2D`.
    pub reaction_torque: f32,
}

impl Default for Physics2DBodySnapshot {
    fn default() -> Self {
        Self {
            has_rigid_body: true,
            position: [0.0, 0.0],
            angle_rad: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
            is_sleeping: false,
            simulated: true,
            gravity_scale: 1.0,
            is_grounded: false,
            ceiling_blocked: false,
            time_since_grounded: 0.0,
            target_joint_anchor: None,
            reaction_force: [0.0, 0.0],
            reaction_torque: 0.0,
        }
    }
}
