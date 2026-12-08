// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Animator parameter, curve, state query, montage, and motion-warping `"aeon"` C-ABI bindings
//! for `WasmtimeBackend`.

use super::instance::WasmtimeStoreState;
use super::linker::{await_f32, await_i32};
use crate::abi_contract::AEON_IMPORT_MODULE;
use crate::host_dispatch::HostWorldQuery;
use wasmtime::{Caller, Linker};

/// Binds animator parameter/montage/warp controls and synchronous curve/state queries.
pub fn bind(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    bind_writes(linker)?;
    bind_queries(linker)
}

fn bind_writes(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_set_bool",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             param_sym: u32,
             val: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_bool(entity_bits, param_sym, val != 0);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_set_int",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             param_sym: u32,
             val: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_int(entity_bits, param_sym, val);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_set_float",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             param_sym: u32,
             val: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_float(entity_bits, param_sym, val);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_set_trigger",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, param_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_trigger(entity_bits, param_sym);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_reset_trigger",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, param_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_reset_trigger(entity_bits, param_sym);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_montage_play",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             montage_sym: u32,
             section_sym: u32,
             play_rate: f32| {
                caller.data_mut().host.queue_montage_play(
                    entity_bits,
                    montage_sym,
                    section_sym,
                    play_rate,
                );
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_montage_jump_to_section",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             montage_sym: u32,
             section_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_montage_jump(entity_bits, montage_sym, section_sym);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_montage_set_next_section",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             montage_sym: u32,
             from_sym: u32,
             next_sym: u32| {
                caller.data_mut().host.queue_montage_next(
                    entity_bits,
                    montage_sym,
                    from_sym,
                    next_sym,
                );
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_montage_stop",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             montage_sym: u32,
             blend_out: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_montage_stop(entity_bits, montage_sym, blend_out);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_set_warp_target",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             target_sym: u32,
             px: f32,
             py: f32,
             pz: f32,
             qx: f32,
             qy: f32,
             qz: f32,
             qw: f32| {
                caller.data_mut().host.queue_anim_set_warp_target(
                    entity_bits,
                    target_sym,
                    [px, py, pz],
                    [qx, qy, qz, qw],
                );
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_anim_clear_warp_target",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, target_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_clear_warp_target(entity_bits, target_sym);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn bind_queries(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_anim_get_bool",
            |caller: Caller<'_, WasmtimeStoreState>, (entity_bits, name_sym): (u64, u32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::AnimGetBool {
                        entity_bits,
                        name_sym,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_anim_get_int",
            |caller: Caller<'_, WasmtimeStoreState>, (entity_bits, name_sym): (u64, u32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::AnimGetInt {
                        entity_bits,
                        name_sym,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_anim_get_float",
            |caller: Caller<'_, WasmtimeStoreState>, (entity_bits, name_sym): (u64, u32)| {
                Box::new(await_f32(
                    caller,
                    HostWorldQuery::AnimGetFloat {
                        entity_bits,
                        name_sym,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_anim_get_curve",
            |caller: Caller<'_, WasmtimeStoreState>, (entity_bits, name_sym): (u64, u32)| {
                Box::new(await_f32(
                    caller,
                    HostWorldQuery::AnimGetCurve {
                        entity_bits,
                        name_sym,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_anim_is_in_state",
            |caller: Caller<'_, WasmtimeStoreState>,
             (entity_bits, layer_id, state_sym): (u64, u32, u32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::AnimIsInState {
                        entity_bits,
                        layer_id,
                        state_sym,
                    },
                ))
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}