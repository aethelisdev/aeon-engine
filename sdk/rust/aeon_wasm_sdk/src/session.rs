// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` cross-scene persistent `SessionStore` wrappers (`aeon_wasm_sdk::session::*`).

use crate::ffi;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Stores a boolean value inside persistent `SessionStore`.
#[inline]
pub fn set_bool(key: &str, val: bool) -> bool {
    ffi::kv_set_bool_raw(key, val, false) != 0
}
/// Stores a lossless `i64` integer inside persistent `SessionStore`.
#[inline]
pub fn set_int(key: &str, val: i64) -> bool {
    ffi::kv_set_int_raw(key, val, false) != 0
}
/// Stores a finite `f64` scalar inside persistent `SessionStore`.
#[inline]
pub fn set_float(key: &str, val: f64) -> bool {
    ffi::kv_set_float_raw(key, val, false) != 0
}
/// Stores a finite `[f32; 3]` vector inside persistent `SessionStore`.
#[inline]
pub fn set_vec3(key: &str, val: [f32; 3]) -> bool {
    ffi::kv_set_vec3_raw(key, val, false) != 0
}
/// Stores a UTF-8 string inside persistent `SessionStore`.
#[inline]
pub fn set_string(key: &str, val: &str) -> bool {
    ffi::kv_set_string_raw(key, val, false) != 0
}
/// Stores an opaque byte slice inside persistent `SessionStore`.
#[inline]
pub fn set_bytes(key: &str, val: &[u8]) -> bool {
    ffi::kv_set_bytes_raw(key, val, false) != 0
}

/// Reads a boolean entry from persistent `SessionStore`.
#[inline]
#[must_use]
pub fn get_bool(key: &str) -> Option<bool> {
    match ffi::kv_get_bool_raw(key, false) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
/// Reads an `i64` integer entry from persistent `SessionStore`.
#[inline]
#[must_use]
pub fn get_int(key: &str) -> Option<i64> {
    let mut out = 0i64;
    (ffi::kv_get_int_raw(key, &mut out, false) == 1).then_some(out)
}
/// Reads an `f64` scalar entry from persistent `SessionStore`.
#[inline]
#[must_use]
pub fn get_float(key: &str) -> Option<f64> {
    let mut out = 0.0f64;
    (ffi::kv_get_float_raw(key, &mut out, false) == 1).then_some(out)
}
/// Reads a `[f32; 3]` vector entry from persistent `SessionStore`.
#[inline]
#[must_use]
pub fn get_vec3(key: &str) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    (ffi::kv_get_vec3_raw(key, &mut out, false) == 1).then_some(out)
}
/// Reads a UTF-8 string entry into `buf`, returning bytes written (`< 0` on missing/error).
#[inline]
pub fn get_string_into(key: &str, buf: &mut [u8]) -> i32 {
    ffi::kv_get_string_raw(key, buf, false)
}
/// Reads a UTF-8 string entry as an owned `String` (up to `max_cap` bytes).
#[must_use]
pub fn get_string(key: &str, max_cap: usize) -> Option<String> {
    let mut buf = vec![0u8; max_cap];
    let n = ffi::kv_get_string_raw(key, &mut buf, false);
    if n < 0 {
        return None;
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}
/// Reads a raw byte blob entry (up to `max_cap` bytes).
#[must_use]
pub fn get_bytes(key: &str, max_cap: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; max_cap];
    let n = ffi::kv_get_bytes_raw(key, &mut buf, false);
    if n < 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(buf)
}

/// Returns `true` when `key` exists in persistent `SessionStore`.
#[inline]
#[must_use]
pub fn has(key: &str) -> bool {
    ffi::session_has_raw(key) == 1
}

/// Removes `key` from persistent `SessionStore`.
#[inline]
pub fn remove(key: &str) -> bool {
    ffi::session_remove_raw(key) != 0
}

/// Clears all entries from persistent `SessionStore`.
#[inline]
pub fn clear() {
    ffi::ae_session_clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_stub_session_wrappers_fail_safely() {
        assert!(!set_bool("flag", true));
        assert!(!has("flag"));
        assert!(!remove("flag"));
        assert_eq!(get_bool("flag"), None);
        assert_eq!(get_int("n"), None);
        assert_eq!(get_float("f"), None);
        assert_eq!(get_vec3("v"), None);
        assert_eq!(get_string("s", 32), None);
        assert_eq!(get_bytes("b", 32), None);
        clear();
    }
}
