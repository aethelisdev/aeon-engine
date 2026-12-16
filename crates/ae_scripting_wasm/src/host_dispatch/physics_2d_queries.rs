// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous WASM 2D physics query evaluation reading zero-clone [`Physics2DReadCache`]
//! layered with per-lane `host_buf.physics_2d_shadow`.

use super::buffers::HostStateBuffer;
use super::physics_2d::HostPhysics2DQuery;
use super::physics_2d_joint_abi::{
    OverlapOutputTarget, resolve_attach_dynamic_joint, resolve_overlap_box,
    resolve_overlap_capsule, resolve_overlap_circle, resolve_overlap_point,
};
use super::queries::HostQueryResult;
use crate::abi_contract::write_guest_pod;
use crate::types::WasmRaycastHit2D;
use ae_ecs::Entity;
use ae_scripting::{
    Physics2DQueryFilter, Physics2DRayHit, Physics2DReadCache, QUERY_ALL, QUERY_SOLIDS_ONLY,
    ScriptReadView, resolve_body_snapshot, resolve_collider_enabled, resolve_collider_offset,
    resolve_collider_size, resolve_gravity_scale, resolve_joint_alive,
};

fn filter_for(layer_mask: u32, exclude_entity: u64, exclude_sensors: bool) -> Physics2DQueryFilter {
    Physics2DQueryFilter {
        layer_mask,
        use_triggers: if exclude_sensors { Some(false) } else { None },
        sensor_mode: Some(if exclude_sensors {
            QUERY_SOLIDS_ONLY
        } else {
            QUERY_ALL
        }),
        exclude_entity_bits: (exclude_entity != 0).then_some(exclude_entity),
        ..Physics2DQueryFilter::default()
    }
}

fn write_opt_pod<T: bytemuck::Pod>(
    mem: &mut [u8],
    out_ptr: i32,
    val: Option<&T>,
) -> HostQueryResult {
    match val {
        Some(v) => HostQueryResult::I32(i32::from(write_guest_pod(mem, out_ptr, v).is_ok())),
        None => HostQueryResult::I32(0),
    }
}

fn write_ray_hit_2d(mem: &mut [u8], out_ptr: i32, hit: Option<Physics2DRayHit>) -> HostQueryResult {
    let Some(h) = hit else {
        return HostQueryResult::I32(0);
    };
    let packed = WasmRaycastHit2D {
        collider_entity_bits: h.collider_entity_bits,
        body_entity_bits: h.body_entity_bits.unwrap_or(0),
        point: h.point,
        normal: h.normal,
        centroid: h.centroid,
        distance: h.distance,
        fraction: h.fraction,
    };
    HostQueryResult::I32(i32::from(write_guest_pod(mem, out_ptr, &packed).is_ok()))
}

/// Evaluates [`HostPhysics2DQuery`] cleanly using read-only [`Physics2DReadCache`] layered with
/// `host_buf.physics_2d_shadow` without cloning world state.
pub(super) fn resolve_wasm_p2d_query(
    query: HostPhysics2DQuery,
    mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
) -> HostQueryResult {
    let cache = read.extensions.and_then(|e| e.get::<Physics2DReadCache>());
    let sh = (!host_buf.physics_2d_shadow.is_empty()).then_some(&host_buf.physics_2d_shadow);

    match query {
        HostPhysics2DQuery::GetPosition {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map(|s| s.position);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetRotation {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map(|s| s.angle_rad);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetVelocity {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map(|s| s.linear_velocity);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetAngularVelocity {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map(|s| s.angular_velocity);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::IsSleeping { entity_bits } => {
            let code = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map_or(-1, |s| i32::from(s.is_sleeping));
            HostQueryResult::I32(code)
        }
        HostPhysics2DQuery::IsGrounded { entity_bits } => {
            let grounded = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .is_some_and(|s| s.is_grounded);
            HostQueryResult::I32(i32::from(grounded))
        }
        HostPhysics2DQuery::TimeSinceGrounded { entity_bits } => {
            let secs = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map_or(0.0, |s| s.time_since_grounded);
            HostQueryResult::F32(secs)
        }
        HostPhysics2DQuery::GetTargetJoint {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .and_then(|s| s.target_joint_anchor);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetJointReaction {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_body_snapshot(entity_bits, cache, sh))
                .map(|s| [s.reaction_force[0], s.reaction_force[1], s.reaction_torque]);
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::Raycast {
            origin,
            direction,
            max_dist,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => {
            let hit = cache.and_then(|c| c.query_backend()).and_then(|b| {
                b.raycast_2d(
                    origin,
                    direction,
                    max_dist,
                    filter_for(layer_mask, exclude_entity, exclude_sensors),
                )
            });
            write_ray_hit_2d(mem, out_hit_ptr, hit)
        }
        HostPhysics2DQuery::Linecast {
            start,
            end,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => {
            let hit = cache.and_then(|c| c.query_backend()).and_then(|b| {
                b.linecast_2d(
                    start,
                    end,
                    filter_for(layer_mask, exclude_entity, exclude_sensors),
                )
            });
            write_ray_hit_2d(mem, out_hit_ptr, hit)
        }
        HostPhysics2DQuery::CircleCast {
            origin,
            radius,
            direction,
            max_dist,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => {
            let hit = cache.and_then(|c| c.query_backend()).and_then(|b| {
                b.circle_cast_2d(
                    origin,
                    radius,
                    direction,
                    max_dist,
                    filter_for(layer_mask, exclude_entity, exclude_sensors),
                )
            });
            write_ray_hit_2d(mem, out_hit_ptr, hit)
        }
        HostPhysics2DQuery::BoxCast {
            origin,
            half_extents,
            angle_rad,
            direction,
            max_dist,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => {
            let hit = cache.and_then(|c| c.query_backend()).and_then(|b| {
                b.box_cast_2d(
                    origin,
                    half_extents,
                    angle_rad,
                    direction,
                    max_dist,
                    filter_for(layer_mask, exclude_entity, exclude_sensors),
                )
            });
            write_ray_hit_2d(mem, out_hit_ptr, hit)
        }
        HostPhysics2DQuery::OverlapPoint {
            point,
            layer_mask,
            sensor_mode,
            exclude_entity,
            out_ptr,
            out_cap,
        } => resolve_overlap_point(
            cache,
            mem,
            point,
            OverlapOutputTarget {
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr,
                out_cap,
            },
        ),
        HostPhysics2DQuery::OverlapCircle {
            center,
            radius,
            layer_mask,
            sensor_mode,
            exclude_entity,
            out_ptr,
            out_cap,
        } => resolve_overlap_circle(
            cache,
            mem,
            center,
            radius,
            OverlapOutputTarget {
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr,
                out_cap,
            },
        ),
        HostPhysics2DQuery::OverlapBox {
            center,
            half_extents,
            angle_rad,
            layer_mask,
            sensor_mode,
            exclude_entity,
            out_ptr,
            out_cap,
        } => resolve_overlap_box(
            cache,
            mem,
            center,
            half_extents,
            angle_rad,
            OverlapOutputTarget {
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr,
                out_cap,
            },
        ),
        HostPhysics2DQuery::OverlapCapsule {
            p0,
            p1,
            radius,
            layer_mask,
            sensor_mode,
            exclude_entity,
            out_ptr,
            out_cap,
        } => resolve_overlap_capsule(
            cache,
            mem,
            p0,
            p1,
            radius,
            OverlapOutputTarget {
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr,
                out_cap,
            },
        ),
        HostPhysics2DQuery::GetColliderEnabled { entity_bits } => {
            let code = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_collider_enabled(entity_bits, cache, sh))
                .map_or(-1, i32::from);
            HostQueryResult::I32(code)
        }
        HostPhysics2DQuery::GetColliderSize {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_collider_size(entity_bits, cache, sh));
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetColliderOffset {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_collider_offset(entity_bits, cache, sh));
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::GetGravityScale {
            entity_bits,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| resolve_gravity_scale(entity_bits, cache, sh));
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::AttachDynamicJoint {
            owner_bits,
            target_bits,
            desc_ptr,
            desc_len,
        } => resolve_attach_dynamic_joint(
            owner_bits,
            target_bits,
            desc_ptr,
            desc_len,
            mem,
            read,
            host_buf,
        ),
        HostPhysics2DQuery::IsJointAlive {
            owner_bits,
            slot_token,
        } => {
            let alive = Entity::from_bits(owner_bits).is_some()
                && resolve_joint_alive(owner_bits, slot_token, cache, sh);
            HostQueryResult::I32(i32::from(alive))
        }
        HostPhysics2DQuery::ClosestPoint {
            entity_bits,
            point,
            out_ptr,
        } => {
            let val = Entity::from_bits(entity_bits)
                .and_then(|_| cache?.query_backend()?.closest_point_2d(entity_bits, point));
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::Distance {
            entity_a,
            entity_b,
            out_ptr,
        } => {
            let val =
                if Entity::from_bits(entity_a).is_some() && Entity::from_bits(entity_b).is_some() {
                    cache
                        .and_then(|c| c.query_backend())
                        .and_then(|b| b.distance_2d(entity_a, entity_b))
                } else {
                    None
                };
            write_opt_pod(mem, out_ptr, val.as_ref())
        }
        HostPhysics2DQuery::IsTouching { entity_a, entity_b } => {
            let touching = Entity::from_bits(entity_a).is_some()
                && Entity::from_bits(entity_b).is_some()
                && cache
                    .and_then(|c| c.query_backend())
                    .is_some_and(|b| b.is_touching_2d(entity_a, entity_b));
            HostQueryResult::I32(i32::from(touching))
        }
    }
}
