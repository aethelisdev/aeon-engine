// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` scene lifecycle, async preload, persistence, and travel-parameter helpers
//! using lossless `i64` scene handles and operation identifiers.

use crate::ffi;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Loads a scene in `Single` mode by alias or `.aeworld` path, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn load(target: &str) -> i64 {
    ffi::scene_load_raw(target)
}

/// Loads a scene in `Single` mode by manifest build index, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn load_index(build_index: u32) -> i64 {
    ffi::ae_scene_load_index(build_index)
}

/// Loads an `Additive` overlay scene by alias or `.aeworld` path, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn load_additive(target: &str) -> i64 {
    ffi::scene_load_additive_raw(target)
}

/// Loads an `Additive` overlay scene by manifest build index, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn load_additive_index(build_index: u32) -> i64 {
    ffi::ae_scene_load_additive_index(build_index)
}

/// Starts a background async preload for `target` with explicit `additive` and `allow_activation`.
#[inline]
#[must_use]
pub fn load_async(target: &str, additive: bool, allow_activation: bool) -> i64 {
    ffi::scene_load_async_raw(target, additive, allow_activation)
}

/// Starts a background async preload by build index.
#[inline]
#[must_use]
pub fn load_async_index(build_index: u32, additive: bool, allow_activation: bool) -> i64 {
    ffi::ae_scene_load_async_index(
        build_index,
        i32::from(additive),
        i32::from(allow_activation),
    )
}

/// Routes `target` through the project's intermediate `TransitionScene` (`A -> Transition -> B`).
#[inline]
#[must_use]
pub fn load_via_transition(target: &str) -> i64 {
    ffi::scene_load_via_transition_raw(target)
}

/// Routes `build_index` through the project's intermediate `TransitionScene`.
#[inline]
#[must_use]
pub fn load_via_transition_index(build_index: u32) -> i64 {
    ffi::ae_scene_load_via_transition_index(build_index)
}

/// Reloads the active scene from its recorded path, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn reload() -> i64 {
    ffi::ae_scene_reload()
}

/// Unloads the scene identified by lossless `scene_handle`, returning lossless `op_id`.
#[inline]
#[must_use]
pub fn unload(scene_handle: i64) -> i64 {
    ffi::ae_scene_unload(scene_handle)
}

/// Promotes an already-loaded `scene_handle` to the authoritative active scene.
#[inline]
pub fn set_active(scene_handle: i64) -> bool {
    ffi::ae_scene_set_active(scene_handle) != 0
}

/// Enables or holds GPU upload / activation for async operation `op_id`.
#[inline]
pub fn allow_activation(op_id: i64, allow: bool) -> bool {
    ffi::ae_scene_allow_activation(op_id, i32::from(allow)) != 0
}

/// Cancels an active preload or upload operation `op_id`.
#[inline]
pub fn cancel(op_id: i64) -> bool {
    ffi::ae_scene_cancel(op_id) != 0
}

/// Returns normalized progress `[0.0, 1.0]` for operation `op_id`.
#[inline]
#[must_use]
pub fn op_progress(op_id: i64) -> f32 {
    ffi::ae_scene_op_progress(op_id)
}

/// Returns numeric operation state (`0..=7`, `-1` if unknown).
#[inline]
#[must_use]
pub fn op_state(op_id: i64) -> i32 {
    ffi::ae_scene_op_state(op_id)
}

/// Returns `true` when `op_id` is in `ReadyToActivate`.
#[inline]
#[must_use]
pub fn op_is_ready(op_id: i64) -> bool {
    ffi::ae_scene_op_is_ready(op_id) != 0
}

/// Reads the active scene display alias into `buf`, returning bytes written (`< 0` on error).
#[inline]
pub fn current_name_into(buf: &mut [u8]) -> i32 {
    ffi::scene_current_name_raw(buf)
}

/// Returns the active scene display alias as an owned UTF-8 `String` (up to `512` bytes).
///
/// Returns an empty string when no active scene is set or if the host reports an error (`< 0`);
/// use [`current_name_into`] when callers need explicit truncation/error codes.
#[must_use]
pub fn current_name() -> String {
    let mut buf = [0u8; 512];
    let n = current_name_into(&mut buf);
    if n <= 0 {
        return String::new();
    }
    String::from_utf8(buf[..n as usize].to_vec()).unwrap_or_default()
}

/// Reads the active scene VFS path into `buf`, returning bytes written (`< 0` on error).
#[inline]
pub fn current_path_into(buf: &mut [u8]) -> i32 {
    ffi::scene_current_path_raw(buf)
}

/// Returns the active scene VFS path as an owned UTF-8 `String` (up to `512` bytes).
///
/// Returns an empty string when no active scene is set or if the host reports an error (`< 0`);
/// use [`current_path_into`] when callers need explicit truncation/error codes.
#[must_use]
pub fn current_path() -> String {
    let mut buf = [0u8; 512];
    let n = current_path_into(&mut buf);
    if n <= 0 {
        return String::new();
    }
    String::from_utf8(buf[..n as usize].to_vec()).unwrap_or_default()
}

/// Returns the active scene handle (`0` when invalid).
#[inline]
#[must_use]
pub fn current_handle() -> i64 {
    ffi::ae_scene_current_handle()
}

/// Returns the number of currently loaded scenes.
#[inline]
#[must_use]
pub fn loaded_count() -> i32 {
    ffi::ae_scene_loaded_count()
}

/// Returns `true` if a scene matching `name_or_path` is currently loaded.
#[inline]
#[must_use]
pub fn is_loaded(name_or_path: &str) -> bool {
    ffi::scene_is_loaded_raw(name_or_path) == 1
}

/// Marks `entity_bits` and its subtree persistent using `UniqueBySourceGuid`.
#[inline]
pub fn dont_destroy_on_load(entity_bits: u64) -> bool {
    ffi::ae_scene_dont_destroy_on_load(entity_bits) != 0
}

/// Sets persistence and deduplication policy across `entity_bits`'s subtree.
#[inline]
pub fn set_persistent(entity_bits: u64, persist: bool, unique_by_guid: bool) -> bool {
    ffi::ae_scene_set_persistent(entity_bits, i32::from(persist), i32::from(unique_by_guid)) != 0
}

/// Moves `entity_bits` and its subtree into loaded `scene_handle`.
#[inline]
pub fn move_entity(entity_bits: u64, scene_handle: i64) -> bool {
    ffi::ae_scene_move_entity(entity_bits, scene_handle) != 0
}

/// Stages a boolean travel parameter consumed on final `Single` target activation.
#[inline]
pub fn set_travel_bool(key: &str, val: bool) -> bool {
    ffi::kv_set_bool_raw(key, val, true) != 0
}
/// Stages an `i64` travel parameter.
#[inline]
pub fn set_travel_int(key: &str, val: i64) -> bool {
    ffi::kv_set_int_raw(key, val, true) != 0
}
/// Stages an `f64` travel parameter.
#[inline]
pub fn set_travel_float(key: &str, val: f64) -> bool {
    ffi::kv_set_float_raw(key, val, true) != 0
}
/// Stages a `[f32; 3]` travel parameter.
#[inline]
pub fn set_travel_vec3(key: &str, val: [f32; 3]) -> bool {
    ffi::kv_set_vec3_raw(key, val, true) != 0
}
/// Stages a UTF-8 string travel parameter.
#[inline]
pub fn set_travel_string(key: &str, val: &str) -> bool {
    ffi::kv_set_string_raw(key, val, true) != 0
}
/// Stages an opaque byte slice travel parameter.
#[inline]
pub fn set_travel_bytes(key: &str, val: &[u8]) -> bool {
    ffi::kv_set_bytes_raw(key, val, true) != 0
}

/// Reads an active boolean travel parameter.
#[inline]
#[must_use]
pub fn get_travel_bool(key: &str) -> Option<bool> {
    match ffi::kv_get_bool_raw(key, true) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
/// Reads an active `i64` travel parameter.
#[inline]
#[must_use]
pub fn get_travel_int(key: &str) -> Option<i64> {
    let mut out = 0i64;
    (ffi::kv_get_int_raw(key, &mut out, true) == 1).then_some(out)
}
/// Reads an active `f64` travel parameter.
#[inline]
#[must_use]
pub fn get_travel_float(key: &str) -> Option<f64> {
    let mut out = 0.0f64;
    (ffi::kv_get_float_raw(key, &mut out, true) == 1).then_some(out)
}
/// Reads an active `[f32; 3]` travel parameter.
#[inline]
#[must_use]
pub fn get_travel_vec3(key: &str) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    (ffi::kv_get_vec3_raw(key, &mut out, true) == 1).then_some(out)
}
/// Reads an active UTF-8 string travel parameter into `buf`.
#[inline]
pub fn get_travel_string_into(key: &str, buf: &mut [u8]) -> i32 {
    ffi::kv_get_string_raw(key, buf, true)
}
/// Reads an active UTF-8 string travel parameter as an owned `String` (up to `max_cap` bytes).
#[must_use]
pub fn get_travel_string(key: &str, max_cap: usize) -> Option<String> {
    let mut buf = vec![0u8; max_cap];
    let n = ffi::kv_get_string_raw(key, &mut buf, true);
    if n < 0 {
        return None;
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}
/// Reads an active raw byte travel parameter.
#[must_use]
pub fn get_travel_bytes(key: &str, max_cap: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; max_cap];
    let n = ffi::kv_get_bytes_raw(key, &mut buf, true);
    if n < 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_stub_scene_wrappers_fail_safely() {
        assert_eq!(load("Ep1"), 0);
        assert_eq!(unload(1), 0);
        assert!(!set_active(1));
        assert_eq!(op_state(0), -1);
        assert!(!op_is_ready(0));
        assert_eq!(current_name(), "");
        assert_eq!(current_path(), "");
        assert_eq!(get_travel_string("spawn", 64), None);
        assert_eq!(get_travel_bytes("blob", 64), None);
        assert_eq!(get_travel_bool("flag"), None);
        assert_eq!(get_travel_int("n"), None);
        assert_eq!(get_travel_float("f"), None);
        assert_eq!(get_travel_vec3("v"), None);
    }
}
