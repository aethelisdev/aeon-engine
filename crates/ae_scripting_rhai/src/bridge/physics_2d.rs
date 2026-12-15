// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai 2D physics query envelope and host execution routing with write-through shadow merging.

use super::ops::RhaiHostQueryResult;
use crate::types::{EntityHandle, RhaiRaycastHit2D, RhaiVec2};
use ae_scripting::{
    Physics2DQueryFilter, Physics2DRayHit, Physics2DWriteShadow, ScriptHostContext,
};

/// Synchronous 2D physics read and spatial query operations issued by Rhai scripts.
#[derive(Debug, Clone)]
pub enum RhaiPhysics2DQuery {
    /// Reads effective XY position honoring intra-callback write-through shadow.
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
        exclude_sensors: bool,
    },
    /// Queries collider entities overlapping circle `(center, radius)`.
    OverlapCircle {
        center: [f32; 2],
        radius: f32,
        layer_mask: u32,
        exclude_sensors: bool,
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
        exclude_entity_bits: (exclude_bits != 0).then_some(exclude_bits),
        ..Physics2DQueryFilter::default()
    }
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

/// Evaluates `query` on `ctx` while layering intra-callback `shadow` over cached snapshots.
pub(super) fn resolve_p2d_query(
    query: RhaiPhysics2DQuery,
    ctx: &ScriptHostContext<'_>,
    shadow: &Physics2DWriteShadow,
) -> RhaiHostQueryResult {
    let sh = (!shadow.is_empty()).then_some(shadow);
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
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, 0, exclude_sensors);
            let list = ctx
                .p2d_overlap_point(point, filter)
                .into_iter()
                .map(|h| h.collider_entity_bits)
                .collect();
            RhaiHostQueryResult::EntityList(list)
        }
        RhaiPhysics2DQuery::OverlapCircle {
            center,
            radius,
            layer_mask,
            exclude_sensors,
        } => {
            let filter = filter_from_params(layer_mask, 0, exclude_sensors);
            let list = ctx
                .p2d_overlap_circle(center, radius, filter)
                .into_iter()
                .map(|h| h.collider_entity_bits)
                .collect();
            RhaiHostQueryResult::EntityList(list)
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
