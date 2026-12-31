// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side scene lifecycle command buffering (`SceneScriptCommand`) and synchronous
//! `SceneReadCache` query/op-allocation dispatch shared across `Wasmi` and `Wasmtime`.
//!
//! All `scene_handle` and `op_id` values cross the C-ABI as lossless non-negative `i64` integers.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use crate::abi_contract::{read_guest_bytes, read_guest_utf8, write_guest_bytes, write_guest_pod};
use ae_ecs::Entity;
use ae_plugin_api::{PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
use ae_scripting::{
    MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_VALUE_BYTES, SceneReadCache,
    SceneScriptCommand, SceneTargetRef, ScriptReadView, SessionValueRef, parse_scene_target_str,
    sanitize_session_key,
};

/// Synchronous WASM scene/session queries and `op_id`-allocating transition calls.
#[derive(Debug, Clone, Copy)]
pub enum HostSceneQuery {
    /// Loads a scene by UTF-8 alias or `.aeworld` path, returning lossless `op_id: i64` (`0` on error).
    LoadByStr {
        ptr: i32,
        len: i32,
        mode_additive: bool,
        async_preload: bool,
        allow_activation: bool,
        use_transition: bool,
    },
    /// Loads a scene by build index `u32`, returning lossless `op_id: i64` (`0` on error).
    LoadByIndex {
        build_index: u32,
        mode_additive: bool,
        async_preload: bool,
        allow_activation: bool,
        use_transition: bool,
    },
    /// Reloads the active scene, returning lossless `op_id: i64` (`0` on error).
    Reload,
    /// Unloads `scene_handle: i64`, returning lossless `op_id: i64` (`0` on error).
    Unload { scene_handle: i64 },
    /// Returns normalized progress `[0.0, 1.0]` for `op_id: i64`.
    OpProgress { op_id: i64 },
    /// Returns ABI op state code (`0..=7`, `-1` unknown) for `op_id: i64`.
    OpState { op_id: i64 },
    /// Returns `1` when `op_id: i64` is in `ReadyToActivate`, else `0`.
    OpIsReady { op_id: i64 },
    /// Writes active scene alias UTF-8 bytes into `(out_ptr, out_cap)`.
    CurrentName { out_ptr: i32, out_cap: i32 },
    /// Writes active scene VFS path UTF-8 bytes into `(out_ptr, out_cap)`.
    CurrentPath { out_ptr: i32, out_cap: i32 },
    /// Returns active scene handle (`0` when invalid).
    CurrentHandle,
    /// Returns count of currently loaded scenes.
    LoadedCount,
    /// Checks whether UTF-8 alias or VFS path is loaded (`1`/`0`/`-2`).
    IsLoaded { ptr: i32, len: i32 },
    /// Reads boolean value from `SessionStore` or `active_travel_params` (`1`/`0`/`-1`/`-2`).
    KvGetBool {
        key_ptr: i32,
        key_len: i32,
        travel: bool,
    },
    /// Writes `i64` value to `out_ptr` (`1` found / `0` missing / `-2` OOB).
    KvGetInt {
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        travel: bool,
    },
    /// Writes `f64` value to `out_ptr` (`1` found / `0` missing / `-2` OOB).
    KvGetFloat {
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        travel: bool,
    },
    /// Writes `[f32; 3]` value to `out_ptr` (`1` found / `0` missing / `-2` OOB).
    KvGetVec3 {
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        travel: bool,
    },
    /// Writes UTF-8 string bytes to `(out_ptr, out_cap)` (`>=0`/`-1`/`-2`).
    KvGetString {
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
        travel: bool,
    },
    /// Writes raw bytes to `(out_ptr, out_cap)` (`>=0`/`-1`/`-2`).
    KvGetBytes {
        key_ptr: i32,
        key_len: i32,
        out_ptr: i32,
        out_cap: i32,
        travel: bool,
    },
    /// Returns `1` when key exists in `SessionStore`, `0` if absent, `-2` on bad key.
    SessionHas { key_ptr: i32, key_len: i32 },
}

fn has_valid_out_bounds(mem: &[u8], out_ptr: i32, byte_len: usize) -> bool {
    !mem.is_empty()
        && usize::try_from(out_ptr)
            .ok()
            .and_then(|start| start.checked_add(byte_len))
            .is_some_and(|end| end <= mem.len())
}

fn write_bytes_opt(
    mem: &mut [u8],
    bytes: Option<&[u8]>,
    out_ptr: i32,
    out_cap: i32,
    max_len: usize,
) -> HostQueryResult {
    let Some(cap) = usize::try_from(out_cap)
        .ok()
        .filter(|&c| has_valid_out_bounds(mem, out_ptr, c))
    else {
        return HostQueryResult::I32(-2);
    };
    let effective_cap = cap.min(max_len);
    let Some(data) = bytes else {
        return HostQueryResult::I32(-1);
    };
    if data.len() > effective_cap || write_guest_bytes(mem, out_ptr, data).is_err() {
        return HostQueryResult::I32(-2);
    }
    HostQueryResult::I32(i32::try_from(data.len()).unwrap_or(-2))
}

fn write_pod_opt<T: bytemuck::Pod>(
    mem: &mut [u8],
    val: Option<T>,
    out_ptr: i32,
) -> HostQueryResult {
    if !has_valid_out_bounds(mem, out_ptr, core::mem::size_of::<T>()) {
        return HostQueryResult::I32(-2);
    }
    match val {
        Some(v) => match write_guest_pod(mem, out_ptr, &v) {
            Ok(()) => HostQueryResult::I32(1),
            Err(_) => HostQueryResult::I32(-2),
        },
        None => HostQueryResult::I32(0),
    }
}

fn read_clean_key(mem: &[u8], ptr: i32, len: i32, max_key_bytes: usize) -> Option<String> {
    let raw = read_guest_utf8(mem, ptr, len, max_key_bytes).ok()?;
    sanitize_session_key(raw)
}

fn lookup_kv<'a>(
    cache: Option<&'a SceneReadCache>,
    key: &str,
    travel: bool,
) -> Option<SessionValueRef<'a>> {
    if travel {
        cache?.travel_param_ref(key)
    } else {
        cache?.session_value_ref(key)
    }
}

fn allocate_and_push_load(
    cache: Option<&SceneReadCache>,
    host_buf: &mut HostStateBuffer,
    target: SceneTargetRef,
    mode_additive: bool,
    async_preload: bool,
    allow_activation: bool,
    use_transition: bool,
) -> HostQueryResult {
    let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
        return HostQueryResult::I64(0);
    };
    let Some(raw) = op_id.to_i64_lossless() else {
        return HostQueryResult::I64(0);
    };
    host_buf.push_ext_cmd_direct(SceneScriptCommand::Load {
        op_id,
        target,
        mode: if mode_additive {
            SceneLoadMode::Additive
        } else {
            SceneLoadMode::Single
        },
        async_preload,
        allow_activation,
        use_transition_scene: use_transition,
    });
    HostQueryResult::I64(raw)
}

/// Evaluates synchronous WASM scene/session queries and op-allocating transition commands,
/// enforcing `max_string_bytes` consistently across `Wasmi` and `Wasmtime`.
pub(super) fn resolve_wasm_scene_query(
    q: HostSceneQuery,
    mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
    max_string_bytes: usize,
) -> HostQueryResult {
    let max_path = MAX_SCENE_PATH_LEN.min(max_string_bytes);
    let max_key = MAX_SESSION_KEY_LEN.min(max_string_bytes);
    let max_val = MAX_SESSION_VALUE_BYTES.min(max_string_bytes);
    let cache = read.extensions.and_then(|e| e.get::<SceneReadCache>());
    match q {
        HostSceneQuery::LoadByStr {
            ptr,
            len,
            mode_additive,
            async_preload,
            allow_activation,
            use_transition,
        } => {
            let Ok(raw) = read_guest_utf8(mem, ptr, len, max_path) else {
                return HostQueryResult::I64(0);
            };
            let Some(target) = parse_scene_target_str(raw) else {
                return HostQueryResult::I64(0);
            };
            allocate_and_push_load(
                cache,
                host_buf,
                target,
                mode_additive,
                async_preload,
                allow_activation,
                use_transition,
            )
        }
        HostSceneQuery::LoadByIndex {
            build_index,
            mode_additive,
            async_preload,
            allow_activation,
            use_transition,
        } => allocate_and_push_load(
            cache,
            host_buf,
            SceneTargetRef::ByBuildIndex(build_index),
            mode_additive,
            async_preload,
            allow_activation,
            use_transition,
        ),
        HostSceneQuery::Reload => {
            let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
                return HostQueryResult::I64(0);
            };
            let Some(raw) = op_id.to_i64_lossless() else {
                return HostQueryResult::I64(0);
            };
            host_buf.push_ext_cmd_direct(SceneScriptCommand::Reload {
                op_id,
                async_preload: false,
                allow_activation: true,
            });
            HostQueryResult::I64(raw)
        }
        HostSceneQuery::Unload { scene_handle } => {
            let Some(handle) = SceneHandle::from_i64_lossless(scene_handle)
                .filter(|h| h.is_valid() && !h.is_persistent())
            else {
                return HostQueryResult::I64(0);
            };
            let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
                return HostQueryResult::I64(0);
            };
            let Some(raw) = op_id.to_i64_lossless() else {
                return HostQueryResult::I64(0);
            };
            host_buf.push_ext_cmd_direct(SceneScriptCommand::Unload {
                op_id,
                scene_handle: handle,
            });
            HostQueryResult::I64(raw)
        }
        HostSceneQuery::OpProgress { op_id } => {
            let p = SceneOpId::from_i64_lossless(op_id)
                .filter(|id| id.is_valid())
                .and_then(|id| cache.map(|c| c.op_progress(id)))
                .unwrap_or(0.0);
            HostQueryResult::F32(p)
        }
        HostSceneQuery::OpState { op_id } => {
            let code = SceneOpId::from_i64_lossless(op_id)
                .filter(|id| id.is_valid())
                .and_then(|id| cache?.op_state(id))
                .map_or(-1, |s| i32::try_from(s.to_abi_code()).unwrap_or(-1));
            HostQueryResult::I32(code)
        }
        HostSceneQuery::OpIsReady { op_id } => {
            let ready = SceneOpId::from_i64_lossless(op_id)
                .filter(|id| id.is_valid())
                .is_some_and(|id| cache.is_some_and(|c| c.op_is_ready(id)));
            HostQueryResult::I32(i32::from(ready))
        }
        HostSceneQuery::CurrentName { out_ptr, out_cap } => write_bytes_opt(
            mem,
            Some(cache.map_or(&[][..], |c| c.active_name().as_bytes())),
            out_ptr,
            out_cap,
            max_path,
        ),
        HostSceneQuery::CurrentPath { out_ptr, out_cap } => write_bytes_opt(
            mem,
            Some(cache.map_or(&[][..], |c| c.active_path().as_bytes())),
            out_ptr,
            out_cap,
            max_path,
        ),
        HostSceneQuery::CurrentHandle => HostQueryResult::I64(
            cache.map_or(0, |c| c.active_scene().to_i64_lossless().unwrap_or(0)),
        ),
        HostSceneQuery::LoadedCount => HostQueryResult::I32(
            cache.map_or(0, |c| i32::try_from(c.loaded_count()).unwrap_or(i32::MAX)),
        ),
        HostSceneQuery::IsLoaded { ptr, len } => {
            let Ok(needle) = read_guest_utf8(mem, ptr, len, max_path) else {
                return HostQueryResult::I32(-2);
            };
            HostQueryResult::I32(i32::from(cache.is_some_and(|c| c.is_scene_loaded(needle))))
        }
        HostSceneQuery::KvGetBool {
            key_ptr,
            key_len,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::Bool(b)) => HostQueryResult::I32(i32::from(b)),
                _ => HostQueryResult::I32(-1),
            }
        }
        HostSceneQuery::KvGetInt {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            let val = match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::Int(v)) => Some(v),
                _ => None,
            };
            write_pod_opt(mem, val, out_ptr)
        }
        HostSceneQuery::KvGetFloat {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            let val = match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::Float(v)) => Some(v),
                _ => None,
            };
            write_pod_opt(mem, val, out_ptr)
        }
        HostSceneQuery::KvGetVec3 {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            let val = match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::Vec3(v)) => Some(v),
                _ => None,
            };
            write_pod_opt(mem, val, out_ptr)
        }
        HostSceneQuery::KvGetString {
            key_ptr,
            key_len,
            out_ptr,
            out_cap,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            let bytes = match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::String(s)) => Some(s.as_bytes()),
                _ => None,
            };
            write_bytes_opt(mem, bytes, out_ptr, out_cap, max_val)
        }
        HostSceneQuery::KvGetBytes {
            key_ptr,
            key_len,
            out_ptr,
            out_cap,
            travel,
        } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            let bytes = match lookup_kv(cache, &key, travel) {
                Some(SessionValueRef::Bytes(b)) => Some(b),
                _ => None,
            };
            write_bytes_opt(mem, bytes, out_ptr, out_cap, max_val)
        }
        HostSceneQuery::SessionHas { key_ptr, key_len } => {
            let Some(key) = read_clean_key(mem, key_ptr, key_len, max_key) else {
                return HostQueryResult::I32(-2);
            };
            HostQueryResult::I32(i32::from(cache.is_some_and(|c| c.has_session_key(&key))))
        }
    }
}

impl HostStateBuffer {
    fn queue_kv_write(
        &mut self,
        mem: &[u8],
        key: (i32, i32),
        travel: bool,
        value: ae_scripting::SessionValue,
        max_string_bytes: usize,
    ) -> i32 {
        let Some(clean_key) =
            read_clean_key(mem, key.0, key.1, MAX_SESSION_KEY_LEN.min(max_string_bytes))
        else {
            return 0;
        };
        let cmd = if travel {
            SceneScriptCommand::set_travel_param(&clean_key, value)
        } else {
            SceneScriptCommand::session_set(&clean_key, value)
        };
        let Some(cmd) = cmd else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SceneScriptCommand::SetActiveScene` (`1` = queued, `0` = invalid handle).
    pub fn queue_scene_set_active(&mut self, handle: i64) -> i32 {
        let Some(cmd) =
            SceneHandle::from_i64_lossless(handle).and_then(SceneScriptCommand::set_active_scene)
        else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SceneScriptCommand::SetAllowActivation`.
    pub fn queue_scene_allow_activation(&mut self, op_id: i64, allow: bool) -> i32 {
        let Some(cmd) = SceneOpId::from_i64_lossless(op_id)
            .and_then(|id| SceneScriptCommand::set_allow_activation(id, allow))
        else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SceneScriptCommand::CancelOp`.
    pub fn queue_scene_cancel(&mut self, op_id: i64) -> i32 {
        let Some(cmd) = SceneOpId::from_i64_lossless(op_id).and_then(SceneScriptCommand::cancel_op)
        else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SceneScriptCommand::SetPersistAcrossScenes`.
    pub fn queue_scene_set_persistent(
        &mut self,
        entity_bits: u64,
        persist: bool,
        unique_by_guid: bool,
    ) -> i32 {
        if Entity::from_bits(entity_bits).is_none() {
            return 0;
        }
        let policy = if unique_by_guid {
            PersistPolicy::UniqueBySourceGuid
        } else {
            PersistPolicy::AllowDuplicateRemap
        };
        let Some(cmd) = SceneScriptCommand::set_persist(entity_bits, persist, policy) else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SceneScriptCommand::MoveEntityToScene`.
    pub fn queue_scene_move_entity(&mut self, entity_bits: u64, handle: i64) -> i32 {
        if Entity::from_bits(entity_bits).is_none() {
            return 0;
        }
        let Some(cmd) = SceneHandle::from_i64_lossless(handle)
            .and_then(|h| SceneScriptCommand::move_entity(entity_bits, h))
        else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues boolean `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_bool(
        &mut self,
        mem: &[u8],
        key_ptr: i32,
        key_len: i32,
        value: bool,
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        self.queue_kv_write(
            mem,
            (key_ptr, key_len),
            travel,
            ae_scripting::SessionValue::Bool(value),
            max_string_bytes,
        )
    }

    /// Queues integer `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_int(
        &mut self,
        mem: &[u8],
        key_ptr: i32,
        key_len: i32,
        value: i64,
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        self.queue_kv_write(
            mem,
            (key_ptr, key_len),
            travel,
            ae_scripting::SessionValue::Int(value),
            max_string_bytes,
        )
    }

    /// Queues float `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_float(
        &mut self,
        mem: &[u8],
        key_ptr: i32,
        key_len: i32,
        value: f64,
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        self.queue_kv_write(
            mem,
            (key_ptr, key_len),
            travel,
            ae_scripting::SessionValue::Float(value),
            max_string_bytes,
        )
    }

    /// Queues `Vec3` `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_vec3(
        &mut self,
        mem: &[u8],
        key_ptr: i32,
        key_len: i32,
        v: [f32; 3],
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        self.queue_kv_write(
            mem,
            (key_ptr, key_len),
            travel,
            ae_scripting::SessionValue::Vec3(v),
            max_string_bytes,
        )
    }

    /// Queues UTF-8 string `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_string(
        &mut self,
        mem: &[u8],
        key: (i32, i32),
        val: (i32, i32),
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        let max_val = MAX_SESSION_VALUE_BYTES.min(max_string_bytes);
        let Ok(s) = read_guest_utf8(mem, val.0, val.1, max_val) else {
            return 0;
        };
        let owned = s.to_owned();
        self.queue_kv_write(
            mem,
            key,
            travel,
            ae_scripting::SessionValue::String(owned),
            max_string_bytes,
        )
    }

    /// Queues raw byte blob `SessionSet` or `SetTravelParam`.
    pub fn queue_scene_kv_bytes(
        &mut self,
        mem: &[u8],
        key: (i32, i32),
        val: (i32, i32),
        travel: bool,
        max_string_bytes: usize,
    ) -> i32 {
        let max_val = MAX_SESSION_VALUE_BYTES.min(max_string_bytes);
        let Ok(b) = read_guest_bytes(mem, val.0, val.1, max_val) else {
            return 0;
        };
        let owned = b.to_vec();
        self.queue_kv_write(
            mem,
            key,
            travel,
            ae_scripting::SessionValue::Bytes(owned),
            max_string_bytes,
        )
    }

    /// Queues `SessionScriptCommand::SessionRemove`.
    pub fn queue_session_remove(
        &mut self,
        mem: &[u8],
        key_ptr: i32,
        key_len: i32,
        max_string_bytes: usize,
    ) -> i32 {
        let Some(key) = read_clean_key(
            mem,
            key_ptr,
            key_len,
            MAX_SESSION_KEY_LEN.min(max_string_bytes),
        ) else {
            return 0;
        };
        let Some(cmd) = SceneScriptCommand::session_remove(&key) else {
            return 0;
        };
        self.push_ext_cmd_direct(cmd);
        1
    }

    /// Queues `SessionScriptCommand::SessionClear`.
    pub fn queue_session_clear(&mut self) {
        self.push_ext_cmd_direct(SceneScriptCommand::SessionClear);
    }
}
