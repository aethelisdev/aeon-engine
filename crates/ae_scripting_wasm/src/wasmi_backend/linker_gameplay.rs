// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Component, spawning, input, signal/timer, cross-script call, and debug C-ABI bindings
//! for `WasmiBackend`.

use super::instance::WasmiStoreState;
use super::linker::{caller_memory, yield_query};
use crate::abi_contract::AEON_IMPORT_MODULE;
use crate::host_dispatch::HostWorldQuery;
use crate::host_dispatch::buffers::GuestLogRequest;
use wasmi::{Caller, Error, Linker};

/// Binds components, prefab/entity spawning, input, signals, timers, and debug tools.
pub fn bind(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    bind_components_and_audio(linker)?;
    bind_spawning_and_queries(linker)?;
    bind_input_signals_timers_and_debug(linker)
}

fn bind_components_and_audio(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_visible",
            |mut caller: Caller<'_, WasmiStoreState>, entity_bits: u64, visible: i32| {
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
            |mut caller: Caller<'_, WasmiStoreState>,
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
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_light_params",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             out_ptr: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetLightParams {
                    entity_bits,
                    out_ptr,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_pbr_params",
            |mut caller: Caller<'_, WasmiStoreState>,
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
            |mut caller: Caller<'_, WasmiStoreState>, entity_bits: u64, fov_y: f32| {
                caller.data_mut().host.queue_camera_fov(entity_bits, fov_y);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_camera_fov",
            |_c: Caller<'_, WasmiStoreState>, entity_bits: u64| -> Result<f32, Error> {
                Err(yield_query(HostWorldQuery::GetCameraFov { entity_bits }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_set_ui_text",
            |mut caller: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             ptr: i32,
             len: i32|
             -> Result<(), Error> {
                let mem = caller_memory(&caller)?;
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
            |mut caller: Caller<'_, WasmiStoreState>, entity_bits: u64, value: f32| {
                caller.data_mut().host.queue_ui_progress(entity_bits, value);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_play_audio",
            |mut caller: Caller<'_, WasmiStoreState>, clip_sym: u32, volume: f32, pitch: f32| {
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
            |mut caller: Caller<'_, WasmiStoreState>, event_sym: u32, payload_f32: f32| {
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
            |mut caller: Caller<'_, WasmiStoreState>, locked: i32| {
                caller.data_mut().host.queue_cursor_locked(locked != 0);
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_spawning_and_queries(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_intern",
            |mut caller: Caller<'_, WasmiStoreState>, ptr: i32, len: i32| -> Result<u32, Error> {
                let mem = caller_memory(&caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .intern_guest_symbol(bytes, ptr, len, state.limits.max_string_bytes))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_alive",
            |_c: Caller<'_, WasmiStoreState>, entity_bits: u64| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::IsAlive { entity_bits }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_spawn_empty",
            |_c: Caller<'_, WasmiStoreState>| -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::SpawnEmpty))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_spawn_prefab",
            |_c: Caller<'_, WasmiStoreState>,
             path_sym: u32,
             x: f32,
             y: f32,
             z: f32|
             -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::SpawnPrefab {
                    path_sym,
                    position: [x, y, z],
                    rotation: None,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_instantiate_prefab",
            |_c: Caller<'_, WasmiStoreState>,
             path_sym: u32,
             x: f32,
             y: f32,
             z: f32,
             qx: f32,
             qy: f32,
             qz: f32,
             qw: f32|
             -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::SpawnPrefab {
                    path_sym,
                    position: [x, y, z],
                    rotation: Some([qx, qy, qz, qw]),
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_despawn",
            |mut caller: Caller<'_, WasmiStoreState>, entity_bits: u64| {
                caller.data_mut().host.queue_despawn(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_find_player",
            |_c: Caller<'_, WasmiStoreState>| -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::FindPlayer))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_find_by_guid",
            |_c: Caller<'_, WasmiStoreState>, guid_lo: u64, guid_hi: u64| -> Result<i64, Error> {
                Err(yield_query(HostWorldQuery::FindByGuid { guid_lo, guid_hi }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_find_by_tag",
            |_c: Caller<'_, WasmiStoreState>,
             tag_sym: u32,
             out_ptr: i32,
             out_cap: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::FindByTag {
                    tag_sym,
                    out_ptr,
                    out_cap,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_script_property",
            |_c: Caller<'_, WasmiStoreState>,
             entity_bits: u64,
             prop_sym: u32,
             out_ptr: i32,
             out_cap: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::GetScriptProperty {
                    entity_bits,
                    prop_sym,
                    out_ptr,
                    out_cap,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_call_script",
            |_c: Caller<'_, WasmiStoreState>,
             target_entity_bits: u64,
             script_sym: u32,
             fn_sym: u32,
             payload_ptr: i32,
             payload_len: i32|
             -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::CallScript {
                    target_entity_bits,
                    script_sym,
                    fn_sym,
                    payload_ptr,
                    payload_len,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn bind_input_signals_timers_and_debug(linker: &mut Linker<WasmiStoreState>) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_action_pressed",
            |_c: Caller<'_, WasmiStoreState>, action_sym: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::QueryAction {
                    action_sym,
                    mode: 0,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_action_just_pressed",
            |_c: Caller<'_, WasmiStoreState>, action_sym: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::QueryAction {
                    action_sym,
                    mode: 1,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_action_just_released",
            |_c: Caller<'_, WasmiStoreState>, action_sym: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::QueryAction {
                    action_sym,
                    mode: 2,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_get_axis",
            |_c: Caller<'_, WasmiStoreState>, axis_sym: u32| -> Result<f32, Error> {
                Err(yield_query(HostWorldQuery::GetAxis { axis_sym }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_key_pressed",
            |_c: Caller<'_, WasmiStoreState>, key_code: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::QueryKey {
                    key_code,
                    just_pressed: false,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_key_just_pressed",
            |_c: Caller<'_, WasmiStoreState>, key_code: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::QueryKey {
                    key_code,
                    just_pressed: true,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_is_mouse_button_pressed",
            |_c: Caller<'_, WasmiStoreState>, button_code: u32| -> Result<i32, Error> {
                Err(yield_query(HostWorldQuery::IsMouseButtonPressed {
                    button_code,
                }))
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_send_signal",
            |mut caller: Caller<'_, WasmiStoreState>,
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
            |mut caller: Caller<'_, WasmiStoreState>, signal_sym: u32| {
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
            |mut caller: Caller<'_, WasmiStoreState>, signal_sym: u32| {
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
            |mut caller: Caller<'_, WasmiStoreState>,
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
            |mut caller: Caller<'_, WasmiStoreState>, timer_sym: u32| {
                caller.data_mut().host.cancel_timer(timer_sym);
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            "ae_debug_draw_line",
            |mut caller: Caller<'_, WasmiStoreState>,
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
            |mut caller: Caller<'_, WasmiStoreState>,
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
            |mut caller: Caller<'_, WasmiStoreState>,
             level: i32,
             msg_ptr: i32,
             msg_len: i32,
             file_ptr: i32,
             file_len: i32,
             line: u32|
             -> Result<(), Error> {
                let mem = caller_memory(&caller)?;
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