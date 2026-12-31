// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports for scene lifecycle and cross-scene session calls.

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_scene_load_index(build_index: u32) -> i64;
    pub(crate) safe fn ae_scene_load_additive_index(build_index: u32) -> i64;
    pub(crate) safe fn ae_scene_load_async_index(
        build_index: u32,
        additive: i32,
        allow_activation: i32,
    ) -> i64;
    pub(crate) safe fn ae_scene_load_via_transition_index(build_index: u32) -> i64;
    pub(crate) safe fn ae_scene_reload() -> i64;
    pub(crate) safe fn ae_scene_unload(scene_handle: i64) -> i64;
    pub(crate) safe fn ae_scene_set_active(scene_handle: i64) -> i32;
    pub(crate) safe fn ae_scene_allow_activation(op_id: i64, allow: i32) -> i32;
    pub(crate) safe fn ae_scene_cancel(op_id: i64) -> i32;
    pub(crate) safe fn ae_scene_op_progress(op_id: i64) -> f32;
    pub(crate) safe fn ae_scene_op_state(op_id: i64) -> i32;
    pub(crate) safe fn ae_scene_op_is_ready(op_id: i64) -> i32;
    pub(crate) safe fn ae_scene_current_handle() -> i64;
    pub(crate) safe fn ae_scene_loaded_count() -> i32;
    pub(crate) safe fn ae_scene_dont_destroy_on_load(entity_bits: u64) -> i32;
    pub(crate) safe fn ae_scene_set_persistent(
        entity_bits: u64,
        persist: i32,
        unique_by_guid: i32,
    ) -> i32;
    pub(crate) safe fn ae_scene_move_entity(entity_bits: u64, scene_handle: i64) -> i32;
    pub(crate) safe fn ae_session_clear();

    unsafe fn ae_scene_load(ptr: i32, len: i32) -> i64;
    unsafe fn ae_scene_load_additive(ptr: i32, len: i32) -> i64;
    unsafe fn ae_scene_load_async(
        ptr: i32,
        len: i32,
        additive: i32,
        allow_activation: i32,
    ) -> i64;
    unsafe fn ae_scene_load_via_transition(ptr: i32, len: i32) -> i64;
    unsafe fn ae_scene_current_name(out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_scene_current_path(out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_scene_is_loaded(ptr: i32, len: i32) -> i32;
    unsafe fn ae_session_remove(key_ptr: i32, key_len: i32) -> i32;
    unsafe fn ae_session_has(key_ptr: i32, key_len: i32) -> i32;
    unsafe fn ae_session_set_bool(key_ptr: i32, key_len: i32, val: i32) -> i32;
    unsafe fn ae_scene_set_travel_bool(key_ptr: i32, key_len: i32, val: i32) -> i32;
    unsafe fn ae_session_set_int(key_ptr: i32, key_len: i32, val: i64) -> i32;
    unsafe fn ae_scene_set_travel_int(key_ptr: i32, key_len: i32, val: i64) -> i32;
    unsafe fn ae_session_set_float(key_ptr: i32, key_len: i32, val: f64) -> i32;
    unsafe fn ae_scene_set_travel_float(key_ptr: i32, key_len: i32, val: f64) -> i32;
    unsafe fn ae_session_set_vec3(key_ptr: i32, key_len: i32, x: f32, y: f32, z: f32) -> i32;
    unsafe fn ae_scene_set_travel_vec3(key_ptr: i32, key_len: i32, x: f32, y: f32, z: f32) -> i32;
    unsafe fn ae_session_set_string(
        key_ptr: i32,
        key_len: i32,
        val_ptr: i32,
        val_len: i32,
    ) -> i32;
    unsafe fn ae_scene_set_travel_string(
        key_ptr: i32,
        key_len: i32,
        val_ptr: i32,
        val_len: i32,
    ) -> i32;
    unsafe fn ae_session_set_bytes(
        key_ptr: i32,
        key_len: i32,
        val_ptr: i32,
        val_len: i32,
    ) -> i32;
    unsafe fn ae_scene_set_travel_bytes(
        key_ptr: i32,
        key_len: i32,
        val_ptr: i32,
        val_len: i32,
    ) -> i32;
    unsafe fn ae_session_get_bool(key_ptr: i32, key_len: i32) -> i32;
    unsafe fn ae_scene_get_travel_bool(key_ptr: i32, key_len: i32) -> i32;
    unsafe fn ae_session_get_int(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_scene_get_travel_int(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_session_get_float(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_scene_get_travel_float(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_session_get_vec3(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_scene_get_travel_vec3(key_ptr: i32, key_len: i32, out_ptr: i32) -> i32;
    unsafe fn ae_session_get_string(
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_scene_get_travel_string(
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_session_get_bytes(
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_scene_get_travel_bytes(
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
}

pub(crate) fn scene_load_raw(target: &str) -> i64 {
    unsafe { ae_scene_load(target.as_ptr() as i32, target.len() as i32) }
}
pub(crate) fn scene_load_additive_raw(target: &str) -> i64 {
    unsafe { ae_scene_load_additive(target.as_ptr() as i32, target.len() as i32) }
}
pub(crate) fn scene_load_async_raw(target: &str, additive: bool, allow_activation: bool) -> i64 {
    unsafe {
        ae_scene_load_async(
            target.as_ptr() as i32,
            target.len() as i32,
            i32::from(additive),
            i32::from(allow_activation),
        )
    }
}
pub(crate) fn scene_load_via_transition_raw(target: &str) -> i64 {
    unsafe { ae_scene_load_via_transition(target.as_ptr() as i32, target.len() as i32) }
}
pub(crate) fn scene_current_name_raw(out: &mut [u8]) -> i32 {
    unsafe { ae_scene_current_name(out.as_mut_ptr() as i32, out.len() as i32) }
}
pub(crate) fn scene_current_path_raw(out: &mut [u8]) -> i32 {
    unsafe { ae_scene_current_path(out.as_mut_ptr() as i32, out.len() as i32) }
}
pub(crate) fn scene_is_loaded_raw(name_or_path: &str) -> i32 {
    unsafe { ae_scene_is_loaded(name_or_path.as_ptr() as i32, name_or_path.len() as i32) }
}
pub(crate) fn session_remove_raw(key: &str) -> i32 {
    unsafe { ae_session_remove(key.as_ptr() as i32, key.len() as i32) }
}
pub(crate) fn session_has_raw(key: &str) -> i32 {
    unsafe { ae_session_has(key.as_ptr() as i32, key.len() as i32) }
}
pub(crate) fn kv_set_bool_raw(key: &str, val: bool, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_bool(key.as_ptr() as i32, key.len() as i32, i32::from(val))
        } else {
            ae_session_set_bool(key.as_ptr() as i32, key.len() as i32, i32::from(val))
        }
    }
}
pub(crate) fn kv_set_int_raw(key: &str, val: i64, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_int(key.as_ptr() as i32, key.len() as i32, val)
        } else {
            ae_session_set_int(key.as_ptr() as i32, key.len() as i32, val)
        }
    }
}
pub(crate) fn kv_set_float_raw(key: &str, val: f64, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_float(key.as_ptr() as i32, key.len() as i32, val)
        } else {
            ae_session_set_float(key.as_ptr() as i32, key.len() as i32, val)
        }
    }
}
pub(crate) fn kv_set_vec3_raw(key: &str, v: [f32; 3], travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_vec3(key.as_ptr() as i32, key.len() as i32, v[0], v[1], v[2])
        } else {
            ae_session_set_vec3(key.as_ptr() as i32, key.len() as i32, v[0], v[1], v[2])
        }
    }
}
pub(crate) fn kv_set_string_raw(key: &str, val: &str, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_string(
                key.as_ptr() as i32,
                key.len() as i32,
                val.as_ptr() as i32,
                val.len() as i32,
            )
        } else {
            ae_session_set_string(
                key.as_ptr() as i32,
                key.len() as i32,
                val.as_ptr() as i32,
                val.len() as i32,
            )
        }
    }
}
pub(crate) fn kv_set_bytes_raw(key: &str, val: &[u8], travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_set_travel_bytes(
                key.as_ptr() as i32,
                key.len() as i32,
                val.as_ptr() as i32,
                val.len() as i32,
            )
        } else {
            ae_session_set_bytes(
                key.as_ptr() as i32,
                key.len() as i32,
                val.as_ptr() as i32,
                val.len() as i32,
            )
        }
    }
}
pub(crate) fn kv_get_bool_raw(key: &str, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_bool(key.as_ptr() as i32, key.len() as i32)
        } else {
            ae_session_get_bool(key.as_ptr() as i32, key.len() as i32)
        }
    }
}
pub(crate) fn kv_get_int_raw(key: &str, out: &mut i64, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_int(key.as_ptr() as i32, key.len() as i32, out as *mut i64 as i32)
        } else {
            ae_session_get_int(key.as_ptr() as i32, key.len() as i32, out as *mut i64 as i32)
        }
    }
}
pub(crate) fn kv_get_float_raw(key: &str, out: &mut f64, travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_float(key.as_ptr() as i32, key.len() as i32, out as *mut f64 as i32)
        } else {
            ae_session_get_float(key.as_ptr() as i32, key.len() as i32, out as *mut f64 as i32)
        }
    }
}
pub(crate) fn kv_get_vec3_raw(key: &str, out: &mut [f32; 3], travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_vec3(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
            )
        } else {
            ae_session_get_vec3(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
            )
        }
    }
}
pub(crate) fn kv_get_string_raw(key: &str, out: &mut [u8], travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_string(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
                out.len() as i32,
            )
        } else {
            ae_session_get_string(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
                out.len() as i32,
            )
        }
    }
}
pub(crate) fn kv_get_bytes_raw(key: &str, out: &mut [u8], travel: bool) -> i32 {
    unsafe {
        if travel {
            ae_scene_get_travel_bytes(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
                out.len() as i32,
            )
        } else {
            ae_session_get_bytes(
                key.as_ptr() as i32,
                key.len() as i32,
                out.as_mut_ptr() as i32,
                out.len() as i32,
            )
        }
    }
}
