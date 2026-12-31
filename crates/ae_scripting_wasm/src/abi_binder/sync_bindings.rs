// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared synchronous `"aeon"` C-ABI write, batch-setter, audio, input, signal, timer, log,
//! and animator mutation bindings instantiated once per WASM VM backend.

/// Registers every synchronous `"aeon"` C-ABI import on a `wasmi::Linker` or `wasmtime::Linker`
/// whose store state exposes `host: HostStateBuffer`, `limits: WasmSandboxLimits`, and
/// `tick_mask: u8`.
#[macro_export]
macro_rules! bind_aeon_sync_imports {
    (
        linker: $linker:expr,
        caller: $caller_ty:ident,
        error: $err_ty:ty,
        state: $state_ty:ty,
        caller_memory: $caller_mem:path
    ) => {{
        let l = $linker;
        $crate::bind_aeon_sync_transforms!(&mut *l, $caller_ty, $err_ty, $state_ty, $caller_mem)?;
        $crate::bind_aeon_sync_gameplay!(&mut *l, $caller_ty, $err_ty, $state_ty, $caller_mem)?;
        $crate::bind_aeon_sync_animator!(&mut *l, $caller_ty, $state_ty)?;
        $crate::bind_aeon_sync_physics_2d!(&mut *l, $caller_ty, $state_ty)?;
        $crate::bind_aeon_sync_sprite!(&mut *l, $caller_ty, $state_ty)?;
        $crate::bind_aeon_sync_line!(&mut *l, $caller_ty, $err_ty, $state_ty, $caller_mem)?;
        $crate::bind_aeon_sync_scene!(&mut *l, $caller_ty, $err_ty, $state_ty, $caller_mem)?;
        $crate::bind_aeon_sync_ui!(&mut *l, $caller_ty, $err_ty, $state_ty, $caller_mem)?;
        Ok::<(), String>(())
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_transforms {
    ($l:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $caller_mem:path) => {{
        let l = $l;
        for (name, kind) in [
            (
                "ae_set_position",
                $crate::host_dispatch::Vec3CommandKind::SetPosition,
            ),
            (
                "ae_translate",
                $crate::host_dispatch::Vec3CommandKind::Translate,
            ),
            (
                "ae_set_scale",
                $crate::host_dispatch::Vec3CommandKind::SetScale,
            ),
            (
                "ae_set_velocity",
                $crate::host_dispatch::Vec3CommandKind::SetVelocity,
            ),
            (
                "ae_add_force",
                $crate::host_dispatch::Vec3CommandKind::AddForce,
            ),
            (
                "ae_apply_impulse",
                $crate::host_dispatch::Vec3CommandKind::ApplyImpulse,
            ),
            (
                "ae_set_angular_velocity",
                $crate::host_dispatch::Vec3CommandKind::SetAngularVelocity,
            ),
            (
                "ae_move_character",
                $crate::host_dispatch::Vec3CommandKind::MoveCharacter,
            ),
        ] {
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                name,
                move |mut caller: $caller_ty<'_, $state_ty>,
                      entity_bits: u64,
                      x: f32,
                      y: f32,
                      z: f32| {
                    caller
                        .data_mut()
                        .host
                        .queue_vec3_cmd(kind, entity_bits, [x, y, z]);
                },
            )
            .map_err(|e| e.to_string())?;
        }

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_rotation_quat",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_rotation_euler",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_parent",
            |mut caller: $caller_ty<'_, $state_ty>, child_bits: u64, parent_bits: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_reparent(child_bits, parent_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_batch_set_transforms",
            |mut caller: $caller_ty<'_, $state_ty>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_transforms(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_batch_set_velocities",
            |mut caller: $caller_ty<'_, $state_ty>,
             in_ptr: i32,
             count: i32|
             -> Result<i32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .apply_batch_set_velocities(bytes, in_ptr, count, &state.limits))
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_tick_hooks",
            |mut caller: $caller_ty<'_, $state_ty>, mask: i32| {
                let clamped = (mask.max(0) as u32 & u32::from($crate::types::WASM_TICK_ALL)) as u8;
                caller.data_mut().tick_mask = clamped;
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_gameplay {
    ($l:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $caller_mem:path) => {{
        let l = $l;
        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_visible",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, visible: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_set_visible(entity_bits, visible != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_light_params",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_pbr_params",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_camera_fov",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, fov_y: f32| {
                caller.data_mut().host.queue_camera_fov(entity_bits, fov_y);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_ui_text",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             ptr: i32,
             len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_ui_progress",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, value: f32| {
                caller.data_mut().host.queue_ui_progress(entity_bits, value);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_play_audio",
            |mut caller: $caller_ty<'_, $state_ty>, clip_sym: u32, volume: f32, pitch: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_play_audio(clip_sym, volume, pitch);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_play_audio_channel",
            |mut caller: $caller_ty<'_, $state_ty>,
             channel_id: u64,
             clip_sym: u32,
             volume: f32,
             pitch: f32,
             looped: i32| {
                caller.data_mut().host.queue_audio_play_channel(
                    channel_id,
                    clip_sym,
                    volume,
                    pitch,
                    looped != 0,
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_stop_audio_channel",
            |mut caller: $caller_ty<'_, $state_ty>, channel_id: u64| {
                caller.data_mut().host.queue_audio_stop_channel(channel_id);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_audio_channel_volume",
            |mut caller: $caller_ty<'_, $state_ty>, channel_id: u64, volume: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_audio_set_channel_volume(channel_id, volume);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_audio_channel_pitch",
            |mut caller: $caller_ty<'_, $state_ty>, channel_id: u64, pitch: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_audio_set_channel_pitch(channel_id, pitch);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_emit_named_event",
            |mut caller: $caller_ty<'_, $state_ty>, event_sym: u32, payload_f32: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_named_event(event_sym, payload_f32);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_set_cursor_locked",
            |mut caller: $caller_ty<'_, $state_ty>, locked: i32| {
                caller.data_mut().host.queue_cursor_locked(locked != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_intern",
            |mut caller: $caller_ty<'_, $state_ty>, ptr: i32, len: i32| -> Result<u32, $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                Ok(state
                    .host
                    .intern_guest_symbol(bytes, ptr, len, state.limits.max_string_bytes))
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_despawn",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| {
                caller.data_mut().host.queue_despawn(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_send_signal",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_subscribe_signal",
            |mut caller: $caller_ty<'_, $state_ty>, signal_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .set_signal_subscription(signal_sym, true);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_unsubscribe_signal",
            |mut caller: $caller_ty<'_, $state_ty>, signal_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .set_signal_subscription(signal_sym, false);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_schedule_timer",
            |mut caller: $caller_ty<'_, $state_ty>, timer_sym: u32, delay_sec: f32, repeat: i32| {
                caller
                    .data_mut()
                    .host
                    .schedule_timer(timer_sym, delay_sec, repeat != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_cancel_timer",
            |mut caller: $caller_ty<'_, $state_ty>, timer_sym: u32| {
                caller.data_mut().host.cancel_timer(timer_sym);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_debug_draw_line",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_debug_draw_sphere",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_log_at",
            |mut caller: $caller_ty<'_, $state_ty>,
             level: i32,
             msg_ptr: i32,
             msg_len: i32,
             file_ptr: i32,
             file_len: i32,
             line: u32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.emit_guest_log_at(
                    bytes,
                    $crate::host_dispatch::buffers::GuestLogRequest {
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
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_animator {
    ($l:expr, $caller_ty:ident, $state_ty:ty) => {{
        let l = $l;
        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_bool",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, param_sym: u32, val: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_bool(entity_bits, param_sym, val != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_int",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, param_sym: u32, val: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_int(entity_bits, param_sym, val);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_float",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, param_sym: u32, val: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_float(entity_bits, param_sym, val);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_trigger",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, param_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_trigger(entity_bits, param_sym);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_reset_trigger",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, param_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_reset_trigger(entity_bits, param_sym);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_speed",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, speed: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_set_speed(entity_bits, speed);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_montage_play",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_montage_jump_to_section",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_montage_set_next_section",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_montage_stop",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_set_warp_target",
            |mut caller: $caller_ty<'_, $state_ty>,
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

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_anim_clear_warp_target",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, target_sym: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_anim_clear_warp_target(entity_bits, target_sym);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}
