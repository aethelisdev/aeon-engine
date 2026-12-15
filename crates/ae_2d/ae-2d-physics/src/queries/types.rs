// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Value types and filtering descriptors for 2D spatial, overlap, distance, and contact queries.

use ae_ecs::Entity;
use ae_plugin_api::{ContactPoint2D, Physics2DSettings};
use glam::Vec2;
use rapier2d::prelude::{Collider, ColliderHandle, QueryFilter, QueryFilterFlags, RigidBodySet};

use crate::determinism::atan2_f32;
use crate::events::resolve_body_entity;
use crate::hooks::PhysicsHooks2D;
use crate::sync::state::EcsSyncState2D;

const RAD_TO_DEG: f32 = 180.0 / core::f32::consts::PI;

/// Tri-state sensor eligibility policy for 2D spatial casts and overlaps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum QuerySensorMode2D {
    /// Match only non-sensor solid colliders (`!col.is_sensor()`).
    #[default]
    SolidsOnly = 0,
    /// Match both solid colliders and sensor triggers.
    All = 1,
    /// Match only sensor trigger colliders (`col.is_sensor()`).
    SensorsOnly = 2,
}

impl QuerySensorMode2D {
    /// Decodes a raw ABI integer into [`QuerySensorMode2D`] (`0=SolidsOnly`, `1=All`, `2=SensorsOnly`).
    #[must_use]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::SolidsOnly),
            1 => Some(Self::All),
            2 => Some(Self::SensorsOnly),
            _ => None,
        }
    }
}

/// Filter controlling layer masks, trigger inclusion, start-in-collider behavior, and normal arcs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactFilter2D {
    /// 32-bit layer bitmask matched against collider layers (`1 << layer`).
    pub layer_mask: u32,
    /// Overrides `Physics2DSettings::queries_hit_triggers` when `Some(...)`.
    pub use_triggers: Option<bool>,
    /// Explicit tri-state sensor policy (`SolidsOnly | All | SensorsOnly`), superseding `use_triggers` when set.
    pub sensor_mode: Option<QuerySensorMode2D>,
    /// Overrides `Physics2DSettings::queries_start_in_colliders` when `Some(...)`.
    pub start_in_colliders: Option<bool>,
    /// Optional minimum outward world contact normal angle in degrees (`[0, 360)`).
    pub min_normal_angle_deg: Option<f32>,
    /// Optional maximum outward world contact normal angle in degrees (`[0, 360)`).
    pub max_normal_angle_deg: Option<f32>,
    /// Optional collider entity excluded from query hits.
    pub exclude_entity: Option<Entity>,
    /// Optional rigid-body entity whose attached colliders are excluded from query hits.
    pub exclude_body: Option<Entity>,
    /// Includes colliders owned by dynamic rigid bodies when true.
    pub include_dynamic: bool,
    /// Includes colliders owned by kinematic rigid bodies when true.
    pub include_kinematic: bool,
    /// Includes fixed-body and standalone static colliders when true.
    pub include_fixed: bool,
}

impl Default for ContactFilter2D {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            use_triggers: None,
            sensor_mode: None,
            start_in_colliders: None,
            min_normal_angle_deg: None,
            max_normal_angle_deg: None,
            exclude_entity: None,
            exclude_body: None,
            include_dynamic: true,
            include_kinematic: true,
            include_fixed: true,
        }
    }
}

impl ContactFilter2D {
    /// Returns a filter matching only colliders on the given 32-bit `layer_mask`.
    #[must_use]
    pub fn with_layer_mask(layer_mask: u32) -> Self {
        Self {
            layer_mask,
            ..Default::default()
        }
    }

    /// Resolves whether triggers/sensors should be included against `settings`.
    #[must_use]
    #[inline]
    pub fn effective_use_triggers(&self, settings: &Physics2DSettings) -> bool {
        match self.sensor_mode {
            Some(QuerySensorMode2D::SolidsOnly) => false,
            Some(QuerySensorMode2D::All | QuerySensorMode2D::SensorsOnly) => true,
            None => self.use_triggers.unwrap_or(settings.queries_hit_triggers),
        }
    }

    /// Resolves effective tri-state sensor filtering mode against `settings`.
    #[must_use]
    #[inline]
    pub fn effective_sensor_mode(&self, settings: &Physics2DSettings) -> QuerySensorMode2D {
        if let Some(mode) = self.sensor_mode {
            return mode;
        }
        if self.effective_use_triggers(settings) {
            QuerySensorMode2D::All
        } else {
            QuerySensorMode2D::SolidsOnly
        }
    }

    /// Resolves whether queries starting inside colliders may return hits against `settings`.
    #[must_use]
    #[inline]
    pub fn effective_start_in_colliders(&self, settings: &Physics2DSettings) -> bool {
        self.start_in_colliders
            .unwrap_or(settings.queries_start_in_colliders)
    }

    /// Returns true if a world-space surface `normal` falls within `[min_normal_angle_deg, max_normal_angle_deg]`.
    #[must_use]
    pub fn matches_normal(&self, normal: Vec2) -> bool {
        if self.min_normal_angle_deg.is_none() && self.max_normal_angle_deg.is_none() {
            return true;
        }
        if !normal.x.is_finite() || !normal.y.is_finite() || normal.length_squared() <= 1e-12 {
            return false;
        }
        let angle = wrap_deg_360(atan2_f32(normal.y, normal.x) * RAD_TO_DEG);
        let min = self
            .min_normal_angle_deg
            .filter(|v| v.is_finite())
            .map(wrap_deg_360)
            .unwrap_or(0.0);
        let max = self
            .max_normal_angle_deg
            .filter(|v| v.is_finite())
            .map(wrap_deg_360)
            .unwrap_or(360.0);
        if (max - min).abs() >= 360.0 - 1e-4 && self.max_normal_angle_deg.is_none() {
            return angle >= min;
        }
        if min <= max {
            angle >= min && angle <= max
        } else {
            angle >= min || angle <= max
        }
    }

    /// Tests static/layer/body-type/exclusion eligibility for `handle`/`col`.
    #[must_use]
    pub(crate) fn matches_collider(
        &self,
        handle: ColliderHandle,
        col: &Collider,
        bodies: &RigidBodySet,
        hooks: &PhysicsHooks2D,
        sync: &EcsSyncState2D,
        settings: &Physics2DSettings,
    ) -> bool {
        if !col.is_enabled() {
            return false;
        }
        match self.effective_sensor_mode(settings) {
            QuerySensorMode2D::SolidsOnly if col.is_sensor() => return false,
            QuerySensorMode2D::SensorsOnly if !col.is_sensor() => return false,
            QuerySensorMode2D::SolidsOnly
            | QuerySensorMode2D::All
            | QuerySensorMode2D::SensorsOnly => {}
        }
        let layer = hooks
            .collider_layers
            .get(&handle.into_raw_parts())
            .copied()
            .unwrap_or(0);
        if layer >= 32 || (self.layer_mask & (1_u32 << layer)) == 0 {
            return false;
        }
        if let Some(ex_ent) = self.exclude_entity
            && sync.collider_to_entity.get(&handle.into_raw_parts())
                == Some(&ex_ent.to_bits().get())
        {
            return false;
        }
        if let Some(ex_body) = self.exclude_body
            && let Some(body_ent) = resolve_body_entity(col, sync)
            && body_ent == ex_body
        {
            return false;
        }
        match col.parent().and_then(|p| bodies.get(p)) {
            Some(rb) if rb.is_dynamic() => self.include_dynamic,
            Some(rb) if rb.is_kinematic() => self.include_kinematic,
            _ => self.include_fixed,
        }
    }

    pub(crate) fn base_rapier_filter(&self, settings: &Physics2DSettings) -> QueryFilter<'static> {
        let mut flags = QueryFilterFlags::empty();
        if !self.effective_use_triggers(settings) {
            flags |= QueryFilterFlags::EXCLUDE_SENSORS;
        }
        if !self.include_dynamic {
            flags |= QueryFilterFlags::EXCLUDE_DYNAMIC;
        }
        if !self.include_kinematic {
            flags |= QueryFilterFlags::EXCLUDE_KINEMATIC;
        }
        if !self.include_fixed {
            flags |= QueryFilterFlags::EXCLUDE_FIXED;
        }
        QueryFilter {
            flags,
            ..Default::default()
        }
    }
}

/// Linear sweep parameters for 2D shape-cast queries (`origin`, rotation, `direction`, `max_distance`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeSweep2D {
    /// Starting world XY position of the swept shape origin.
    pub origin: Vec2,
    /// Starting planar Z rotation in radians.
    pub angle_rad: f32,
    /// World-space sweep direction (normalized internally).
    pub direction: Vec2,
    /// Maximum travel distance along `direction`.
    pub max_distance: f32,
}

impl ShapeSweep2D {
    /// Constructs a zero-rotation sweep along `direction` up to `max_distance`.
    #[must_use]
    pub const fn new(origin: Vec2, direction: Vec2, max_distance: f32) -> Self {
        Self {
            origin,
            angle_rad: 0.0,
            direction,
            max_distance,
        }
    }

    /// Sets the starting planar rotation angle in radians.
    #[must_use]
    pub const fn with_angle(mut self, angle_rad: f32) -> Self {
        self.angle_rad = angle_rad;
        self
    }
}

/// Complete hit payload returned by 2D ray, line, shape, and body casts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit2D {
    /// Hit collider entity (`Collider2D` owner).
    pub collider_entity: Entity,
    /// Hit owning rigid-body entity (`None` when hit collider has no parent body).
    pub body_entity: Option<Entity>,
    /// World-space surface contact point.
    pub point: Vec2,
    /// Outward world-space surface normal at `point`.
    pub normal: Vec2,
    /// Euclidean travel distance from sweep origin to impact.
    pub distance: f32,
    /// Normalized travel fraction along `[0.0, 1.0]` relative to `max_distance`.
    pub fraction: f32,
    /// World-space center of the ray hit point or swept query shape at impact.
    pub centroid: Vec2,
    /// Underlying Rapier collider handle (`curr_isometry` SSOT reference).
    pub collider_handle: ColliderHandle,
}

/// Overlap result produced by point and shape overlap queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlapHit2D {
    /// Overlapping collider entity.
    pub collider_entity: Entity,
    /// Owning rigid-body entity, if attached to a body.
    pub body_entity: Option<Entity>,
    /// Underlying Rapier collider handle.
    pub collider_handle: ColliderHandle,
    /// True when the overlapped collider is marked as a sensor trigger.
    pub is_sensor: bool,
}

/// Closest-distance query output between two 2D collider entities.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistanceResult2D {
    /// Closest point on collider A in world space.
    pub point_a: Vec2,
    /// Closest point on collider B in world space.
    pub point_b: Vec2,
    /// Signed/non-negative distance between shapes (`<= 0.0` when intersecting).
    pub distance: f32,
    /// Unit direction pointing from `point_a` toward `point_b` (or `+X` fallback when coincident).
    pub normal: Vec2,
    /// Target collider entity B.
    pub collider_entity: Entity,
    /// Target rigid-body entity B, if any.
    pub body_entity: Option<Entity>,
}

/// Snapshot of an active contact or sensor overlap returned by `get_contacts_2d*`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactInfo2D {
    /// Opposing collider entity in contact with the queried entity.
    pub other_collider_entity: Entity,
    /// Opposing owning rigid-body entity, if any.
    pub other_body_entity: Option<Entity>,
    /// True when the contact represents a sensor trigger intersection rather than solved solid contact.
    pub is_sensor: bool,
    /// Up to two inline manifold points oriented outward relative to the queried collider.
    pub contacts: [ContactPoint2D; 2],
    /// Number of valid populated points in `contacts` (`0..=2`).
    pub contact_count: u8,
}

#[inline]
fn wrap_deg_360(deg: f32) -> f32 {
    let m = deg % 360.0;
    if m < 0.0 { m + 360.0 } else { m }
}
