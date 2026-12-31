// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime async-fiber guest memory staging helpers for [`HostSceneQuery`] (key/path bounds
//! pre-validation and POD/UTF-8 write-back relocation).

use super::linker::{PreparedQuery, StagedWriteBack};
use crate::abi_contract::read_guest_bytes;
use crate::host_dispatch::{HostQueryResult, HostSceneQuery, HostWorldQuery};
use ae_scripting::{MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_VALUE_BYTES};

fn immediate_err(query: HostSceneQuery, res: HostQueryResult) -> PreparedQuery {
    PreparedQuery {
        relocated: HostWorldQuery::Scene(query),
        write_back: StagedWriteBack::None,
        immediate_error: Some(res),
    }
}

fn check_out_bounds(guest_mem: &[u8], out_ptr: i32, len: usize) -> bool {
    !guest_mem.is_empty()
        && usize::try_from(out_ptr)
            .ok()
            .and_then(|start| start.checked_add(len))
            .is_some_and(|end| end <= guest_mem.len())
}

fn stage_out_only(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    out: (i32, i32),
    max_bytes: usize,
    build: impl FnOnce(i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    let valid_cap = usize::try_from(out.1)
        .ok()
        .filter(|&cap| check_out_bounds(guest_mem, out.0, cap));
    let Some(cap) = valid_cap else {
        return immediate_err(build(out.0, out.1), HostQueryResult::I32(-2));
    };
    let capped = cap.min(max_bytes);
    staged_bytes.resize(capped, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Scene(build(0, capped as i32)),
        write_back: StagedWriteBack::OnNonNegativeTruncated {
            dest_ptr: out.0,
            byte_cap: capped,
        },
        immediate_error: None,
    }
}

fn stage_key_with_pod_out(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    orig: HostSceneQuery,
    key: (i32, i32),
    out_pod: (i32, usize),
    build: impl FnOnce(i32, i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    if !check_out_bounds(guest_mem, out_pod.0, out_pod.1) {
        return immediate_err(orig, HostQueryResult::I32(-2));
    }
    let Ok(key_bytes) = read_guest_bytes(guest_mem, key.0, key.1, MAX_SESSION_KEY_LEN) else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    staged_bytes.resize(out_pod.1, 0);
    let k_ptr = staged_bytes.len() as i32;
    staged_bytes.extend_from_slice(key_bytes);
    PreparedQuery {
        relocated: HostWorldQuery::Scene(build(k_ptr, key_bytes.len() as i32, 0)),
        write_back: StagedWriteBack::OnPositiveCount {
            dest_ptr: out_pod.0,
            elem_size: out_pod.1,
        },
        immediate_error: None,
    }
}

fn stage_key_with_bytes_out(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    orig: HostSceneQuery,
    key: (i32, i32),
    out: (i32, i32),
    build: impl FnOnce(i32, i32, i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    let valid_cap = usize::try_from(out.1)
        .ok()
        .filter(|&cap| check_out_bounds(guest_mem, out.0, cap));
    let Some(cap) = valid_cap else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let Ok(key_bytes) = read_guest_bytes(guest_mem, key.0, key.1, MAX_SESSION_KEY_LEN) else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let capped = cap.min(MAX_SESSION_VALUE_BYTES);
    staged_bytes.resize(capped, 0);
    let k_ptr = staged_bytes.len() as i32;
    staged_bytes.extend_from_slice(key_bytes);
    PreparedQuery {
        relocated: HostWorldQuery::Scene(build(k_ptr, key_bytes.len() as i32, 0, capped as i32)),
        write_back: StagedWriteBack::OnNonNegativeTruncated {
            dest_ptr: out.0,
            byte_cap: capped,
        },
        immediate_error: None,
    }
}

fn stage_in_only(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    orig: HostSceneQuery,
    span: (i32, i32),
    max_bytes: usize,
    err_res: HostQueryResult,
    build: impl FnOnce(i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    let Ok(bytes) = read_guest_bytes(guest_mem, span.0, span.1, max_bytes) else {
        return immediate_err(orig, err_res);
    };
    staged_bytes.clear();
    staged_bytes.extend_from_slice(bytes);
    PreparedQuery {
        relocated: HostWorldQuery::Scene(build(0, bytes.len() as i32)),
        write_back: StagedWriteBack::None,
        immediate_error: None,
    }
}

/// Pre-validates and relocates guest linear-memory spans for [`HostSceneQuery`] before Wasmtime
/// suspends the async guest fiber.
pub(super) fn prepare_scene_query(
    query: HostSceneQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
) -> PreparedQuery {
    match query {
        HostSceneQuery::LoadByStr {
            ptr,
            len,
            mode_additive,
            async_preload,
            allow_activation,
            use_transition,
        } => stage_in_only(
            guest_mem,
            staged_bytes,
            query,
            (ptr, len),
            MAX_SCENE_PATH_LEN,
            HostQueryResult::I64(0),
            |p, l| HostSceneQuery::LoadByStr {
                ptr: p,
                len: l,
                mode_additive,
                async_preload,
                allow_activation,
                use_transition,
            },
        ),
        HostSceneQuery::CurrentName { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            (out_ptr, out_cap),
            MAX_SCENE_PATH_LEN,
            |p, c| HostSceneQuery::CurrentName {
                out_ptr: p,
                out_cap: c,
            },
        ),
        HostSceneQuery::CurrentPath { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            (out_ptr, out_cap),
            MAX_SCENE_PATH_LEN,
            |p, c| HostSceneQuery::CurrentPath {
                out_ptr: p,
                out_cap: c,
            },
        ),
        HostSceneQuery::IsLoaded { ptr, len } => stage_in_only(
            guest_mem,
            staged_bytes,
            query,
            (ptr, len),
            MAX_SCENE_PATH_LEN,
            HostQueryResult::I32(-2),
            |p, l| HostSceneQuery::IsLoaded { ptr: p, len: l },
        ),
        HostSceneQuery::KvGetBool {
            key_ptr,
            key_len,
            travel,
        } => stage_in_only(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            MAX_SESSION_KEY_LEN,
            HostQueryResult::I32(-2),
            |p, l| HostSceneQuery::KvGetBool {
                key_ptr: p,
                key_len: l,
                travel,
            },
        ),
        HostSceneQuery::SessionHas { key_ptr, key_len } => stage_in_only(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            MAX_SESSION_KEY_LEN,
            HostQueryResult::I32(-2),
            |p, l| HostSceneQuery::SessionHas {
                key_ptr: p,
                key_len: l,
            },
        ),
        HostSceneQuery::KvGetInt {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => stage_key_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            (out_ptr, 8),
            |kp, kl, op| HostSceneQuery::KvGetInt {
                key_ptr: kp,
                key_len: kl,
                out_ptr: op,
                travel,
            },
        ),
        HostSceneQuery::KvGetFloat {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => stage_key_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            (out_ptr, 8),
            |kp, kl, op| HostSceneQuery::KvGetFloat {
                key_ptr: kp,
                key_len: kl,
                out_ptr: op,
                travel,
            },
        ),
        HostSceneQuery::KvGetVec3 {
            key_ptr,
            key_len,
            out_ptr,
            travel,
        } => stage_key_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            (out_ptr, 12),
            |kp, kl, op| HostSceneQuery::KvGetVec3 {
                key_ptr: kp,
                key_len: kl,
                out_ptr: op,
                travel,
            },
        ),
        HostSceneQuery::KvGetString {
            key_ptr,
            key_len,
            out_ptr,
            out_cap,
            travel,
        } => stage_key_with_bytes_out(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            (out_ptr, out_cap),
            |kp, kl, op, oc| HostSceneQuery::KvGetString {
                key_ptr: kp,
                key_len: kl,
                out_ptr: op,
                out_cap: oc,
                travel,
            },
        ),
        HostSceneQuery::KvGetBytes {
            key_ptr,
            key_len,
            out_ptr,
            out_cap,
            travel,
        } => stage_key_with_bytes_out(
            guest_mem,
            staged_bytes,
            query,
            (key_ptr, key_len),
            (out_ptr, out_cap),
            |kp, kl, op, oc| HostSceneQuery::KvGetBytes {
                key_ptr: kp,
                key_len: kl,
                out_ptr: op,
                out_cap: oc,
                travel,
            },
        ),
        other => PreparedQuery {
            relocated: HostWorldQuery::Scene(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}
