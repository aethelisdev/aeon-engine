// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai 2D physics query envelope and host execution routing with write-through shadow merging
//! and capped deterministic overlap results.

use super::ops::RhaiHostQueryResult;
use crate::types::{EntityHandle, RhaiRaycastHit2D, RhaiVec2};
use ae_scripting::{
    DynamicJointScriptSpec2D, Physics2DOverlapHit, Physics2DQueryFilter, Physics2DRayHit,
    Physics2DWriteShadow, QUERY_ALL, QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY, ScriptHostContext,
    is_valid_sensor_mode,
};

/// Default Rhai array capacity cap preventing VM allocation spikes on dense overlap queries.
pub const RHAI_OVERLAP_CAP: usize = 64;

/// Synchronous 2D physics read and spatial query operations issued by Rhai scripts.
#[derive(Debug, Clone)]
pub enum RhaiPhysics2DQuery {
    /// Reads effective XY position honoring intra-tick write-through shadow.
    GetPosition(u64),
    /// Reads effective planar Z rotation angle in radians.
    GetRotation(u64),
    /// Reads effective linear velocity `[vx, vy]` honoring write-through shadow.
    GetVelocity(u64),
    /// Reads effective angular velocity around Z in rad/s.
    GetAngularVelocity(u64),
    /// Returns sleep state (`false` if entity missing).
    IsSleeping(u64),
    /// Returns KCC grounded status.
    IsGrounded(u64),
    /// Returns KCC `time_since_grounded` coyote timer in seconds.
    TimeSinceGrounded(u64),
    /// Reads effective `Joint2D::Target` anchor coordinate.
    GetTargetJoint(u64),
    /// Reads `[fx, fy, torque]` solved joint reaction forces as Vec3.
    GetJointReaction(u64),
    /// Reads effective `Collider2D.enabled` honoring write-through shadow (`None` if missing).
    GetColliderEnabled(u64),
    /// Reads effective parametric collider full planar `[width, height]` extents (`None` if non-parametric/missing).
    GetColliderSize(u64),
    /// Reads effective `Collider2D.offset` `[x, y]` honoring write-through shadow (`None` if missing).
    GetColliderOffset(u64),
    /// Reads effective `RigidBody2D.gravity_scale` honoring write-through shadow (`None` if missing).
    GetGravityScale(u64),
    /// Returns `true` when dynamic joint `(owner_bits, slot_token)` is alive honoring shadow.
    IsJointAlive {
        /// Owner entity packed bits.
        owner_bits: u64,
        /// Assigned 60-bit dynamic joint slot token.
        slot_token: u64,
    },
    /// Pre-validates, allocates deterministic 60-bit `slot_token`, and queues dynamic joint attachment.
    AttachDynamicJoint {
        /// Owner entity packed bits.
        owner_bits: u64,
        /// Target entity packed bits (`0` = world sentinel anchor).
        target_bits: u64,
        /// Validated constraint specification.
        spec: DynamicJointScriptSpec2D,
    },
    /// Casts a 2D ray with layer mask and optional entity/sensor exclusion.
    Raycast {
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
        layer_mask: u32,
        exclude_bits: u64,
        exclude_sensors: bool,
    },
    /// Casts a 2D line segment between `start` and `end`.
    Linecast {
        start: [f32; 2],
        end: [f32; 2],
        layer_mask: u32,
        exclude_bits: u64,
        exclude_sensors: bool,
    },
    /// Linearly sweeps a 2D circle along `direction * max_distance`.
    CircleCast {
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_distance: f32,
        layer_mask: u32,
        exclude_bits: u64,
        exclude_sensors: bool,
    },
    /// Linearly sweeps an oriented 2D box along `direction * max_distance`.
    BoxCast {
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_distance: f32,
        layer_mask: u32,
        exclude_bits: u64,
        exclude_sensors: bool,
    },
    /// Queries collider entities overlapping world `point`.
    OverlapPoint {
        point: [f32; 2],
        layer_mask: u32,
        sensor_mode: u8,
        exclude_bits: u64,
        max_hits: usize,
    },
    /// Queries collider entities overlapping circle `(center, radius)`.
    OverlapCircle {
        center: [f32; 2],
        radius: f32,
        layer_mask: u32,
        sensor_mode: u8,
        exclude_bits: u64,
        max_hits: usize,
    },
    /// Queries collider entities overlapping oriented box `(center, half_extents, angle_rad)`.
    OverlapBox {
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        layer_mask: u32,
        sensor_mode: u8,
        exclude_bits: u64,
        max_hits: usize,
    },
    /// Queries collider entities overlapping capsule `(p0, p1, radius)`.
    OverlapCapsule {
        p0: [f32; 2],
        p1: [f32; 2],
        radius: f32,
        layer_mask: u32,
        sensor_mode: u8,
        exclude_bits: u64,
        max_hits: usize,
    },
    /// Projects `point` onto `entity_bits`'s 2D collider.
    ClosestPoint { entity_bits: u64, point: [f32; 2] },
    /// Computes separation distance between two 2D colliders.
    Distance {
        entity_a_bits: u64,
        entity_b_bits: u64,
    },
    /// Checks whether two 2D colliders share an active contact or sensor overlap.
    IsTouching {
        entity_a_bits: u64,
        entity_b_bits: u64,
    },
}

fn filter_from_params(
    layer_mask: u32,
    exclude_bits: u64,
    exclude_sensors: bool,
) -> Physics2DQueryFilter {
    Physics2DQueryFilter {
        layer_mask,
        use_triggers: if exclude_sensors { Some(false) } else { None },
        sensor_mode: Some(if exclude_sensors {
            QUERY_SOLIDS_ONLY
        } else {
            QUERY_ALL
        }),
        exclude_entity_bits: (exclude_bits != 0).then_some(exclude_bits),
        ..Physics2DQueryFilter::default()
    }
}

fn filter_from_sensor_mode(
    layer_mask: u32,
    exclude_bits: u64,
    sensor_mode: u8,
) -> Option<Physics2DQueryFilter> {
    if !is_valid_sensor_mode(sensor_mode) {
        return None;
    }
    let use_triggers = match sensor_mode {
        QUERY_SOLIDS_ONLY => Some(false),
        QUERY_ALL | QUERY_SENSORS_ONLY => Some(true),
        _ => None,
    };
    Some(Physics2DQueryFilter {
        layer_mask,
        use_triggers,
        sensor_mode: Some(sensor_mode),
        exclude_entity_bits: (exclude_bits != 0).then_some(exclude_bits),
        ..Physics2DQueryFilter::default()
    })
}

fn cap_overlap_hits(mut raw: Vec<Physics2DOverlapHit>, max_hits: usize) -> RhaiHostQueryResult {
    raw.sort_unstable_by_key(|h| h.collider_entity_bits);
    raw.dedup_by_key(|h| h.collider_entity_bits);
    let total_count = u32::try_from(raw.len()).unwrap_or(u32::MAX);
    let cap = max_hits.min(raw.len());
    let truncated = raw.len() > max_hits;
    let hits = raw
        .into_iter()
        .take(cap)
        .map(|h| h.collider_entity_bits)
        .collect();
    RhaiHostQueryResult::OverlapResult {
        hits,
        total_count,
        truncated,
    }
}

const fn empty_overlap_result() -> RhaiHostQueryResult {
    RhaiHostQueryResult::OverlapResult {
        hits: Vec::new(),
        total_count: 0,
        truncated: false,
    }
}

const fn is_finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

fn map_ray_hit(hit: Option<Physics2DRayHit>) -> RhaiHostQueryResult {
    let converted = hit.map_or_else(RhaiRaycastHit2D::default, |h| RhaiRaycastHit2D {
        hit: true,
        entity: EntityHandle::new(h.collider_entity_bits),
        body: EntityHandle::new(h.body_entity_bits.unwrap_or(0)),
        point: RhaiVec2::from_array(h.point),
        normal: RhaiVec2::from_array(h.normal),
        centroid: RhaiVec2::from_array(h.centroid),
        distance: h.distance,
        fraction: h.fraction,
    });
    RhaiHostQueryResult::Raycast2D(converted)
}

/// Evaluates `query` on `ctx` while layering intra-tick `shadow` over cached snapshots.
pub(super) fn resolve_p2d_query(
    query: RhaiPhysics2DQuery,
    ctx: &mut ScriptHostContext<'_>,
    shadow: &mut Physics2DWriteShadow,
) -> RhaiHostQueryResult {
    let sh = (!shadow.is_empty()).then_some(&*shadow);
    match query {
        RhaiPhysics2DQuery::GetPosition(bits) => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_get_position(bits, sh))
        }
        RhaiPhysics2DQuery::GetRotation(bits) => {
            RhaiHostQueryResult::OptFloat(ctx.p2d_get_rotation(bits, sh))
        }
        RhaiPhysics2DQuery::GetVelocity(bits) => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_get_velocity(bits, sh))
        }
        RhaiPhysics2DQuery::GetAngularVelocity(bits) => {
            RhaiHostQueryResult::OptFloat(ctx.p2d_get_angular_velocity(bits, sh))
        }
        RhaiPhysics2DQuery::IsSleeping(bits) => {
            RhaiHostQueryResult::Bool(ctx.p2d_is_sleeping(bits, sh).unwrap_or(false))
        }
        RhaiPhysics2DQuery::IsGrounded(bits) => {
            RhaiHostQueryResult::Bool(ctx.p2d_is_grounded(bits).unwrap_or(false))
        }
        RhaiPhysics2DQuery::TimeSinceGrounded(bits) => {
            RhaiHostQueryResult::Float(ctx.p2d_time_since_grounded(bits).unwrap_or(0.0))
        }
        RhaiPhysics2DQuery::GetTargetJoint(bits) => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_get_target_joint(bits, sh))
        }
        RhaiPhysics2DQuery::GetJointReaction(bits) => {
            let v = ctx
                .p2d_get_joint_reaction(bits)
                .map(|([fx, fy], t)| [fx, fy, t]);
            RhaiHostQueryResult::OptVec3(v)
        }
        RhaiPhysics2DQuery::GetColliderEnabled(bits) => {
            RhaiHostQueryResult::OptBool(ctx.p2d_get_collider_enabled(bits, sh))
        }
        RhaiPhysics2DQuery::GetColliderSize(bits) => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_get_collider_size(bits, sh))
        }
        RhaiPhysics2DQuery::GetColliderOffset(bits) => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_get_collider_offset(bits, sh))
        }
        RhaiPhysics2DQuery::GetGravityScale(bits) => {
            RhaiHostQueryResult::OptFloat(ctx.p2d_get_gravity_scale(bits, sh))
        }
        RhaiPhysics2DQuery::IsJointAlive {
            owner_bits,
            slot_token,
        } => RhaiHostQueryResult::Bool(ctx.p2d_is_joint_alive(owner_bits, slot_token, sh)),
        RhaiPhysics2DQuery::AttachDynamicJoint {
            owner_bits,
            target_bits,
            spec,
        } => {
            let tok = ctx.p2d_attach_dynamic_joint(owner_bits, target_bits, spec, shadow);
            RhaiHostQueryResult::Int(i64::try_from(tok).unwrap_or(0))
        }
        RhaiPhysics2DQuery::Raycast {
            origin,
            direction,
            max_distance,
            layer_mask,
            exclude_bits,
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, exclude_bits, exclude_sensors);
            map_ray_hit(ctx.p2d_raycast(origin, direction, max_distance, filter))
        }
        RhaiPhysics2DQuery::Linecast {
            start,
            end,
            layer_mask,
            exclude_bits,
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, exclude_bits, exclude_sensors);
            map_ray_hit(ctx.p2d_linecast(start, end, filter))
        }
        RhaiPhysics2DQuery::CircleCast {
            origin,
            radius,
            direction,
            max_distance,
            layer_mask,
            exclude_bits,
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, exclude_bits, exclude_sensors);
            map_ray_hit(ctx.p2d_circle_cast(origin, radius, direction, max_distance, filter))
        }
        RhaiPhysics2DQuery::BoxCast {
            origin,
            half_extents,
            angle_rad,
            direction,
            max_distance,
            layer_mask,
            exclude_bits,
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, exclude_bits, exclude_sensors);
            map_ray_hit(ctx.p2d_box_cast(
                origin,
                half_extents,
                angle_rad,
                direction,
                max_distance,
                filter,
            ))
        }
        RhaiPhysics2DQuery::OverlapPoint {
            point,
            layer_mask,
            sensor_mode,
            exclude_bits,
            max_hits,
        } => {
            if !is_finite2(point) {
                return empty_overlap_result();
            }
            match filter_from_sensor_mode(layer_mask, exclude_bits, sensor_mode) {
                Some(filter) => cap_overlap_hits(ctx.p2d_overlap_point(point, filter), max_hits),
                None => empty_overlap_result(),
            }
        }
        RhaiPhysics2DQuery::OverlapCircle {
            center,
            radius,
            layer_mask,
            sensor_mode,
            exclude_bits,
            max_hits,
        } => {
            if !is_finite2(center) || !radius.is_finite() || radius < 0.0 {
                return empty_overlap_result();
            }
            match filter_from_sensor_mode(layer_mask, exclude_bits, sensor_mode) {
                Some(filter) => {
                    cap_overlap_hits(ctx.p2d_overlap_circle(center, radius, filter), max_hits)
                }
                None => empty_overlap_result(),
            }
        }
        RhaiPhysics2DQuery::OverlapBox {
            center,
            half_extents,
            angle_rad,
            layer_mask,
            sensor_mode,
            exclude_bits,
            max_hits,
        } => {
            if !is_finite2(center)
                || !is_finite2(half_extents)
                || half_extents[0] < 0.0
                || half_extents[1] < 0.0
                || !angle_rad.is_finite()
            {
                return empty_overlap_result();
            }
            match filter_from_sensor_mode(layer_mask, exclude_bits, sensor_mode) {
                Some(filter) => cap_overlap_hits(
                    ctx.p2d_overlap_box(center, half_extents, angle_rad, filter),
                    max_hits,
                ),
                None => empty_overlap_result(),
            }
        }
        RhaiPhysics2DQuery::OverlapCapsule {
            p0,
            p1,
            radius,
            layer_mask,
            sensor_mode,
            exclude_bits,
            max_hits,
        } => {
            if !is_finite2(p0) || !is_finite2(p1) || !radius.is_finite() || radius < 0.0 {
                return empty_overlap_result();
            }
            match filter_from_sensor_mode(layer_mask, exclude_bits, sensor_mode) {
                Some(filter) => {
                    cap_overlap_hits(ctx.p2d_overlap_capsule(p0, p1, radius, filter), max_hits)
                }
                None => empty_overlap_result(),
            }
        }
        RhaiPhysics2DQuery::ClosestPoint { entity_bits, point } => {
            RhaiHostQueryResult::OptVec2(ctx.p2d_closest_point(entity_bits, point))
        }
        RhaiPhysics2DQuery::Distance {
            entity_a_bits,
            entity_b_bits,
        } => RhaiHostQueryResult::OptFloat(ctx.p2d_distance(entity_a_bits, entity_b_bits)),
        RhaiPhysics2DQuery::IsTouching {
            entity_a_bits,
            entity_b_bits,
        } => RhaiHostQueryResult::Bool(ctx.p2d_is_touching(entity_a_bits, entity_b_bits)),
    }
}
