// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native non-`wasm32` host stubs for scene lifecycle and session FFI calls during unit testing.

pub(crate) fn ae_scene_load_index(_build_index: u32) -> i64 {
    0
}
pub(crate) fn ae_scene_load_additive_index(_build_index: u32) -> i64 {
    0
}
pub(crate) fn ae_scene_load_async_index(
    _build_index: u32,
    _additive: i32,
    _allow_activation: i32,
) -> i64 {
    0
}
pub(crate) fn ae_scene_load_via_transition_index(_build_index: u32) -> i64 {
    0
}
pub(crate) fn ae_scene_reload() -> i64 {
    0
}
pub(crate) fn ae_scene_unload(_scene_handle: i64) -> i64 {
    0
}
pub(crate) fn ae_scene_set_active(_scene_handle: i64) -> i32 {
    0
}
pub(crate) fn ae_scene_allow_activation(_op_id: i64, _allow: i32) -> i32 {
    0
}
pub(crate) fn ae_scene_cancel(_op_id: i64) -> i32 {
    0
}
pub(crate) fn ae_scene_op_progress(_op_id: i64) -> f32 {
    0.0
}
pub(crate) fn ae_scene_op_state(_op_id: i64) -> i32 {
    -1
}
pub(crate) fn ae_scene_op_is_ready(_op_id: i64) -> i32 {
    0
}
pub(crate) fn ae_scene_current_handle() -> i64 {
    0
}
pub(crate) fn ae_scene_loaded_count() -> i32 {
    0
}
pub(crate) fn ae_scene_dont_destroy_on_load(_entity_bits: u64) -> i32 {
    0
}
pub(crate) fn ae_scene_set_persistent(
    _entity_bits: u64,
    _persist: i32,
    _unique_by_guid: i32,
) -> i32 {
    0
}
pub(crate) fn ae_scene_move_entity(_entity_bits: u64, _scene_handle: i64) -> i32 {
    0
}
pub(crate) fn ae_session_clear() {}
pub(crate) fn scene_load_raw(_target: &str) -> i64 {
    0
}
pub(crate) fn scene_load_additive_raw(_target: &str) -> i64 {
    0
}
pub(crate) fn scene_load_async_raw(_target: &str, _additive: bool, _allow_activation: bool) -> i64 {
    0
}
pub(crate) fn scene_load_via_transition_raw(_target: &str) -> i64 {
    0
}
pub(crate) fn scene_current_name_raw(_out: &mut [u8]) -> i32 {
    0
}
pub(crate) fn scene_current_path_raw(_out: &mut [u8]) -> i32 {
    0
}
pub(crate) fn scene_is_loaded_raw(_name_or_path: &str) -> i32 {
    0
}
pub(crate) fn session_remove_raw(_key: &str) -> i32 {
    0
}
pub(crate) fn session_has_raw(_key: &str) -> i32 {
    0
}
pub(crate) fn kv_set_bool_raw(_key: &str, _val: bool, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_set_int_raw(_key: &str, _val: i64, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_set_float_raw(_key: &str, _val: f64, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_set_vec3_raw(_key: &str, _v: [f32; 3], _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_set_string_raw(_key: &str, _val: &str, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_set_bytes_raw(_key: &str, _val: &[u8], _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_get_bool_raw(_key: &str, _travel: bool) -> i32 {
    -1
}
pub(crate) fn kv_get_int_raw(_key: &str, _out: &mut i64, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_get_float_raw(_key: &str, _out: &mut f64, _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_get_vec3_raw(_key: &str, _out: &mut [f32; 3], _travel: bool) -> i32 {
    0
}
pub(crate) fn kv_get_string_raw(_key: &str, _out: &mut [u8], _travel: bool) -> i32 {
    -1
}
pub(crate) fn kv_get_bytes_raw(_key: &str, _out: &mut [u8], _travel: bool) -> i32 {
    -1
}
