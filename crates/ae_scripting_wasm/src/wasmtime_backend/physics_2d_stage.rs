// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime async-fiber guest memory staging helpers for [`HostPhysics2DQuery`],
//! relocating pointer-based descriptors, fixed-POD outputs, and `snprintf`-style `u64` overlap slices.

use super::linker::{PreparedQuery, StagedWriteBack};
use crate::abi_contract::read_guest_bytes;
use crate::host_dispatch::{
    HostPhysics2DQuery, HostQueryResult, HostWorldQuery, WASM_JOINT_DESC_V1_BYTES,
};
use crate::types::WasmRaycastHit2D;

fn stage_out_pod(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    out_ptr: i32,
    byte_len: usize,
    build: impl FnOnce(i32) -> HostPhysics2DQuery,
) -> PreparedQuery {
    let valid_bounds = usize::try_from(out_ptr)
        .ok()
        .and_then(|start| start.checked_add(byte_len))
        .is_some_and(|end| end <= guest_mem.len());
    if !valid_bounds {
        return PreparedQuery {
            relocated: HostWorldQuery::Physics2D(build(out_ptr)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(0)),
        };
    }
    staged_bytes.resize(byte_len, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Physics2D(build(0)),
        write_back: StagedWriteBack::OnSuccessOne {
            dest_ptr: out_ptr,
            byte_len,
        },
        immediate_error: None,
    }
}

fn stage_overlap_u64(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_bytes: usize,
    out_ptr: i32,
    out_cap: i32,
    build: impl FnOnce(i32, i32) -> HostPhysics2DQuery,
) -> PreparedQuery {
    let Ok(cap) = usize::try_from(out_cap) else {
        return PreparedQuery {
            relocated: HostWorldQuery::Physics2D(build(out_ptr, out_cap)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(-1)),
        };
    };
    let Some(byte_cap) = usize::try_from(out_ptr)
        .ok()
        .and_then(|start| {
            cap.checked_mul(8)
                .and_then(|bytes| start.checked_add(bytes).map(|end| (bytes, end)))
        })
        .filter(|&(_, end)| end <= guest_mem.len())
        .map(|(bytes, _)| bytes)
    else {
        return PreparedQuery {
            relocated: HostWorldQuery::Physics2D(build(out_ptr, out_cap)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(-2)),
        };
    };
    let elem_cap = (byte_cap / 8).min(max_bytes / 8);
    staged_bytes.resize(elem_cap * 8, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Physics2D(build(0, elem_cap as i32)),
        write_back: StagedWriteBack::OnNonNegativeTruncatedElems {
            dest_ptr: out_ptr,
            elem_size: 8,
            elem_cap,
        },
        immediate_error: None,
    }
}

/// Validates and stages linear-memory buffers for [`HostPhysics2DQuery`] across Wasmtime async yields.
pub(super) fn prepare_physics_2d_query(
    query: HostPhysics2DQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_bytes: usize,
) -> PreparedQuery {
    let hit_size = core::mem::size_of::<WasmRaycastHit2D>();
    match query {
        HostPhysics2DQuery::GetPosition {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::GetPosition {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetRotation {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostPhysics2DQuery::GetRotation {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetVelocity {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::GetVelocity {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetAngularVelocity {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostPhysics2DQuery::GetAngularVelocity {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetTargetJoint {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::GetTargetJoint {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetJointReaction {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 12, |p| {
            HostPhysics2DQuery::GetJointReaction {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::ClosestPoint {
            entity_bits,
            point,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::ClosestPoint {
                entity_bits,
                point,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::Distance {
            entity_a,
            entity_b,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostPhysics2DQuery::Distance {
                entity_a,
                entity_b,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetColliderSize {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::GetColliderSize {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetColliderOffset {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostPhysics2DQuery::GetColliderOffset {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::GetGravityScale {
            entity_bits,
            out_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostPhysics2DQuery::GetGravityScale {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostPhysics2DQuery::Raycast {
            origin,
            direction,
            max_dist,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_hit_ptr, hit_size, |p| {
            HostPhysics2DQuery::Raycast {
                origin,
                direction,
                max_dist,
                layer_mask,
                exclude_entity,
                exclude_sensors,
                out_hit_ptr: p,
            }
        }),
        HostPhysics2DQuery::Linecast {
            start,
            end,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_hit_ptr, hit_size, |p| {
            HostPhysics2DQuery::Linecast {
                start,
                end,
                layer_mask,
                exclude_entity,
                exclude_sensors,
                out_hit_ptr: p,
            }
        }),
        HostPhysics2DQuery::CircleCast {
            origin,
            radius,
            direction,
            max_dist,
            layer_mask,
            exclude_entity,
            exclude_sensors,
            out_hit_ptr,
        } => stage_out_pod(guest_mem, staged_bytes, out_hit_ptr, hit_size, |p| {
            HostPhysics2DQuery::CircleCast {
                origin,
                radius,
                direction,
                max_dist,
                layer_mask,
                exclude_entity,
                exclude_sensors,
                out_hit_ptr: p,
            }
        }),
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
        } => stage_out_pod(guest_mem, staged_bytes, out_hit_ptr, hit_size, |p| {
            HostPhysics2DQuery::BoxCast {
                origin,
                half_extents,
                angle_rad,
                direction,
                max_dist,
                layer_mask,
                exclude_entity,
                exclude_sensors,
                out_hit_ptr: p,
            }
        }),
        HostPhysics2DQuery::OverlapPoint {
            point,
            layer_mask,
            sensor_mode,
            exclude_entity,
            out_ptr,
            out_cap,
        } => stage_overlap_u64(
            guest_mem,
            staged_bytes,
            max_bytes,
            out_ptr,
            out_cap,
            |p, c| HostPhysics2DQuery::OverlapPoint {
                point,
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr: p,
                out_cap: c,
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
        } => stage_overlap_u64(
            guest_mem,
            staged_bytes,
            max_bytes,
            out_ptr,
            out_cap,
            |p, c| HostPhysics2DQuery::OverlapCircle {
                center,
                radius,
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr: p,
                out_cap: c,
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
        } => stage_overlap_u64(
            guest_mem,
            staged_bytes,
            max_bytes,
            out_ptr,
            out_cap,
            |p, c| HostPhysics2DQuery::OverlapBox {
                center,
                half_extents,
                angle_rad,
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr: p,
                out_cap: c,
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
        } => stage_overlap_u64(
            guest_mem,
            staged_bytes,
            max_bytes,
            out_ptr,
            out_cap,
            |p, c| HostPhysics2DQuery::OverlapCapsule {
                p0,
                p1,
                radius,
                layer_mask,
                sensor_mode,
                exclude_entity,
                out_ptr: p,
                out_cap: c,
            },
        ),
        HostPhysics2DQuery::AttachDynamicJoint {
            owner_bits,
            target_bits,
            desc_ptr,
            desc_len,
        } => {
            if let Ok(bytes) =
                read_guest_bytes(guest_mem, desc_ptr, desc_len, WASM_JOINT_DESC_V1_BYTES)
            {
                staged_bytes.extend_from_slice(bytes);
            }
            PreparedQuery {
                relocated: HostWorldQuery::Physics2D(HostPhysics2DQuery::AttachDynamicJoint {
                    owner_bits,
                    target_bits,
                    desc_ptr: 0,
                    desc_len,
                }),
                write_back: StagedWriteBack::None,
                immediate_error: None,
            }
        }
        other => PreparedQuery {
            relocated: HostWorldQuery::Physics2D(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}
