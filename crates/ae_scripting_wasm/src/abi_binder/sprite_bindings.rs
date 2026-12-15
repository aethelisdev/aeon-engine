// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous `"aeon"` C-ABI `SpriteRenderer` write bindings shared across `Wasmi` and `Wasmtime`.

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_sprite {
    ($l:expr, $caller_ty:ident, $state_ty:ty) => {{
        let l = $l;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_enabled",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, enabled: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_enabled(entity_bits, enabled != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_size",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, w: f32, h: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_size(entity_bits, [w, h]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_draw_mode",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             mode: i32,
             left: f32,
             bottom: f32,
             right: f32,
             top: f32| {
                caller.data_mut().host.queue_sprite_set_draw_mode(
                    entity_bits,
                    mode,
                    [left, bottom, right, top],
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_tint",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             r: f32,
             g: f32,
             b: f32,
             a: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_tint(entity_bits, [r, g, b, a]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_flip_x",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, flip_x: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_flip_x(entity_bits, flip_x != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_flip_y",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, flip_y: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_flip_y(entity_bits, flip_y != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_flip",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, flip_x: i32, flip_y: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_flip(entity_bits, flip_x != 0, flip_y != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_sorting_layer",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, layer: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_sorting_layer(entity_bits, layer);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_order_in_layer",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, order: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_order_in_layer(entity_bits, order);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_sorting",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, layer: i32, order: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_sorting(entity_bits, layer, order);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_sprite_set_uv_rect",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             u0: f32,
             v0: f32,
             u1: f32,
             v1: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_sprite_set_uv_rect(entity_bits, [u0, v0, u1, v1]);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}
