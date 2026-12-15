// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single canonical table of all synchronous-world `"aeon"` C-ABI queries compiled uniformly
//! into either `Wasmi` resumable traps (`yield_query`) or `Wasmtime` async fiber waits.

/// Registers every `"aeon"` world/physics/input/script/animator query binding on `Wasmi` or
/// `Wasmtime` from one single table (`0` duplicate query definitions).
#[macro_export]
macro_rules! bind_aeon_query_imports {
    (
        backend: wasmi,
        linker: $linker:expr,
        caller: $caller_ty:ident,
        error: $err_ty:ty,
        state: $state_ty:ty,
        yield_fn: $yield_fn:path
    ) => {{
        $crate::aeon_query_catalog!(@wasmi $linker, $caller_ty, $err_ty, $state_ty, $yield_fn)
    }};
    (
        backend: wasmtime,
        linker: $linker:expr,
        await_unit: $await_unit:path,
        await_i32: $await_i32:path,
        await_i64: $await_i64:path,
        await_f32: $await_f32:path
    ) => {{
        $crate::aeon_query_catalog!(
            @wasmtime $linker, $await_unit, $await_i32, $await_i64, $await_f32
        )
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_query_catalog {
    (@$mode:ident $($rest:tt)+) => {
        $crate::aeon_query_catalog_impl!(
            @$mode $($rest)+ ;
            queries {
                (
                    unit,
                    "ae_look_at",
                    (entity_bits: u64, tx: f32, ty: f32, tz: f32, ux: f32, uy: f32, uz: f32),
                    HostWorldQuery::LookAt {
                        entity_bits,
                        target: [tx, ty, tz],
                        up_hint: [ux, uy, uz],
                    }
                ),
                (i32, "ae_get_position", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetPosition { entity_bits, out_ptr }),
                (i32, "ae_get_world_position", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetWorldPosition { entity_bits, out_ptr }),
                (i32, "ae_get_rotation_quat", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetRotationQuat { entity_bits, out_ptr }),
                (i32, "ae_get_scale", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetScale { entity_bits, out_ptr }),
                (i64, "ae_get_parent", (entity_bits: u64), HostWorldQuery::GetParent { entity_bits }),
                (i32, "ae_get_children", (entity_bits: u64, out_ptr: i32, out_cap: i32), HostWorldQuery::GetChildren { entity_bits, out_ptr, out_cap }),
                (i32, "ae_batch_get_transforms", (ids_ptr: i32, out_ptr: i32, count: i32), HostWorldQuery::BatchGetTransforms { ids_ptr, out_ptr, count }),
                (i32, "ae_batch_get_velocities", (ids_ptr: i32, out_ptr: i32, count: i32), HostWorldQuery::BatchGetVelocities { ids_ptr, out_ptr, count }),
                (i32, "ae_get_linear_velocity", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetLinearVelocity { entity_bits, out_ptr }),
                (
                    i32,
                    "ae_physics_raycast",
                    (ox: f32, oy: f32, oz: f32, dx: f32, dy: f32, dz: f32, max_dist: f32, exclude_entity_bits: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::PhysicsRaycast {
                        origin: [ox, oy, oz],
                        direction: [dx, dy, dz],
                        max_dist,
                        exclude_entity_bits,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    }
                ),
                (
                    i32,
                    "ae_physics_overlap_sphere",
                    (cx: f32, cy: f32, cz: f32, radius: f32, exclude_sensors: i32, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::PhysicsOverlapSphere {
                        center: [cx, cy, cz],
                        radius,
                        exclude_sensors: exclude_sensors != 0,
                        out_ptr,
                        out_cap,
                    }
                ),
                (i32, "ae_get_light_params", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetLightParams { entity_bits, out_ptr }),
                (f32, "ae_get_camera_fov", (entity_bits: u64), HostWorldQuery::GetCameraFov { entity_bits }),
                (i32, "ae_is_alive", (entity_bits: u64), HostWorldQuery::IsAlive { entity_bits }),
                (i64, "ae_spawn_empty", (), HostWorldQuery::SpawnEmpty),
                (
                    i64,
                    "ae_spawn_prefab",
                    (path_sym: u32, x: f32, y: f32, z: f32),
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: None,
                    }
                ),
                (
                    i64,
                    "ae_instantiate_prefab",
                    (path_sym: u32, x: f32, y: f32, z: f32, qx: f32, qy: f32, qz: f32, qw: f32),
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: Some([qx, qy, qz, qw]),
                    }
                ),
                (i64, "ae_find_player", (), HostWorldQuery::FindPlayer),
                (i64, "ae_find_by_guid", (guid_lo: u64, guid_hi: u64), HostWorldQuery::FindByGuid { guid_lo, guid_hi }),
                (i32, "ae_find_by_tag", (tag_sym: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::FindByTag { tag_sym, out_ptr, out_cap }),
                (i32, "ae_get_script_property", (entity_bits: u64, prop_sym: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::GetScriptProperty { entity_bits, prop_sym, out_ptr, out_cap }),
                (i32, "ae_call_script", (target_entity_bits: u64, script_sym: u32, fn_sym: u32, payload_ptr: i32, payload_len: i32), HostWorldQuery::CallScript { target_entity_bits, script_sym, fn_sym, payload_ptr, payload_len }),
                (i32, "ae_is_action_pressed", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 0 }),
                (i32, "ae_is_action_just_pressed", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 1 }),
                (i32, "ae_is_action_just_released", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 2 }),
                (f32, "ae_get_axis", (axis_sym: u32), HostWorldQuery::GetAxis { axis_sym }),
                (i32, "ae_is_key_pressed", (key_code: u32), HostWorldQuery::QueryKey { key_code, just_pressed: false }),
                (i32, "ae_is_key_just_pressed", (key_code: u32), HostWorldQuery::QueryKey { key_code, just_pressed: true }),
                (i32, "ae_is_mouse_button_pressed", (button_code: u32), HostWorldQuery::IsMouseButtonPressed { button_code }),
                (i32, "ae_anim_get_bool", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetBool { entity_bits, name_sym }),
                (i32, "ae_anim_get_int", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetInt { entity_bits, name_sym }),
                (f32, "ae_anim_get_float", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetFloat { entity_bits, name_sym }),
                (f32, "ae_anim_get_curve", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetCurve { entity_bits, name_sym }),
                (i32, "ae_anim_is_in_state", (entity_bits: u64, layer_id: u32, state_sym: u32), HostWorldQuery::AnimIsInState { entity_bits, layer_id, state_sym }),
            }
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_query_catalog_impl {
    (
        @wasmi $linker:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $yield_fn:path ;
        queries { $( ($kind:ident, $name:literal, ($($arg:ident : $aty:ty),*), $query:expr) ),* $(,)? }
    ) => {{
        use $crate::host_dispatch::HostWorldQuery;
        let l = $linker;
        $(
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                $name,
                |_c: $caller_ty<'_, $state_ty>, $($arg: $aty),*| -> Result<$crate::aeon_ret_ty!($kind), $err_ty> {
                    Err($yield_fn($query))
                },
            )
            .map_err(|e| e.to_string())?;
        )*
        Ok::<(), String>(())
    }};
    (
        @wasmtime $linker:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path ;
        queries { $( ($kind:ident, $name:literal, ($($arg:ident : $aty:ty),*), $query:expr) ),* $(,)? }
    ) => {{
        use $crate::host_dispatch::HostWorldQuery;
        let l = $linker;
        $(
            $crate::aeon_bind_wasmtime_one!(
                l, $kind, $name, ($($arg : $aty),*), $query,
                $await_unit, $await_i32, $await_i64, $await_f32
            )?;
        )*
        Ok::<(), String>(())
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_ret_ty {
    (unit) => {
        ()
    };
    (i32) => {
        i32
    };
    (i64) => {
        i64
    };
    (f32) => {
        f32
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_bind_wasmtime_one {
    ($l:expr, unit, $name:literal, (), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async($crate::abi_contract::AEON_IMPORT_MODULE, $name, |caller, (): ()| {
            Box::new($await_unit(caller, $query))
        })
        .map_err(|e| e.to_string())
    };
    ($l:expr, i32, $name:literal, (), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async($crate::abi_contract::AEON_IMPORT_MODULE, $name, |caller, (): ()| {
            Box::new($await_i32(caller, $query))
        })
        .map_err(|e| e.to_string())
    };
    ($l:expr, i64, $name:literal, (), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async($crate::abi_contract::AEON_IMPORT_MODULE, $name, |caller, (): ()| {
            Box::new($await_i64(caller, $query))
        })
        .map_err(|e| e.to_string())
    };
    ($l:expr, f32, $name:literal, (), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async($crate::abi_contract::AEON_IMPORT_MODULE, $name, |caller, (): ()| {
            Box::new($await_f32(caller, $query))
        })
        .map_err(|e| e.to_string())
    };
    ($l:expr, unit, $name:literal, ($($arg:ident : $aty:ty),+), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            $name,
            |caller, ($($arg,)+): ($($aty,)+)| Box::new($await_unit(caller, $query)),
        )
        .map_err(|e| e.to_string())
    };
    ($l:expr, i32, $name:literal, ($($arg:ident : $aty:ty),+), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            $name,
            |caller, ($($arg,)+): ($($aty,)+)| Box::new($await_i32(caller, $query)),
        )
        .map_err(|e| e.to_string())
    };
    ($l:expr, i64, $name:literal, ($($arg:ident : $aty:ty),+), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            $name,
            |caller, ($($arg,)+): ($($aty,)+)| Box::new($await_i64(caller, $query)),
        )
        .map_err(|e| e.to_string())
    };
    ($l:expr, f32, $name:literal, ($($arg:ident : $aty:ty),+), $query:expr, $await_unit:path, $await_i32:path, $await_i64:path, $await_f32:path) => {
        $l.func_wrap_async(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            $name,
            |caller, ($($arg,)+): ($($aty,)+)| Box::new($await_f32(caller, $query)),
        )
        .map_err(|e| e.to_string())
    };
}
