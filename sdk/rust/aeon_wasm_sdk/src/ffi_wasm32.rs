// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports and 32-bit pointer adapters.

use super::{BatchTransformEntry, LightParams, RaycastHit};

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_set_position(entity: u64, x: f32, y: f32, z: f32);
    pub(crate) safe fn ae_translate(entity: u64, dx: f32, dy: f32, dz: f32);
    pub(crate) safe fn ae_set_scale(entity: u64, sx: f32, sy: f32, sz: f32);
    pub(crate) safe fn ae_set_rotation_quat(entity: u64, x: f32, y: f32, z: f32, w: f32);
    pub(crate) safe fn ae_set_rotation_euler(
        entity: u64,
        pitch_deg: f32,
        yaw_deg: f32,
        roll_deg: f32,
    );
    pub(crate) safe fn ae_look_at(
        entity: u64,
        tx: f32,
        ty: f32,
        tz: f32,
        ux: f32,
        uy: f32,
        uz: f32,
    );
    pub(crate) safe fn ae_set_parent(child: u64, parent: u64);

    unsafe fn ae_get_position(entity: u64, out_ptr: i32) -> i32;
    unsafe fn ae_get_world_position(entity: u64, out_ptr: i32) -> i32;
    unsafe fn ae_get_rotation_quat(entity: u64, out_ptr: i32) -> i32;
    unsafe fn ae_get_scale(entity: u64, out_ptr: i32) -> i32;
    pub(crate) safe fn ae_get_parent(entity: u64) -> i64;
    unsafe fn ae_get_children(entity: u64, out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_batch_get_transforms(ids_ptr: i32, out_ptr: i32, count: i32) -> i32;
    unsafe fn ae_batch_set_transforms(in_ptr: i32, count: i32) -> i32;
    unsafe fn ae_batch_get_velocities(ids_ptr: i32, out_ptr: i32, count: i32) -> i32;
    unsafe fn ae_batch_set_velocities(in_ptr: i32, count: i32) -> i32;

    pub(crate) safe fn ae_set_velocity(entity: u64, vx: f32, vy: f32, vz: f32);
    pub(crate) safe fn ae_add_force(entity: u64, fx: f32, fy: f32, fz: f32);
    pub(crate) safe fn ae_apply_impulse(entity: u64, ix: f32, iy: f32, iz: f32);
    pub(crate) safe fn ae_set_angular_velocity(entity: u64, x: f32, y: f32, z: f32);
    pub(crate) safe fn ae_move_character(entity: u64, dx: f32, dy: f32, dz: f32);
    unsafe fn ae_get_linear_velocity(entity: u64, out_ptr: i32) -> i32;
    unsafe fn ae_physics_raycast(
        ox: f32,
        oy: f32,
        oz: f32,
        dx: f32,
        dy: f32,
        dz: f32,
        max_dist: f32,
        exclude_entity: u64,
        exclude_sensors: i32,
        out_hit_ptr: i32,
    ) -> i32;
    unsafe fn ae_physics_overlap_sphere(
        cx: f32,
        cy: f32,
        cz: f32,
        radius: f32,
        exclude_sensors: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;

    pub(crate) safe fn ae_set_visible(entity: u64, visible: i32);
    pub(crate) safe fn ae_set_light_params(entity: u64, r: f32, g: f32, b: f32, intensity: f32);
    unsafe fn ae_get_light_params(entity: u64, out_ptr: i32) -> i32;
    safe fn ae_set_pbr_params(
        entity: u64,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        metallic: f32,
        roughness: f32,
        er: f32,
        eg: f32,
        eb: f32,
        emissive_intensity: f32,
    );
    pub(crate) safe fn ae_set_camera_fov(entity: u64, fov_y: f32);
    pub(crate) safe fn ae_get_camera_fov(entity: u64) -> f32;
    unsafe fn ae_set_ui_text(entity: u64, ptr: i32, len: i32);
    pub(crate) safe fn ae_set_ui_progress(entity: u64, value: f32);
    pub(crate) safe fn ae_play_audio(clip_sym: u32, volume: f32, pitch: f32);
    pub(crate) safe fn ae_emit_named_event(event_sym: u32, payload_f32: f32);
    pub(crate) safe fn ae_set_cursor_locked(locked: i32);
    pub(crate) safe fn ae_set_tick_hooks(mask: i32);

    unsafe fn ae_intern(ptr: i32, len: i32) -> u32;
    pub(crate) safe fn ae_is_alive(entity: u64) -> i32;
    pub(crate) safe fn ae_spawn_empty() -> i64;
    pub(crate) safe fn ae_spawn_prefab(path_sym: u32, x: f32, y: f32, z: f32) -> i64;
    safe fn ae_instantiate_prefab(
        path_sym: u32,
        x: f32,
        y: f32,
        z: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        qw: f32,
    ) -> i64;
    pub(crate) safe fn ae_despawn(entity: u64);
    pub(crate) safe fn ae_find_player() -> i64;
    pub(crate) safe fn ae_find_by_guid(guid_lo: u64, guid_hi: u64) -> i64;
    unsafe fn ae_find_by_tag(tag_sym: u32, out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_get_script_property(entity: u64, prop_sym: u32, out_ptr: i32, out_cap: i32)
    -> i32;
    unsafe fn ae_call_script(
        target_entity: u64,
        script_sym: u32,
        fn_sym: u32,
        payload_ptr: i32,
        payload_len: i32,
    ) -> i32;

    pub(crate) safe fn ae_is_action_pressed(action_sym: u32) -> i32;
    pub(crate) safe fn ae_is_action_just_pressed(action_sym: u32) -> i32;
    pub(crate) safe fn ae_is_action_just_released(action_sym: u32) -> i32;
    pub(crate) safe fn ae_get_axis(axis_sym: u32) -> f32;
    pub(crate) safe fn ae_is_key_pressed(key_code: u32) -> i32;
    pub(crate) safe fn ae_is_key_just_pressed(key_code: u32) -> i32;
    pub(crate) safe fn ae_is_mouse_button_pressed(button_code: u32) -> i32;

    pub(crate) safe fn ae_send_signal(
        target: u64,
        sig_sym: u32,
        p0: f32,
        p1: f32,
        p2: f32,
        p3: f32,
    );
    pub(crate) safe fn ae_subscribe_signal(sig_sym: u32);
    pub(crate) safe fn ae_unsubscribe_signal(sig_sym: u32);
    pub(crate) safe fn ae_schedule_timer(timer_sym: u32, delay_sec: f32, repeat: i32);
    pub(crate) safe fn ae_cancel_timer(timer_sym: u32);

    safe fn ae_debug_draw_line(
        sx: f32,
        sy: f32,
        sz: f32,
        ex: f32,
        ey: f32,
        ez: f32,
        r: f32,
        g: f32,
        b: f32,
    );
    pub(crate) safe fn ae_debug_draw_sphere(
        cx: f32,
        cy: f32,
        cz: f32,
        radius: f32,
        r: f32,
        g: f32,
        b: f32,
    );
    unsafe fn ae_log_at(
        level: i32,
        msg_ptr: i32,
        msg_len: i32,
        file_ptr: i32,
        file_len: i32,
        line: u32,
    );

    pub(crate) safe fn ae_anim_set_bool(entity: u64, param_sym: u32, val: i32);
    pub(crate) safe fn ae_anim_set_int(entity: u64, param_sym: u32, val: i32);
    pub(crate) safe fn ae_anim_set_float(entity: u64, param_sym: u32, val: f32);
    pub(crate) safe fn ae_anim_set_trigger(entity: u64, param_sym: u32);
    pub(crate) safe fn ae_anim_reset_trigger(entity: u64, param_sym: u32);
    pub(crate) safe fn ae_montage_play(
        entity: u64,
        montage_sym: u32,
        section_sym: u32,
        play_rate: f32,
    );
    pub(crate) safe fn ae_montage_jump_to_section(entity: u64, montage_sym: u32, section_sym: u32);
    pub(crate) safe fn ae_montage_set_next_section(
        entity: u64,
        montage_sym: u32,
        from_sym: u32,
        next_sym: u32,
    );
    pub(crate) safe fn ae_montage_stop(entity: u64, montage_sym: u32, blend_out: f32);
    pub(crate) safe fn ae_anim_set_warp_target(
        entity: u64,
        target_sym: u32,
        px: f32,
        py: f32,
        pz: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        qw: f32,
    );
    pub(crate) safe fn ae_anim_clear_warp_target(entity: u64, target_sym: u32);
    pub(crate) safe fn ae_anim_get_bool(entity: u64, name_sym: u32) -> i32;
    pub(crate) safe fn ae_anim_get_int(entity: u64, name_sym: u32) -> i32;
    pub(crate) safe fn ae_anim_get_float(entity: u64, name_sym: u32) -> f32;
    pub(crate) safe fn ae_anim_get_curve(entity: u64, name_sym: u32) -> f32;
    pub(crate) safe fn ae_anim_is_in_state(entity: u64, layer_id: u32, state_sym: u32) -> i32;
}

pub(crate) fn intern_bytes(bytes: &[u8]) -> u32 {
    let len = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
    unsafe { ae_intern(bytes.as_ptr() as usize as i32, len) }
}

pub(crate) fn get_position_raw(entity: u64, out: &mut [f32; 3]) -> bool {
    unsafe { ae_get_position(entity, out.as_mut_ptr() as usize as i32) == 1 }
}

pub(crate) fn get_world_position_raw(entity: u64, out: &mut [f32; 3]) -> bool {
    unsafe { ae_get_world_position(entity, out.as_mut_ptr() as usize as i32) == 1 }
}

pub(crate) fn get_rotation_quat_raw(entity: u64, out: &mut [f32; 4]) -> bool {
    unsafe { ae_get_rotation_quat(entity, out.as_mut_ptr() as usize as i32) == 1 }
}

pub(crate) fn get_scale_raw(entity: u64, out: &mut [f32; 3]) -> bool {
    unsafe { ae_get_scale(entity, out.as_mut_ptr() as usize as i32) == 1 }
}

pub(crate) fn get_children_raw(entity: u64, out_ptr: *mut u64, cap: i32) -> i32 {
    unsafe { ae_get_children(entity, out_ptr as usize as i32, cap) }
}

pub(crate) fn batch_get_transforms_raw(
    ids: *const u64,
    out: *mut BatchTransformEntry,
    count: i32,
) -> i32 {
    unsafe { ae_batch_get_transforms(ids as usize as i32, out as usize as i32, count) }
}

pub(crate) fn batch_set_transforms_raw(entries: &[BatchTransformEntry], count: i32) -> i32 {
    unsafe { ae_batch_set_transforms(entries.as_ptr() as usize as i32, count) }
}

pub(crate) fn batch_get_velocities_raw(
    ids: *const u64,
    out: *mut crate::ffi::BatchVelocityEntry,
    count: i32,
) -> i32 {
    unsafe { ae_batch_get_velocities(ids as usize as i32, out as usize as i32, count) }
}

pub(crate) fn batch_set_velocities_raw(
    entries: &[crate::ffi::BatchVelocityEntry],
    count: i32,
) -> i32 {
    unsafe { ae_batch_set_velocities(entries.as_ptr() as usize as i32, count) }
}

pub(crate) fn find_by_tag_raw(tag_sym: u32, out_ptr: *mut u64, cap: i32) -> i32 {
    unsafe { ae_find_by_tag(tag_sym, out_ptr as usize as i32, cap) }
}

pub(crate) fn get_script_property_raw(entity: u64, prop_sym: u32, out_buf: &mut [u8]) -> i32 {
    let cap = i32::try_from(out_buf.len()).unwrap_or(i32::MAX);
    unsafe { ae_get_script_property(entity, prop_sym, out_buf.as_mut_ptr() as usize as i32, cap) }
}

pub(crate) fn call_script_raw(target: u64, script_sym: u32, fn_sym: u32, payload: &[u8]) -> i32 {
    let ptr = if payload.is_empty() {
        0
    } else {
        payload.as_ptr() as usize as i32
    };
    let len = i32::try_from(payload.len()).unwrap_or(i32::MAX);
    unsafe { ae_call_script(target, script_sym, fn_sym, ptr, len) }
}

pub(crate) fn get_linear_velocity_raw(entity: u64, out: &mut [f32; 3]) -> bool {
    unsafe { ae_get_linear_velocity(entity, out.as_mut_ptr() as usize as i32) == 1 }
}

pub(crate) fn physics_raycast_raw(
    origin: [f32; 3],
    direction: [f32; 3],
    max_dist: f32,
    exclude_entity: u64,
    exclude_sensors: i32,
    out_hit: &mut RaycastHit,
) -> bool {
    unsafe {
        ae_physics_raycast(
            origin[0],
            origin[1],
            origin[2],
            direction[0],
            direction[1],
            direction[2],
            max_dist,
            exclude_entity,
            exclude_sensors,
            (&raw mut *out_hit) as usize as i32,
        ) == 1
    }
}

pub(crate) fn physics_overlap_sphere_raw(
    center: [f32; 3],
    radius: f32,
    exclude_sensors: i32,
    out_ptr: *mut u64,
    cap: i32,
) -> i32 {
    unsafe {
        ae_physics_overlap_sphere(
            center[0],
            center[1],
            center[2],
            radius,
            exclude_sensors,
            out_ptr as usize as i32,
            cap,
        )
    }
}

pub(crate) fn get_light_params_raw(entity: u64, out: &mut LightParams) -> bool {
    unsafe { ae_get_light_params(entity, (&raw mut *out) as usize as i32) == 1 }
}

pub(crate) fn set_ui_text_raw(entity: u64, text: &[u8]) {
    let len = i32::try_from(text.len()).unwrap_or(i32::MAX);
    unsafe { ae_set_ui_text(entity, text.as_ptr() as usize as i32, len) };
}

pub(crate) fn set_pbr_params_raw(
    entity: u64,
    albedo: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    emissive_intensity: f32,
) {
    ae_set_pbr_params(
        entity,
        albedo[0],
        albedo[1],
        albedo[2],
        albedo[3],
        metallic,
        roughness,
        emissive[0],
        emissive[1],
        emissive[2],
        emissive_intensity,
    );
}

pub(crate) fn instantiate_prefab_raw(path_sym: u32, pos: [f32; 3], rot: [f32; 4]) -> i64 {
    ae_instantiate_prefab(
        path_sym, pos[0], pos[1], pos[2], rot[0], rot[1], rot[2], rot[3],
    )
}

pub(crate) fn debug_draw_line_raw(start: [f32; 3], end: [f32; 3], rgb: [f32; 3]) {
    ae_debug_draw_line(
        start[0], start[1], start[2], end[0], end[1], end[2], rgb[0], rgb[1], rgb[2],
    );
}

pub(crate) fn log_at_raw(level: i32, msg: &[u8], file: &[u8], line: u32) {
    unsafe {
        ae_log_at(
            level,
            msg.as_ptr() as usize as i32,
            i32::try_from(msg.len()).unwrap_or(i32::MAX),
            file.as_ptr() as usize as i32,
            i32::try_from(file.len()).unwrap_or(i32::MAX),
            line,
        );
    }
}
