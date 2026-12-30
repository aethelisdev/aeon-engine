// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous `"aeon"` C-ABI `LineRenderer` bindings (including contiguous `ptr/len` slices
//! and fire-and-forget bake commands) shared across `Wasmi` and `Wasmtime`.

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_line {
    ($l:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $caller_mem:path) => {{
        let l = $l;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_enabled",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, enabled: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_enabled(entity_bits, enabled != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_points",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             ptr: i32,
             len: i32|
             -> Result<i32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .queue_line_set_points(bytes, entity_bits, ptr, len))
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_points_2d",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             ptr: i32,
             len: i32,
             z: f32|
             -> Result<i32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .queue_line_set_points_2d(bytes, entity_bits, ptr, len, z))
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_point",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             index: i32,
             x: f32,
             y: f32,
             z: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_point(entity_bits, index, [x, y, z]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_width_multiplier",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, width: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_width_multiplier(entity_bits, width);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_uv_scroll",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, u: f32, v: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_uv_scroll(entity_bits, [u, v]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_emissive_intensity",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, intensity: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_emissive_intensity(entity_bits, intensity);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_closed_loop",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, closed: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_closed_loop(entity_bits, closed != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_set_sorting",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, layer: i32, order: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_set_sorting(entity_bits, layer, order);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_bake_to_model",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, target_entity_bits: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_line_bake_to_model(entity_bits, target_entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_line_bake_to_collider_2d",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, tolerance: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_line_bake_to_collider_2d(entity_bits, tolerance);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}
