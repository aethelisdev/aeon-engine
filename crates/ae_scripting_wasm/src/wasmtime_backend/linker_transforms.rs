// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Transform, batch-transform, and physics C-ABI import bindings for `WasmtimeBackend`.

use super::instance::WasmtimeStoreState;
use super::linker::{await_i32, await_i64, await_world_query, bind_vec3_mut, caller_memory};
use crate::abi_contract::AEON_IMPORT_MODULE;
use crate::host_dispatch::{HostWorldQuery, Vec3CommandKind};
use crate::types::WASM_TICK_ALL;
use wasmtime::{Caller, Error, Linker};

/// Binds spatial hierarchy, batch transform exchange, and Rapier3D physics imports.
pub fn bind(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    bind_transforms_and_batch(linker)?;
    bind_physics(linker)
}

fn bind_transforms_and_batch(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    bind_vec3_mut(linker, "ae_set_position", Vec3CommandKind::SetPosition)?;
    bind_vec3_mut(linker, "ae_translate", Vec3CommandKind::Translate)?;
    bind_vec3_mut(linker, "ae_set_scale", Vec3CommandKind::SetScale)?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_rotation_quat",
            |mut caller: Caller<'_, WasmtimeStoreState>,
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
            |mut caller: Caller<'_, WasmtimeStoreState>,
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
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_look_at",
            |caller, (entity_bits, tx, ty, tz, ux, uy, uz): (u64, f32, f32, f32, f32, f32, f32)| {
                Box::new(async move {
                    let _ = await_world_query(
                        caller,
                        HostWorldQuery::LookAt {
                            entity_bits,
                            target: [tx, ty, tz],
                            up_hint: [ux, uy, uz],
                        },
                    )
                    .await;
                })
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_parent",
            |mut caller: Caller<'_, WasmtimeStoreState>, child_bits: u64, parent_bits: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_reparent(child_bits, parent_bits);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_position",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetPosition {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_world_position",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetWorldPosition {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_rotation_quat",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetRotationQuat {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_scale",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetScale {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_parent",
            |caller, (entity_bits,): (u64,)| {
                Box::new(await_i64(caller, HostWorldQuery::GetParent { entity_bits }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_children",
            |caller, (entity_bits, out_ptr, out_cap): (u64, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetChildren {
                        entity_bits,
                        out_ptr,
                        out_cap,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_batch_get_transforms",
            |caller, (ids_ptr, out_ptr, count): (i32, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::BatchGetTransforms {
                        ids_ptr,
                        out_ptr,
                        count,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_set_transforms",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                let mem = caller_memory(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_transforms(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_batch_get_velocities",
            |caller, (ids_ptr, out_ptr, count): (i32, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::BatchGetVelocities {
                        ids_ptr,
                        out_ptr,
                        count,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_batch_set_velocities",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, Error> {
                let mem = caller_memory(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_velocities(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_physics(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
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
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_linear_velocity",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetLinearVelocity {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_physics_raycast",
            |caller,
             (
                ox,
                oy,
                oz,
                dx,
                dy,
                dz,
                max_dist,
                exclude_entity_bits,
                exclude_sensors,
                out_hit_ptr,
            ): (f32, f32, f32, f32, f32, f32, f32, u64, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::PhysicsRaycast {
                        origin: [ox, oy, oz],
                        direction: [dx, dy, dz],
                        max_dist,
                        exclude_entity_bits,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_physics_overlap_sphere",
            |caller,
             (cx, cy, cz, radius, exclude_sensors, out_ptr, out_cap): (
                f32,
                f32,
                f32,
                f32,
                i32,
                i32,
                i32,
            )| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::PhysicsOverlapSphere {
                        center: [cx, cy, cz],
                        radius,
                        exclude_sensors: exclude_sensors != 0,
                        out_ptr,
                        out_cap,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_tick_hooks",
            |mut caller: Caller<'_, WasmtimeStoreState>, mask: i32| {
                let clamped = (mask.max(0) as u32 & u32::from(WASM_TICK_ALL)) as u8;
                caller.data_mut().tick_mask = clamped;
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}