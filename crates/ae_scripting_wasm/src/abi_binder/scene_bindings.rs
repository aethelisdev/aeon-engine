// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous `"aeon"` C-ABI scene lifecycle and session write bindings shared identically
//! across `Wasmi` and `Wasmtime` with lossless `i64` handles and operation IDs.

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_scene {
    ($l:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $caller_mem:path) => {{
        let l = $l;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_set_active",
            |mut caller: $caller_ty<'_, $state_ty>, handle: i64| -> i32 {
                caller.data_mut().host.queue_scene_set_active(handle)
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_allow_activation",
            |mut caller: $caller_ty<'_, $state_ty>, op_id: i64, allow: i32| -> i32 {
                caller
                    .data_mut()
                    .host
                    .queue_scene_allow_activation(op_id, allow != 0)
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_cancel",
            |mut caller: $caller_ty<'_, $state_ty>, op_id: i64| -> i32 {
                caller.data_mut().host.queue_scene_cancel(op_id)
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_dont_destroy_on_load",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| -> i32 {
                caller
                    .data_mut()
                    .host
                    .queue_scene_set_persistent(entity_bits, true, true)
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_set_persistent",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             persist: i32,
             unique_by_guid: i32|
             -> i32 {
                caller.data_mut().host.queue_scene_set_persistent(
                    entity_bits,
                    persist != 0,
                    unique_by_guid != 0,
                )
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_scene_move_entity",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, handle: i64| -> i32 {
                caller
                    .data_mut()
                    .host
                    .queue_scene_move_entity(entity_bits, handle)
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_session_clear",
            |mut caller: $caller_ty<'_, $state_ty>| {
                caller.data_mut().host.queue_session_clear();
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_session_remove",
            |mut caller: $caller_ty<'_, $state_ty>,
             key_ptr: i32,
             key_len: i32|
             -> Result<i32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state.host.queue_session_remove(
                    bytes,
                    key_ptr,
                    key_len,
                    state.limits.max_string_bytes,
                ))
            },
        )
        .map_err(|e| e.to_string())?;

        for (name, travel) in [
            ("ae_session_set_bool", false),
            ("ae_scene_set_travel_bool", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      value: i32|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_bool(
                        bytes,
                        key_ptr,
                        key_len,
                        value != 0,
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        for (name, travel) in [
            ("ae_session_set_int", false),
            ("ae_scene_set_travel_int", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      value: i64|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_int(
                        bytes,
                        key_ptr,
                        key_len,
                        value,
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        for (name, travel) in [
            ("ae_session_set_float", false),
            ("ae_scene_set_travel_float", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      value: f64|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_float(
                        bytes,
                        key_ptr,
                        key_len,
                        value,
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        for (name, travel) in [
            ("ae_session_set_vec3", false),
            ("ae_scene_set_travel_vec3", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      x: f32,
                      y: f32,
                      z: f32|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_vec3(
                        bytes,
                        key_ptr,
                        key_len,
                        [x, y, z],
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        for (name, travel) in [
            ("ae_session_set_string", false),
            ("ae_scene_set_travel_string", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      val_ptr: i32,
                      val_len: i32|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_string(
                        bytes,
                        (key_ptr, key_len),
                        (val_ptr, val_len),
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        for (name, travel) in [
            ("ae_session_set_bytes", false),
            ("ae_scene_set_travel_bytes", true),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      key_ptr: i32,
                      key_len: i32,
                      val_ptr: i32,
                      val_len: i32|
                      -> Result<i32, $err_ty> {
                    let mem = $caller_mem(&mut caller)?;
                    let (bytes, state) = mem.data_and_store_mut(&mut caller);
                    Ok(state.host.queue_scene_kv_bytes(
                        bytes,
                        (key_ptr, key_len),
                        (val_ptr, val_len),
                        travel,
                        state.limits.max_string_bytes,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        }

        Ok::<(), String>(())
    }};
}
