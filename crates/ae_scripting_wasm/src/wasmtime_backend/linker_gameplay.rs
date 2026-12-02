// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Component, spawning, input, signal/timer, cross-script call, and debug C-ABI bindings
//! for `WasmtimeBackend`.

use super::instance::WasmtimeStoreState;
use super::linker::{await_f32, await_i32, await_i64, caller_memory};
use crate::abi_contract::AEON_IMPORT_MODULE;
use crate::host_dispatch::HostWorldQuery;
use crate::host_dispatch::buffers::GuestLogRequest;
use wasmtime::{Caller, Error, Linker};

/// Binds components, prefab/entity spawning, input, signals, timers, and debug calls.
pub fn bind(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    bind_components_and_audio(linker)?;
    bind_spawning_and_queries(linker)?;
    bind_input_signals_timers_and_debug(linker)
}

fn bind_components_and_audio(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_visible",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, visible: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_set_visible(entity_bits, visible != 0);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_light_params",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             r: f32,
             g: f32,
             b: f32,
             intensity: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_light_params(entity_bits, [r, g, b], intensity);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_light_params",
            |caller, (entity_bits, out_ptr): (u64, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetLightParams {
                        entity_bits,
                        out_ptr,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_pbr_params",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             r: f32,
             g: f32,
             b: f32,
             a: f32,
             metallic: f32,
             roughness: f32,
             er: f32,
             eg: f32,
             eb: f32,
             emissive_intensity: f32| {
                caller.data_mut().host.queue_pbr_params(
                    entity_bits,
                    [r, g, b, a],
                    metallic,
                    roughness,
                    [er, eg, eb],
                    emissive_intensity,
                );
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_camera_fov",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, fov_y: f32| {
                caller.data_mut().host.queue_camera_fov(entity_bits, fov_y);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_camera_fov",
            |caller, (entity_bits,): (u64,)| {
                Box::new(await_f32(
                    caller,
                    HostWorldQuery::GetCameraFov { entity_bits },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_ui_text",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             entity_bits: u64,
             ptr: i32,
             len: i32|
             -> Result<(), Error> {
                let mem = caller_memory(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_guest_ui_text(
                    bytes,
                    entity_bits,
                    ptr,
                    len,
                    state.limits.max_string_bytes,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_ui_progress",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64, value: f32| {
                caller.data_mut().host.queue_ui_progress(entity_bits, value);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_play_audio",
            |mut caller: Caller<'_, WasmtimeStoreState>, clip_sym: u32, volume: f32, pitch: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_play_audio(clip_sym, volume, pitch);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_emit_named_event",
            |mut caller: Caller<'_, WasmtimeStoreState>, event_sym: u32, payload_f32: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_named_event(event_sym, payload_f32);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_cursor_locked",
            |mut caller: Caller<'_, WasmtimeStoreState>, locked: i32| {
                caller.data_mut().host.queue_cursor_locked(locked != 0);
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_spawning_and_queries(linker: &mut Linker<WasmtimeStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_intern",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             ptr: i32,
             len: i32|
             -> Result<u32, Error> {
                let mem = caller_memory(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .intern_guest_symbol(bytes, ptr, len, state.limits.max_string_bytes))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_alive",
            |caller, (entity_bits,): (u64,)| {
                Box::new(await_i32(caller, HostWorldQuery::IsAlive { entity_bits }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(AEON_IMPORT_MODULE, "ae_spawn_empty", |caller, (): ()| {
            Box::new(await_i64(caller, HostWorldQuery::SpawnEmpty))
        })
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_spawn_prefab",
            |caller, (path_sym, x, y, z): (u32, f32, f32, f32)| {
                Box::new(await_i64(
                    caller,
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: None,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_instantiate_prefab",
            |caller, (path_sym, x, y, z, qx, qy, qz, qw): (u32, f32, f32, f32, f32, f32, f32, f32)| {
                Box::new(await_i64(
                    caller,
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: Some([qx, qy, qz, qw]),
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_despawn",
            |mut caller: Caller<'_, WasmtimeStoreState>, entity_bits: u64| {
                caller.data_mut().host.queue_despawn(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(AEON_IMPORT_MODULE, "ae_find_player", |caller, (): ()| {
            Box::new(await_i64(caller, HostWorldQuery::FindPlayer))
        })
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_find_by_guid",
            |caller, (guid_lo, guid_hi): (u64, u64)| {
                Box::new(await_i64(
                    caller,
                    HostWorldQuery::FindByGuid { guid_lo, guid_hi },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_find_by_tag",
            |caller, (tag_sym, out_ptr, out_cap): (u32, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::FindByTag {
                        tag_sym,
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
            "ae_get_script_property",
            |caller, (entity_bits, prop_sym, out_ptr, out_cap): (u64, u32, i32, i32)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::GetScriptProperty {
                        entity_bits,
                        prop_sym,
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
            "ae_call_script",
            |caller,
             (target_entity_bits, script_sym, fn_sym, payload_ptr, payload_len): (
                u64,
                u32,
                u32,
                i32,
                i32,
            )| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::CallScript {
                        target_entity_bits,
                        script_sym,
                        fn_sym,
                        payload_ptr,
                        payload_len,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_input_signals_timers_and_debug(
    linker: &mut Linker<WasmtimeStoreState>,
) -> Result<(), String> {
    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_action_pressed",
            |caller, (action_sym,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::QueryAction {
                        action_sym,
                        mode: 0,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_action_just_pressed",
            |caller, (action_sym,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::QueryAction {
                        action_sym,
                        mode: 1,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_action_just_released",
            |caller, (action_sym,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::QueryAction {
                        action_sym,
                        mode: 2,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_get_axis",
            |caller, (axis_sym,): (u32,)| {
                Box::new(await_f32(caller, HostWorldQuery::GetAxis { axis_sym }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_key_pressed",
            |caller, (key_code,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::QueryKey {
                        key_code,
                        just_pressed: false,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_key_just_pressed",
            |caller, (key_code,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::QueryKey {
                        key_code,
                        just_pressed: true,
                    },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap_async(
            AEON_IMPORT_MODULE,
            "ae_is_mouse_button_pressed",
            |caller, (button_code,): (u32,)| {
                Box::new(await_i32(
                    caller,
                    HostWorldQuery::IsMouseButtonPressed { button_code },
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_send_signal",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             target_bits: u64,
             signal_sym: u32,
             p0: f32,
             p1: f32,
             p2: f32,
             p3: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_signal(target_bits, signal_sym, [p0, p1, p2, p3]);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_subscribe_signal",
            |mut caller: Caller<'_, WasmtimeStoreState>, signal_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .set_signal_subscription(signal_sym, true);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_unsubscribe_signal",
            |mut caller: Caller<'_, WasmtimeStoreState>, signal_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .set_signal_subscription(signal_sym, false);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_schedule_timer",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             timer_sym: u32,
             delay_sec: f32,
             repeat: i32| {
                caller
                    .data_mut()
                    .host
                    .schedule_timer(timer_sym, delay_sec, repeat != 0);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_cancel_timer",
            |mut caller: Caller<'_, WasmtimeStoreState>, timer_sym: u32| {
                caller.data_mut().host.cancel_timer(timer_sym);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_debug_draw_line",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             sx: f32,
             sy: f32,
             sz: f32,
             ex: f32,
             ey: f32,
             ez: f32,
             r: f32,
             g: f32,
             b: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_debug_line([sx, sy, sz], [ex, ey, ez], [r, g, b]);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_debug_draw_sphere",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             cx: f32,
             cy: f32,
             cz: f32,
             radius: f32,
             r: f32,
             g: f32,
             b: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_debug_sphere([cx, cy, cz], radius, [r, g, b]);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_log_at",
            |mut caller: Caller<'_, WasmtimeStoreState>,
             level: i32,
             msg_ptr: i32,
             msg_len: i32,
             file_ptr: i32,
             file_len: i32,
             line: u32|
             -> Result<(), Error> {
                let mem = caller_memory(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.emit_guest_log_at(
                    bytes,
                    GuestLogRequest {
                        level_raw: level,
                        msg_ptr,
                        msg_len,
                        file_ptr,
                        file_len,
                        line,
                    },
                    state.limits.max_string_bytes,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}