// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe deterministic non-wasm32 ABI stub (pointer-truncation free on 64-bit hosts) so
//! `cargo test` executes SDK logic, wire codecs, timers, and `#[aeon_sequence]` natively.

use super::{BatchTransformEntry, LightParams, RaycastHit};
use core::sync::atomic::{AtomicU64, Ordering};

static LAST_SCHEDULED_TIMER: AtomicU64 = AtomicU64::new(0);

/// Test inspection helper returning `(last_timer_sym, repeat_flag)` recorded by host stubs.
#[must_use]
pub fn host_test_last_scheduled_timer() -> (u32, i32) {
    let packed = LAST_SCHEDULED_TIMER.load(Ordering::Relaxed);
    ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as i32)
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

pub(crate) fn ae_set_position(_e: u64, _x: f32, _y: f32, _z: f32) {}
pub(crate) fn ae_translate(_e: u64, _dx: f32, _dy: f32, _dz: f32) {}
pub(crate) fn ae_set_scale(_e: u64, _sx: f32, _sy: f32, _sz: f32) {}
pub(crate) fn ae_set_rotation_quat(_e: u64, _x: f32, _y: f32, _z: f32, _w: f32) {}
pub(crate) fn ae_set_rotation_euler(_e: u64, _p: f32, _y: f32, _r: f32) {}
pub(crate) fn ae_look_at(_e: u64, _tx: f32, _ty: f32, _tz: f32, _ux: f32, _uy: f32, _uz: f32) {}
pub(crate) fn ae_set_parent(_c: u64, _p: u64) {}
pub(crate) fn ae_get_parent(_e: u64) -> i64 {
    0
}

pub(crate) fn intern_bytes(bytes: &[u8]) -> u32 {
    if bytes.is_empty() {
        return 0;
    }
    fnv1a_32(bytes).max(1)
}

pub(crate) fn get_position_raw(_entity: u64, _out: &mut [f32; 3]) -> bool {
    false
}
pub(crate) fn get_world_position_raw(_entity: u64, _out: &mut [f32; 3]) -> bool {
    false
}
pub(crate) fn get_rotation_quat_raw(_entity: u64, _out: &mut [f32; 4]) -> bool {
    false
}
pub(crate) fn get_scale_raw(_entity: u64, _out: &mut [f32; 3]) -> bool {
    false
}
pub(crate) fn get_children_raw(_entity: u64, _out_ptr: *mut u64, _cap: i32) -> i32 {
    0
}
pub(crate) fn batch_get_transforms_raw(
    _ids: *const u64,
    _out: *mut BatchTransformEntry,
    _count: i32,
) -> i32 {
    0
}
pub(crate) fn batch_set_transforms_raw(_entries: &[BatchTransformEntry], _count: i32) -> i32 {
    0
}
pub(crate) fn batch_get_velocities_raw(
    _ids: *const u64,
    _out: *mut crate::ffi::BatchVelocityEntry,
    _count: i32,
) -> i32 {
    0
}
pub(crate) fn batch_set_velocities_raw(
    _entries: &[crate::ffi::BatchVelocityEntry],
    _count: i32,
) -> i32 {
    0
}

pub(crate) fn ae_set_velocity(_e: u64, _vx: f32, _vy: f32, _vz: f32) {}
pub(crate) fn ae_add_force(_e: u64, _fx: f32, _fy: f32, _fz: f32) {}
pub(crate) fn ae_apply_impulse(_e: u64, _ix: f32, _iy: f32, _iz: f32) {}
pub(crate) fn ae_set_angular_velocity(_e: u64, _x: f32, _y: f32, _z: f32) {}
pub(crate) fn ae_move_character(_e: u64, _dx: f32, _dy: f32, _dz: f32) {}

pub(crate) fn get_linear_velocity_raw(_entity: u64, _out: &mut [f32; 3]) -> bool {
    false
}

pub(crate) fn physics_raycast_raw(
    _origin: [f32; 3],
    _direction: [f32; 3],
    _max_dist: f32,
    _exclude_entity: u64,
    _exclude_sensors: i32,
    _out_hit: &mut RaycastHit,
) -> bool {
    false
}

pub(crate) fn physics_overlap_sphere_raw(
    _center: [f32; 3],
    _radius: f32,
    _exclude_sensors: i32,
    _out_ptr: *mut u64,
    _cap: i32,
) -> i32 {
    0
}

pub(crate) fn ae_set_visible(_e: u64, _visible: i32) {}
pub(crate) fn ae_set_light_params(_e: u64, _r: f32, _g: f32, _b: f32, _intensity: f32) {}
pub(crate) fn get_light_params_raw(_entity: u64, _out: &mut LightParams) -> bool {
    false
}

pub(crate) fn set_pbr_params_raw(
    _entity: u64,
    _albedo: [f32; 4],
    _metallic: f32,
    _roughness: f32,
    _emissive: [f32; 3],
    _emissive_intensity: f32,
) {
}

pub(crate) fn ae_set_camera_fov(_e: u64, _fov_y: f32) {}
pub(crate) fn ae_get_camera_fov(_e: u64) -> f32 {
    -1.0
}
pub(crate) fn set_ui_text_raw(_entity: u64, _text: &[u8]) {}
pub(crate) fn ae_set_ui_progress(_e: u64, _value: f32) {}
pub(crate) fn ae_play_audio(_clip_sym: u32, _volume: f32, _pitch: f32) {}
pub(crate) fn ae_emit_named_event(_event_sym: u32, _payload_f32: f32) {}
pub(crate) fn ae_set_cursor_locked(_locked: i32) {}

pub(crate) fn ae_is_alive(_e: u64) -> i32 {
    0
}
pub(crate) fn ae_spawn_empty() -> i64 {
    0
}
pub(crate) fn ae_spawn_prefab(_path_sym: u32, _x: f32, _y: f32, _z: f32) -> i64 {
    0
}
pub(crate) fn instantiate_prefab_raw(_path_sym: u32, _pos: [f32; 3], _rot: [f32; 4]) -> i64 {
    0
}
pub(crate) fn ae_despawn(_e: u64) {}
pub(crate) fn ae_find_player() -> i64 {
    0
}
pub(crate) fn ae_find_by_guid(_lo: u64, _hi: u64) -> i64 {
    0
}
pub(crate) fn find_by_tag_raw(_tag_sym: u32, _out_ptr: *mut u64, _cap: i32) -> i32 {
    0
}
pub(crate) fn get_script_property_raw(_entity: u64, _prop_sym: u32, _out_buf: &mut [u8]) -> i32 {
    0
}
pub(crate) fn call_script_raw(
    _target: u64,
    _script_sym: u32,
    _fn_sym: u32,
    _payload: &[u8],
) -> i32 {
    0
}

pub(crate) fn ae_is_action_pressed(_action_sym: u32) -> i32 {
    0
}
pub(crate) fn ae_is_action_just_pressed(_action_sym: u32) -> i32 {
    0
}
pub(crate) fn ae_is_action_just_released(_action_sym: u32) -> i32 {
    0
}
pub(crate) fn ae_get_axis(_axis_sym: u32) -> f32 {
    0.0
}
pub(crate) fn ae_is_key_pressed(_key_code: u32) -> i32 {
    0
}
pub(crate) fn ae_is_key_just_pressed(_key_code: u32) -> i32 {
    0
}
pub(crate) fn ae_is_mouse_button_pressed(_button_code: u32) -> i32 {
    0
}

pub(crate) fn ae_send_signal(_t: u64, _s: u32, _p0: f32, _p1: f32, _p2: f32, _p3: f32) {}
pub(crate) fn ae_subscribe_signal(_s: u32) {}
pub(crate) fn ae_unsubscribe_signal(_s: u32) {}
pub(crate) fn ae_schedule_timer(timer_sym: u32, _delay_sec: f32, repeat: i32) {
    let packed = ((timer_sym as u64) << 32) | (repeat as u32 as u64);
    LAST_SCHEDULED_TIMER.store(packed, Ordering::Relaxed);
}
pub(crate) fn ae_cancel_timer(_timer_sym: u32) {}

pub(crate) fn debug_draw_line_raw(_start: [f32; 3], _end: [f32; 3], _rgb: [f32; 3]) {}
pub(crate) fn ae_debug_draw_sphere(
    _cx: f32,
    _cy: f32,
    _cz: f32,
    _radius: f32,
    _r: f32,
    _g: f32,
    _b: f32,
) {
}
pub(crate) fn log_at_raw(_level: i32, _msg: &[u8], _file: &[u8], _line: u32) {}
pub(crate) fn ae_set_tick_hooks(_mask: i32) {}

pub(crate) fn ae_anim_set_bool(_entity: u64, _param_sym: u32, _val: i32) {}
pub(crate) fn ae_anim_set_int(_entity: u64, _param_sym: u32, _val: i32) {}
pub(crate) fn ae_anim_set_float(_entity: u64, _param_sym: u32, _val: f32) {}
pub(crate) fn ae_anim_set_trigger(_entity: u64, _param_sym: u32) {}
pub(crate) fn ae_anim_reset_trigger(_entity: u64, _param_sym: u32) {}
pub(crate) fn ae_montage_play(_entity: u64, _montage_sym: u32, _section_sym: u32, _play_rate: f32) {
}
pub(crate) fn ae_montage_jump_to_section(_entity: u64, _montage_sym: u32, _section_sym: u32) {}
pub(crate) fn ae_montage_set_next_section(
    _entity: u64,
    _montage_sym: u32,
    _from_sym: u32,
    _next_sym: u32,
) {
}
pub(crate) fn ae_montage_stop(_entity: u64, _montage_sym: u32, _blend_out: f32) {}
pub(crate) fn ae_anim_set_warp_target(
    _entity: u64,
    _target_sym: u32,
    _px: f32,
    _py: f32,
    _pz: f32,
    _qx: f32,
    _qy: f32,
    _qz: f32,
    _qw: f32,
) {
}
pub(crate) fn ae_anim_clear_warp_target(_entity: u64, _target_sym: u32) {}
pub(crate) fn ae_anim_get_bool(_entity: u64, _name_sym: u32) -> i32 {
    0
}
pub(crate) fn ae_anim_get_int(_entity: u64, _name_sym: u32) -> i32 {
    0
}
pub(crate) fn ae_anim_get_float(_entity: u64, _name_sym: u32) -> f32 {
    0.0
}
pub(crate) fn ae_anim_get_curve(_entity: u64, _name_sym: u32) -> f32 {
    0.0
}
pub(crate) fn ae_anim_is_in_state(_entity: u64, _layer_id: u32, _state_sym: u32) -> i32 {
    0
}
