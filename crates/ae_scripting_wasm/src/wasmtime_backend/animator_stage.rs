// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime async-fiber guest memory staging helpers for `HostAnimatorQuery` (`name_ptr`/`name_len`
//! pre-validation and `snprintf` output buffer write-back relocation).

use super::linker::{PreparedQuery, StagedWriteBack};
use crate::abi_contract::read_guest_bytes;
use crate::host_dispatch::{HostAnimatorQuery, HostQueryResult, HostWorldQuery};

const MAX_ANIM_NAME_BYTES: usize = 512;

fn stage_input_name(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    name_ptr: i32,
    name_len: i32,
    err_res: HostQueryResult,
    build: impl FnOnce(i32, i32) -> HostAnimatorQuery,
) -> PreparedQuery {
    let Ok(bytes) = read_guest_bytes(guest_mem, name_ptr, name_len, MAX_ANIM_NAME_BYTES) else {
        return PreparedQuery {
            relocated: HostWorldQuery::Animator(build(name_ptr, name_len)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(err_res),
        };
    };
    staged_bytes.extend_from_slice(bytes);
    PreparedQuery {
        relocated: HostWorldQuery::Animator(build(0, name_len)),
        write_back: StagedWriteBack::None,
        immediate_error: None,
    }
}

fn stage_output_snprintf(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    out_ptr: i32,
    out_cap: i32,
    build: impl FnOnce(i32, i32) -> HostAnimatorQuery,
) -> PreparedQuery {
    let valid_bounds = usize::try_from(out_cap)
        .ok()
        .zip(usize::try_from(out_ptr).ok())
        .and_then(|(cap, start)| start.checked_add(cap).map(|end| (cap, end)))
        .filter(|&(_, end)| end <= guest_mem.len());
    let Some((cap, _end)) = valid_bounds else {
        return PreparedQuery {
            relocated: HostWorldQuery::Animator(build(out_ptr, out_cap)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(-2)),
        };
    };
    let capped = cap.min(MAX_ANIM_NAME_BYTES);
    staged_bytes.resize(capped, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Animator(build(0, capped as i32)),
        write_back: StagedWriteBack::OnNonNegativeTruncated {
            dest_ptr: out_ptr,
            byte_cap: capped,
        },
        immediate_error: None,
    }
}

pub(super) fn prepare_animator_query(
    query: HostAnimatorQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
) -> PreparedQuery {
    match query {
        HostAnimatorQuery::ClipDuration {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
        } => stage_input_name(
            guest_mem,
            staged_bytes,
            name_ptr,
            name_len,
            HostQueryResult::F32(-2.0),
            |p, l| HostAnimatorQuery::ClipDuration {
                entity_bits,
                layer_id,
                name_ptr: p,
                name_len: l,
            },
        ),
        HostAnimatorQuery::StateEffectiveDuration {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
        } => stage_input_name(
            guest_mem,
            staged_bytes,
            name_ptr,
            name_len,
            HostQueryResult::F32(-2.0),
            |p, l| HostAnimatorQuery::StateEffectiveDuration {
                entity_bits,
                layer_id,
                name_ptr: p,
                name_len: l,
            },
        ),
        HostAnimatorQuery::PlayState {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
            normalized_time,
        } => stage_input_name(
            guest_mem,
            staged_bytes,
            name_ptr,
            name_len,
            HostQueryResult::I32(-2),
            |p, l| HostAnimatorQuery::PlayState {
                entity_bits,
                layer_id,
                name_ptr: p,
                name_len: l,
                normalized_time,
            },
        ),
        HostAnimatorQuery::CrossfadeState {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
            duration_secs,
        } => stage_input_name(
            guest_mem,
            staged_bytes,
            name_ptr,
            name_len,
            HostQueryResult::I32(-2),
            |p, l| HostAnimatorQuery::CrossfadeState {
                entity_bits,
                layer_id,
                name_ptr: p,
                name_len: l,
                duration_secs,
            },
        ),
        HostAnimatorQuery::StateName {
            entity_bits,
            layer_id,
            out_ptr,
            out_cap,
        } => stage_output_snprintf(guest_mem, staged_bytes, out_ptr, out_cap, |p, c| {
            HostAnimatorQuery::StateName {
                entity_bits,
                layer_id,
                out_ptr: p,
                out_cap: c,
            }
        }),
        HostAnimatorQuery::NextStateName {
            entity_bits,
            layer_id,
            out_ptr,
            out_cap,
        } => stage_output_snprintf(guest_mem, staged_bytes, out_ptr, out_cap, |p, c| {
            HostAnimatorQuery::NextStateName {
                entity_bits,
                layer_id,
                out_ptr: p,
                out_cap: c,
            }
        }),
        other => PreparedQuery {
            relocated: HostWorldQuery::Animator(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}
