// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe unaligned `from_le_bytes` decoder for the 100-byte `WasmJointAttachDescV1` C-ABI
//! descriptor, `snprintf`-style overlap buffer writer, and dynamic joint token allocator.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use crate::abi_contract::{read_guest_bytes, write_guest_pod};
use ae_ecs::Entity;
use ae_scripting::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, Physics2DReadCache, Physics2DScriptCommand,
    ScriptLogLevel, ScriptReadView, allocate_dynamic_joint_token,
};

/// Exact byte length of `WasmJointAttachDescV1`.
pub const WASM_JOINT_DESC_V1_BYTES: usize = 100;
/// `flags` bit indicating `local_anchor_b` is explicitly provided (`1 << 0`).
pub const WASM_JOINT_FLAG_LOCAL_ANCHOR_B: u32 = 1 << 0;
/// `flags` bit indicating `break_force` is explicitly provided (`1 << 1`).
pub const WASM_JOINT_FLAG_BREAK_FORCE: u32 = 1 << 1;
/// `flags` bit indicating `break_torque` is explicitly provided (`1 << 2`).
pub const WASM_JOINT_FLAG_BREAK_TORQUE: u32 = 1 << 2;
/// `flags` bit indicating angular/distance limits (`1 << 3`).
pub const WASM_JOINT_FLAG_LIMITS: u32 = 1 << 3;
/// `flags` bit indicating motor parameters (`1 << 4`).
pub const WASM_JOINT_FLAG_MOTOR: u32 = 1 << 4;
/// `flags` bit indicating `[min_dist, max_dist]` bounds (`1 << 5`).
pub const WASM_JOINT_FLAG_DISTANCE_BOUNDS: u32 = 1 << 5;
/// `flags` bit indicating spring (`rest_length`, `frequency`, `damping_ratio`) (`1 << 6`).
pub const WASM_JOINT_FLAG_SPRING: u32 = 1 << 6;
/// `flags` bit indicating `target_point` + `max_force` (`1 << 7`).
pub const WASM_JOINT_FLAG_TARGET_POINT: u32 = 1 << 7;

const VALID_V1_FLAGS_MASK: u32 = 0xFF;

fn read_u32_le(raw: &[u8], offset: usize) -> u32 {
    let bytes: [u8; 4] = [
        raw[offset],
        raw[offset + 1],
        raw[offset + 2],
        raw[offset + 3],
    ];
    u32::from_le_bytes(bytes)
}

fn read_f32_le(raw: &[u8], offset: usize) -> f32 {
    let bytes: [u8; 4] = [
        raw[offset],
        raw[offset + 1],
        raw[offset + 2],
        raw[offset + 3],
    ];
    f32::from_le_bytes(bytes)
}

fn read_vec2_le(raw: &[u8], offset: usize) -> Result<[f32; 2], &'static str> {
    let x = read_f32_le(raw, offset);
    let y = read_f32_le(raw, offset + 4);
    if !x.is_finite() || !y.is_finite() {
        return Err("non-finite anchor/target coordinate in WasmJointAttachDescV1");
    }
    Ok([x, y])
}

/// Validates and decodes the 100-byte `WasmJointAttachDescV1` descriptor from guest linear memory
/// using byte-wise `from_le_bytes` (zero unsafe pointer casts).
pub fn parse_wasm_joint_attach_desc_v1(
    mem: &[u8],
    desc_ptr: i32,
    desc_len: i32,
) -> Result<DynamicJointScriptSpec2D, &'static str> {
    if desc_len != WASM_JOINT_DESC_V1_BYTES as i32 {
        return Err("WasmJointAttachDescV1 invalid desc_len (expected 100 bytes)");
    }
    let raw = read_guest_bytes(mem, desc_ptr, desc_len, WASM_JOINT_DESC_V1_BYTES)?;
    let version = read_u32_le(raw, 0);
    if version != 1 {
        return Err("WasmJointAttachDescV1 unsupported version (expected 1)");
    }
    let kind = DynamicJointKind2D::from_u32(read_u32_le(raw, 4))
        .ok_or("WasmJointAttachDescV1 unknown joint kind")?;
    let flags = read_u32_le(raw, 8);
    if (flags & !VALID_V1_FLAGS_MASK) != 0 {
        return Err("WasmJointAttachDescV1 contains unrecognized flag bits");
    }
    let auto_anchor = read_u32_le(raw, 12) != 0;
    let collide_connected = read_u32_le(raw, 16) != 0;
    let enable_limits = read_u32_le(raw, 20) != 0 || (flags & WASM_JOINT_FLAG_LIMITS) != 0;
    let enable_motor = read_u32_le(raw, 24) != 0 || (flags & WASM_JOINT_FLAG_MOTOR) != 0;

    let local_anchor_a = read_vec2_le(raw, 28)?;
    let local_anchor_b = if (flags & WASM_JOINT_FLAG_LOCAL_ANCHOR_B) != 0 {
        read_vec2_le(raw, 36)?
    } else {
        [0.0, 0.0]
    };
    let target_point =
        if (flags & WASM_JOINT_FLAG_TARGET_POINT) != 0 || kind == DynamicJointKind2D::Target {
            read_vec2_le(raw, 44)?
        } else {
            [0.0, 0.0]
        };

    let break_force = if (flags & WASM_JOINT_FLAG_BREAK_FORCE) != 0 {
        let bf = read_f32_le(raw, 52);
        if !bf.is_finite() || bf <= 0.0 {
            return Err("HAS_BREAK_FORCE set with non-positive or non-finite break_force");
        }
        Some(bf)
    } else {
        None
    };

    let break_torque = if (flags & WASM_JOINT_FLAG_BREAK_TORQUE) != 0 {
        let bt = read_f32_le(raw, 56);
        if !bt.is_finite() || bt <= 0.0 {
            return Err("HAS_BREAK_TORQUE set with non-positive or non-finite break_torque");
        }
        Some(bt)
    } else {
        None
    };

    let lower_rad = read_f32_le(raw, 60);
    let upper_rad = read_f32_le(raw, 64);
    if enable_limits && (!lower_rad.is_finite() || !upper_rad.is_finite() || lower_rad > upper_rad)
    {
        return Err("Invalid Revolute limits (lower_rad must be finite and <= upper_rad)");
    }

    let motor_speed = read_f32_le(raw, 68);
    let max_motor_torque = read_f32_le(raw, 72);
    if enable_motor
        && (!motor_speed.is_finite() || !max_motor_torque.is_finite() || max_motor_torque < 0.0)
    {
        return Err("Invalid motor speed or negative/non-finite max_motor_torque");
    }

    let (min_distance, max_distance) = if (flags & WASM_JOINT_FLAG_DISTANCE_BOUNDS) != 0 {
        let mn = read_f32_le(raw, 76);
        let mx = read_f32_le(raw, 80);
        if !mn.is_finite() || !mx.is_finite() || mn < 0.0 || mn > mx {
            return Err("Invalid Distance bounds (0 <= min_dist <= max_dist required)");
        }
        (Some(mn), Some(mx))
    } else {
        (None, None)
    };

    let frequency = read_f32_le(raw, 84);
    let damping_ratio = read_f32_le(raw, 88);
    let rest_length = read_f32_le(raw, 92);
    let max_force = read_f32_le(raw, 96);

    if (flags & WASM_JOINT_FLAG_SPRING) != 0 || kind == DynamicJointKind2D::Spring {
        if !rest_length.is_finite() || rest_length < 0.0 {
            return Err("Invalid Spring rest_length (expected finite >= 0.0)");
        }
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err("Invalid Spring frequency (expected finite > 0.0)");
        }
        if !damping_ratio.is_finite() || damping_ratio < 0.0 {
            return Err("Invalid Spring damping_ratio (expected finite >= 0.0)");
        }
    }
    if (flags & WASM_JOINT_FLAG_TARGET_POINT) != 0 || kind == DynamicJointKind2D::Target {
        if !max_force.is_finite() || max_force <= 0.0 {
            return Err("Invalid Target max_force (expected finite > 0.0)");
        }
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err("Invalid Target frequency (expected finite > 0.0)");
        }
        if !damping_ratio.is_finite() || damping_ratio < 0.0 {
            return Err("Invalid Target damping_ratio (expected finite >= 0.0)");
        }
    }

    Ok(DynamicJointScriptSpec2D {
        kind,
        local_anchor_a,
        local_anchor_b,
        target_point,
        auto_anchor,
        collide_connected,
        break_force,
        break_torque,
        enable_limits,
        lower_rad,
        upper_rad,
        enable_motor,
        motor_speed,
        max_motor_torque,
        min_distance,
        max_distance,
        rest_length,
        frequency: if frequency.is_finite() && frequency > 0.0 {
            frequency
        } else {
            6.0
        },
        damping_ratio: if damping_ratio.is_finite() && damping_ratio >= 0.0 {
            damping_ratio
        } else {
            0.7
        },
        max_force: if max_force.is_finite() && max_force > 0.0 {
            max_force
        } else {
            1000.0
        },
    })
}

/// Validates guest descriptor, allocates a deterministic 60-bit slot token, updates lane shadow,
/// and queues `AttachDynamicJoint2D` onto `host_buf`. Returns `0` on rejection.
pub(super) fn resolve_attach_dynamic_joint(
    owner_bits: u64,
    target_bits: u64,
    desc_ptr: i32,
    desc_len: i32,
    mem: &[u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
) -> HostQueryResult {
    let spec = match parse_wasm_joint_attach_desc_v1(mem, desc_ptr, desc_len) {
        Ok(s) => s,
        Err(err) => {
            host_buf.push_log_message(ScriptLogLevel::Error, err);
            return HostQueryResult::I64(0);
        }
    };
    if Entity::from_bits(owner_bits).is_none() {
        return HostQueryResult::I64(0);
    }
    let cache = read.extensions.and_then(|e| e.get::<Physics2DReadCache>());
    let token = allocate_dynamic_joint_token(
        owner_bits,
        target_bits,
        read.self_lane_idx,
        cache,
        &mut host_buf.physics_2d_shadow,
    );
    if token == 0 {
        return HostQueryResult::I64(0);
    }
    let cmd = Physics2DScriptCommand::AttachDynamicJoint2D {
        owner_bits,
        target_bits,
        slot_token: token,
        spec,
    };
    host_buf.physics_2d_shadow.record_command(&cmd);
    host_buf.push_ext_cmd(cmd);
    HostQueryResult::I64(i64::try_from(token).unwrap_or(0))
}

/// `snprintf`-style overlap buffer writer returning total match count (`-1` invalid cap, `-2` OOB).
pub(super) fn write_overlap_u64_snprintf(
    mem: &mut [u8],
    out_ptr: i32,
    out_cap: i32,
    ids: &mut Vec<u64>,
) -> HostQueryResult {
    ids.sort_unstable();
    ids.dedup();
    let Ok(cap) = usize::try_from(out_cap) else {
        return HostQueryResult::I32(-1);
    };
    let Ok(start) = usize::try_from(out_ptr) else {
        return HostQueryResult::I32(-2);
    };
    let Some(byte_cap) = cap.checked_mul(8) else {
        return HostQueryResult::I32(-2);
    };
    let Some(end) = start.checked_add(byte_cap) else {
        return HostQueryResult::I32(-2);
    };
    if end > mem.len() {
        return HostQueryResult::I32(-2);
    }

    let write_count = ids.len().min(cap);
    let mut cursor = out_ptr;
    for &id in &ids[..write_count] {
        if write_guest_pod(mem, cursor, &id).is_err() {
            return HostQueryResult::I32(-2);
        }
        cursor = cursor.saturating_add(8);
    }
    HostQueryResult::I32(i32::try_from(ids.len()).unwrap_or(i32::MAX))
}

#[inline]
const fn is_finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

pub(super) fn filter_with_sensor_mode(
    layer_mask: u32,
    exclude_entity: u64,
    sensor_mode: i32,
) -> Option<ae_scripting::Physics2DQueryFilter> {
    let mode_u8 = u8::try_from(sensor_mode).ok()?;
    if !ae_scripting::is_valid_sensor_mode(mode_u8) {
        return None;
    }
    let use_triggers = match mode_u8 {
        ae_scripting::QUERY_SOLIDS_ONLY => Some(false),
        ae_scripting::QUERY_ALL | ae_scripting::QUERY_SENSORS_ONLY => Some(true),
        _ => None,
    };
    Some(ae_scripting::Physics2DQueryFilter {
        layer_mask,
        use_triggers,
        sensor_mode: Some(mode_u8),
        exclude_entity_bits: (exclude_entity != 0).then_some(exclude_entity),
        ..ae_scripting::Physics2DQueryFilter::default()
    })
}

#[derive(Clone, Copy)]
pub(super) struct OverlapOutputTarget {
    pub layer_mask: u32,
    pub sensor_mode: i32,
    pub exclude_entity: u64,
    pub out_ptr: i32,
    pub out_cap: i32,
}

fn resolve_overlap_with<F>(
    cache: Option<&Physics2DReadCache>,
    mem: &mut [u8],
    target: OverlapOutputTarget,
    query_fn: F,
) -> HostQueryResult
where
    F: FnOnce(
        &dyn ae_scripting::Physics2DQueryBackend,
        ae_scripting::Physics2DQueryFilter,
    ) -> Vec<ae_scripting::Physics2DOverlapHit>,
{
    let Some(filter) =
        filter_with_sensor_mode(target.layer_mask, target.exclude_entity, target.sensor_mode)
    else {
        return HostQueryResult::I32(-1);
    };
    let mut ids: Vec<u64> = cache
        .and_then(|c| c.query_backend())
        .map(|b| query_fn(b, filter))
        .unwrap_or_default()
        .into_iter()
        .map(|h| h.collider_entity_bits)
        .collect();
    write_overlap_u64_snprintf(mem, target.out_ptr, target.out_cap, &mut ids)
}

pub(super) fn resolve_overlap_point(
    cache: Option<&Physics2DReadCache>,
    mem: &mut [u8],
    point: [f32; 2],
    target: OverlapOutputTarget,
) -> HostQueryResult {
    if !is_finite2(point) {
        return HostQueryResult::I32(-1);
    }
    resolve_overlap_with(cache, mem, target, |b, f| b.overlap_point_2d(point, f))
}

pub(super) fn resolve_overlap_circle(
    cache: Option<&Physics2DReadCache>,
    mem: &mut [u8],
    center: [f32; 2],
    radius: f32,
    target: OverlapOutputTarget,
) -> HostQueryResult {
    if !is_finite2(center) || !radius.is_finite() || radius < 0.0 {
        return HostQueryResult::I32(-1);
    }
    resolve_overlap_with(cache, mem, target, |b, f| {
        b.overlap_circle_2d(center, radius, f)
    })
}

pub(super) fn resolve_overlap_box(
    cache: Option<&Physics2DReadCache>,
    mem: &mut [u8],
    center: [f32; 2],
    half_extents: [f32; 2],
    angle_rad: f32,
    target: OverlapOutputTarget,
) -> HostQueryResult {
    if !is_finite2(center)
        || !is_finite2(half_extents)
        || half_extents[0] < 0.0
        || half_extents[1] < 0.0
        || !angle_rad.is_finite()
    {
        return HostQueryResult::I32(-1);
    }
    resolve_overlap_with(cache, mem, target, |b, f| {
        b.overlap_box_2d(center, half_extents, angle_rad, f)
    })
}

pub(super) fn resolve_overlap_capsule(
    cache: Option<&Physics2DReadCache>,
    mem: &mut [u8],
    p0: [f32; 2],
    p1: [f32; 2],
    radius: f32,
    target: OverlapOutputTarget,
) -> HostQueryResult {
    if !is_finite2(p0) || !is_finite2(p1) || !radius.is_finite() || radius < 0.0 {
        return HostQueryResult::I32(-1);
    }
    resolve_overlap_with(cache, mem, target, |b, f| {
        b.overlap_capsule_2d(p0, p1, radius, f)
    })
}
