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
    // Reuses `OnNonNegativeTruncated` strictly for its `>= 0` write-back guard;
    // `host_dispatch::scene::write_bytes_opt` rejects overflow with `-2` instead of truncating.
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
    max_key_bytes: usize,
    build: impl FnOnce(i32, i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    if !check_out_bounds(guest_mem, out_pod.0, out_pod.1) {
        return immediate_err(orig, HostQueryResult::I32(-2));
    }
    let Ok(key_bytes) = read_guest_bytes(guest_mem, key.0, key.1, max_key_bytes) else {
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
    limits: (usize, usize),
    build: impl FnOnce(i32, i32, i32, i32) -> HostSceneQuery,
) -> PreparedQuery {
    let valid_cap = usize::try_from(out.1)
        .ok()
        .filter(|&cap| check_out_bounds(guest_mem, out.0, cap));
    let Some(cap) = valid_cap else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let Ok(key_bytes) = read_guest_bytes(guest_mem, key.0, key.1, limits.0) else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let capped = cap.min(limits.1);
    staged_bytes.resize(capped, 0);
    let k_ptr = staged_bytes.len() as i32;
    staged_bytes.extend_from_slice(key_bytes);
    // Reuses `OnNonNegativeTruncated` strictly for its `>= 0` write-back guard;
    // `host_dispatch::scene::write_bytes_opt` rejects overflow with `-2` instead of truncating.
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
/// suspends the async guest fiber, enforcing `max_string_bytes`.
pub(super) fn prepare_scene_query(
    query: HostSceneQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_string_bytes: usize,
) -> PreparedQuery {
    let max_path = MAX_SCENE_PATH_LEN.min(max_string_bytes);
    let max_key = MAX_SESSION_KEY_LEN.min(max_string_bytes);
    let max_val = MAX_SESSION_VALUE_BYTES.min(max_string_bytes);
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
            max_path,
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
            max_path,
            |p, c| HostSceneQuery::CurrentName {
                out_ptr: p,
                out_cap: c,
            },
        ),
        HostSceneQuery::CurrentPath { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            (out_ptr, out_cap),
            max_path,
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
            max_path,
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
            max_key,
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
            max_key,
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
            max_key,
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
            max_key,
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
            max_key,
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
            (max_key, max_val),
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
            (max_key, max_val),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_scene_query_rejects_negative_cap_oob_and_oversized_inputs() {
        let mem = [0u8; 64];
        let mut staged = Vec::new();

        // Negative out_cap rejected with -2.
        let neg_cap = prepare_scene_query(
            HostSceneQuery::CurrentName {
                out_ptr: 0,
                out_cap: -4,
            },
            &mem,
            &mut staged,
            64,
        );
        assert!(matches!(
            neg_cap.immediate_error,
            Some(HostQueryResult::I32(-2))
        ));

        // Out-of-bounds out_ptr rejected with -2.
        let oob = prepare_scene_query(
            HostSceneQuery::CurrentPath {
                out_ptr: 60,
                out_cap: 16,
            },
            &mem,
            &mut staged,
            64,
        );
        assert!(matches!(
            oob.immediate_error,
            Some(HostQueryResult::I32(-2))
        ));

        // Oversized key under tightened max_string_bytes rejected with -2.
        let big_key = prepare_scene_query(
            HostSceneQuery::KvGetString {
                key_ptr: 0,
                key_len: 12,
                out_ptr: 16,
                out_cap: 16,
                travel: false,
            },
            &mem,
            &mut staged,
            8,
        );
        assert!(matches!(
            big_key.immediate_error,
            Some(HostQueryResult::I32(-2))
        ));

        // Oversized LoadByStr under tightened max_string_bytes rejected with I64(0).
        let big_path = prepare_scene_query(
            HostSceneQuery::LoadByStr {
                ptr: 0,
                len: 12,
                mode_additive: false,
                async_preload: false,
                allow_activation: true,
                use_transition: false,
            },
            &mem,
            &mut staged,
            8,
        );
        assert!(matches!(
            big_path.immediate_error,
            Some(HostQueryResult::I64(0))
        ));

        // Valid larger scratch buffer (32 > max_string_bytes=16) succeeds and caps staged bytes to 16.
        let capped = prepare_scene_query(
            HostSceneQuery::CurrentName {
                out_ptr: 0,
                out_cap: 32,
            },
            &mem,
            &mut staged,
            16,
        );
        assert!(capped.immediate_error.is_none());
        assert_eq!(staged.len(), 16);
    }
}
