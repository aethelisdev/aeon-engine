// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Transform, batch-transform, and physics C-ABI import bindings for `WasmiBackend`.

use super::instance::WasmiStoreState;
use super::linker::{bind_vec3_mut, caller_memory, yield_query};
use crate::abi_contract::AEON_IMPORT_MODULE;
use crate::host_dispatch::{HostWorldQuery, Vec3CommandKind};
use crate::types::WASM_TICK_ALL;
use wasmi::{Caller, Error, Linker};

/// Binds spatial hierarchy, batch transform exchange, and Rapier3D physics C-ABI imports.
pub fn bind(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    bind_transforms_and_batch(linker)?;
    bind_physics(linker)
}

fn bind_transforms_and_batch(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    bind_vec3_mut(linker, "ae_set_position", Vec3CommandKind::SetPosition)?;
    bind_vec3_mut(linker, "ae_translate", Vec3CommandKind::Translate)?;
    bind_vec3_mut(linker, "ae_set_scale", Vec3CommandKind::SetScale)?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_rotation_quat",
            |mut caller: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             x: f32,
             y: f32,
             z: f32,
             w: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_rotation_quat(entity_bits, [x, y, z, w]);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_rotation_euler",
            |mut caller: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             pitch_deg: f32,
             yaw_deg: f32,
             roll_deg: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_euler_rotation(entity_bits, [pitch_deg, yaw_deg, roll_deg]);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_look_at",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             tx: f32,
             ty: f32,
             tz: f32,
             ux: f32,
             uy: f32,
             uz: f32|
             -> Result<(), Error> {
                Err(yield_query(HostWorldQuery::LookAt {
                    entity_bits,
                    target: [tx, ty, tz],
                    up_hint: [ux, uy, uz],
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_parent",
            |mut caller: Caller<'_, WasmiStoreState>, child_bits: u64, parent_bits: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_reparent(child_bits, parent_bits);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_position",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetPosition {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_world_position",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetWorldPosition {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_rotation_quat",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetRotationQuat {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_scale",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetScale {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_parent",
            |_c: Caller<'_, WasmiStoreState>, entity_bits: u64| -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::GetParent { entity_bits }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_children",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32,
             out_cap: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetChildren {
                    entity_bits,
                    out_ptr,
                    out_cap,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_get_transforms",
            |_c: Caller<'_, WasmiStoreState>,
             ids_ptr: i32,
             out_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::BatchGetTransforms {
                    ids_ptr,
                    out_ptr,
                    count,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_set_transforms",
            |mut caller: Caller<'_, WasmiStoreState>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                let mem = caller_memory(&caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_transforms(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_get_velocities",
            |_c: Caller<'_, WasmiStoreState>,
             ids_ptr: i32,
             out_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::BatchGetVelocities {
                    ids_ptr,
                    out_ptr,
                    count,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_set_velocities",
            |mut caller: Caller<'_, WasmiStoreState>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                let mem = caller_memory(&caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_velocities(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_physics(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    bind_vec3_mut(linker, "ae_set_velocity", Vec3CommandKind::SetVelocity)?;
    bind_vec3_mut(linker, "ae_add_force", Vec3CommandKind::AddForce)?;
    bind_vec3_mut(linker, "ae_apply_impulse", Vec3CommandKind::ApplyImpulse)?;
    bind_vec3_mut(
        linker,
        "ae_set_angular_velocity",
        Vec3CommandKind::SetAngularVelocity,
    )?;
    bind_vec3_mut(linker, "ae_move_character", Vec3CommandKind::MoveCharacter)?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_linear_velocity",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetLinearVelocity {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_physics_raycast",
            |_c: Caller<'_, WasmiStoreState>,
             ox: f32,
             oy: f32,
             oz: f32,
             dx: f32,
             dy: f32,
             dz: f32,
             max_dist: f32,
             exclude_entity_bits: u64,
             exclude_sensors: i32,
             out_hit_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::PhysicsRaycast {
                    origin: [ox, oy, oz],
                    direction: [dx, dy, dz],
                    max_dist,
                    exclude_entity_bits,
                    exclude_sensors: exclude_sensors != 0,
                    out_hit_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_physics_overlap_sphere",
            |_c: Caller<'_, WasmiStoreState>,
             cx: f32,
             cy: f32,
             cz: f32,
             radius: f32,
             exclude_sensors: i32,
             out_ptr: i32,
             out_cap: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::PhysicsOverlapSphere {
                    center: [cx, cy, cz],
                    radius,
                    exclude_sensors: exclude_sensors != 0,
                    out_ptr,
                    out_cap,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_tick_hooks",
            |mut caller: Caller<'_, WasmiStoreState>, mask: i32| {
                let clamped = (mask.max(0) as u32 & u32::from(WASM_TICK_ALL)) as u8;
                caller.data_mut().tick_mask = clamped;
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}