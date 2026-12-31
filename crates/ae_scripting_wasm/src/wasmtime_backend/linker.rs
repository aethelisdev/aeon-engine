// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared Wasmtime `"aeon"` C-ABI linker, async fiber query bridge, and uniform guest-memory
//! staging helpers delegating 100% of query/mutation semantics to `host_dispatch`.

use super::animator_stage::prepare_animator_query;
use super::instance::WasmtimeStoreState;
use super::physics_2d_stage::prepare_physics_2d_query;
use super::scene_stage::prepare_scene_query;
use super::ui_stage::prepare_ui_query;
use crate::abi_contract::{EXPORT_MEMORY, read_guest_bytes, write_guest_bytes};
use crate::host_dispatch::{HostQueryResult, HostSpriteQuery, HostStateBuffer, HostWorldQuery};
use crate::types::{BatchTransformEntry, WasmRaycastHit, WasmSandboxLimits};
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};
use std::sync::{Arc, Mutex};
use wasmtime::{Caller, Engine, Error, Extern, Linker, Memory};

/// Shared query staging mailbox coordinating a single [`super::instance::WasmtimeInstance`]
/// store's async host-query fibers with the synchronous host stack loop (`0` per-frame allocs
/// once warm; zero cross-instance locks).
#[derive(Debug)]
pub struct WasmtimeQueryExchange {
    /// Query waiting for synchronous `&World`/`&PhysicsWorld`/`&InputManager` resolution.
    pub pending_query: Option<HostWorldQuery>,
    /// Reusable temporary byte buffer carrying relocated query inputs/outputs cleanly across yield.
    pub staged_bytes: Vec<u8>,
    /// Scalar result written back by the host loop prior to resuming the fiber.
    pub result: HostQueryResult,
    /// Temporary `O(1)` swapped host state while resolving `pending_query`.
    pub host: HostStateBuffer,
}

impl Default for WasmtimeQueryExchange {
    fn default() -> Self {
        Self {
            pending_query: None,
            staged_bytes: Vec::new(),
            result: HostQueryResult::None,
            host: HostStateBuffer::default(),
        }
    }
}

struct YieldOnceFuture {
    yielded: bool,
}

impl Future for YieldOnceFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.yielded {
            Poll::Ready(())
        } else {
            self.yielded = true;
            Poll::Pending
        }
    }
}

pub(super) fn caller_memory<T>(caller: &mut Caller<'_, T>) -> Result<Memory, Error> {
    caller
        .get_export(EXPORT_MEMORY)
        .and_then(Extern::into_memory)
        .ok_or_else(|| Error::msg("WASM module must export linear memory 'memory'"))
}

pub(super) enum StagedWriteBack {
    None,
    OnSuccessOne {
        dest_ptr: i32,
        byte_len: usize,
    },
    OnPositiveCount {
        dest_ptr: i32,
        elem_size: usize,
    },
    AlwaysRange {
        dest_ptr: i32,
        src_start: usize,
        byte_len: usize,
    },
    OnNonNegativeTruncated {
        dest_ptr: i32,
        byte_cap: usize,
    },
    OnNonNegativeTruncatedElems {
        dest_ptr: i32,
        elem_size: usize,
        elem_cap: usize,
    },
}

pub(super) struct PreparedQuery {
    pub(super) relocated: HostWorldQuery,
    pub(super) write_back: StagedWriteBack,
    pub(super) immediate_error: Option<HostQueryResult>,
}

fn prepare_query_stage(
    query: HostWorldQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    limits: &WasmSandboxLimits,
) -> PreparedQuery {
    staged_bytes.clear();
    match query {
        HostWorldQuery::GetPosition {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(12, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetPosition {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 12,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetWorldPosition {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(12, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetWorldPosition {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 12,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetRotationQuat {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(16, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetRotationQuat {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 16,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetScale {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(12, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetScale {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 12,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetLinearVelocity {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(12, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetLinearVelocity {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 12,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetLightParams {
            entity_bits,
            out_ptr,
        } => {
            staged_bytes.resize(16, 0);
            PreparedQuery {
                relocated: HostWorldQuery::GetLightParams {
                    entity_bits,
                    out_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_ptr,
                    byte_len: 16,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::PhysicsRaycast {
            origin,
            direction,
            max_dist,
            exclude_entity_bits,
            exclude_sensors,
            out_hit_ptr,
        } => {
            let size = core::mem::size_of::<WasmRaycastHit>();
            staged_bytes.resize(size, 0);
            PreparedQuery {
                relocated: HostWorldQuery::PhysicsRaycast {
                    origin,
                    direction,
                    max_dist,
                    exclude_entity_bits,
                    exclude_sensors,
                    out_hit_ptr: 0,
                },
                write_back: StagedWriteBack::OnSuccessOne {
                    dest_ptr: out_hit_ptr,
                    byte_len: size,
                },
                immediate_error: None,
            }
        }
        HostWorldQuery::GetChildren {
            entity_bits,
            out_ptr,
            out_cap,
        } => prepare_slice_query(
            out_ptr,
            out_cap,
            8,
            limits.max_string_bytes,
            staged_bytes,
            |capped| HostWorldQuery::GetChildren {
                entity_bits,
                out_ptr: 0,
                out_cap: capped,
            },
        ),
        HostWorldQuery::PhysicsOverlapSphere {
            center,
            radius,
            exclude_sensors,
            out_ptr,
            out_cap,
        } => prepare_slice_query(
            out_ptr,
            out_cap,
            8,
            limits.max_string_bytes,
            staged_bytes,
            |capped| HostWorldQuery::PhysicsOverlapSphere {
                center,
                radius,
                exclude_sensors,
                out_ptr: 0,
                out_cap: capped,
            },
        ),
        HostWorldQuery::FindByTag {
            tag_sym,
            out_ptr,
            out_cap,
        } => prepare_slice_query(
            out_ptr,
            out_cap,
            8,
            limits.max_string_bytes,
            staged_bytes,
            |capped| HostWorldQuery::FindByTag {
                tag_sym,
                out_ptr: 0,
                out_cap: capped,
            },
        ),
        HostWorldQuery::GetScriptProperty {
            entity_bits,
            prop_sym,
            out_ptr,
            out_cap,
        } => prepare_slice_query(
            out_ptr,
            out_cap,
            1,
            limits.max_string_bytes,
            staged_bytes,
            |capped| HostWorldQuery::GetScriptProperty {
                entity_bits,
                prop_sym,
                out_ptr: 0,
                out_cap: capped,
            },
        ),
        HostWorldQuery::BatchGetTransforms {
            ids_ptr,
            out_ptr,
            count,
        } => prepare_batch_get(ids_ptr, out_ptr, count, guest_mem, staged_bytes, limits),
        HostWorldQuery::CallScript {
            target_entity_bits,
            script_sym,
            fn_sym,
            payload_ptr,
            payload_len,
        } => {
            let Ok(slice) =
                read_guest_bytes(guest_mem, payload_ptr, payload_len, limits.max_string_bytes)
            else {
                return PreparedQuery {
                    relocated: query,
                    write_back: StagedWriteBack::None,
                    immediate_error: Some(HostQueryResult::I32(0)),
                };
            };
            staged_bytes.extend_from_slice(slice);
            PreparedQuery {
                relocated: HostWorldQuery::CallScript {
                    target_entity_bits,
                    script_sym,
                    fn_sym,
                    payload_ptr: 0,
                    payload_len,
                },
                write_back: StagedWriteBack::None,
                immediate_error: None,
            }
        }
        HostWorldQuery::Sprite(sprite) => prepare_sprite_query(sprite, guest_mem, staged_bytes),
        HostWorldQuery::Animator(anim) => prepare_animator_query(anim, guest_mem, staged_bytes),
        HostWorldQuery::Physics2D(p2d) => {
            prepare_physics_2d_query(p2d, guest_mem, staged_bytes, limits.max_string_bytes)
        }
        HostWorldQuery::Ui(ui) => {
            prepare_ui_query(ui, guest_mem, staged_bytes, limits.max_string_bytes)
        }
        HostWorldQuery::Scene(scene) => {
            prepare_scene_query(scene, guest_mem, staged_bytes, limits.max_string_bytes)
        }
        other => PreparedQuery {
            relocated: other,
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}

fn prepare_sprite_out_pod(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    out_ptr: i32,
    byte_len: usize,
    build_relocated: impl FnOnce(i32) -> HostSpriteQuery,
) -> PreparedQuery {
    let valid_bounds = usize::try_from(out_ptr)
        .ok()
        .and_then(|start| start.checked_add(byte_len))
        .is_some_and(|end| end <= guest_mem.len());
    if !valid_bounds {
        return PreparedQuery {
            relocated: HostWorldQuery::Sprite(build_relocated(out_ptr)),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(-2)),
        };
    }
    staged_bytes.resize(byte_len, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Sprite(build_relocated(0)),
        write_back: StagedWriteBack::OnSuccessOne {
            dest_ptr: out_ptr,
            byte_len,
        },
        immediate_error: None,
    }
}

fn prepare_sprite_query(
    query: HostSpriteQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
) -> PreparedQuery {
    match query {
        HostSpriteQuery::GetSize {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 8, |p| {
            HostSpriteQuery::GetSize {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::GetSlicedBorders {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 16, |p| {
            HostSpriteQuery::GetSlicedBorders {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::GetTint {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 16, |p| {
            HostSpriteQuery::GetTint {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::GetSortingLayer {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostSpriteQuery::GetSortingLayer {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::GetOrderInLayer {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 4, |p| {
            HostSpriteQuery::GetOrderInLayer {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::GetUvRect {
            entity_bits,
            out_ptr,
        } => prepare_sprite_out_pod(guest_mem, staged_bytes, out_ptr, 16, |p| {
            HostSpriteQuery::GetUvRect {
                entity_bits,
                out_ptr: p,
            }
        }),
        HostSpriteQuery::SetTexture {
            entity_bits,
            ptr,
            len,
        } => {
            let Ok(bytes) = read_guest_bytes(guest_mem, ptr, len, 512) else {
                return PreparedQuery {
                    relocated: HostWorldQuery::Sprite(query),
                    write_back: StagedWriteBack::None,
                    immediate_error: Some(HostQueryResult::I32(-2)),
                };
            };
            staged_bytes.extend_from_slice(bytes);
            PreparedQuery {
                relocated: HostWorldQuery::Sprite(HostSpriteQuery::SetTexture {
                    entity_bits,
                    ptr: 0,
                    len,
                }),
                write_back: StagedWriteBack::None,
                immediate_error: None,
            }
        }
        other => PreparedQuery {
            relocated: HostWorldQuery::Sprite(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}

fn prepare_slice_query(
    out_ptr: i32,
    out_cap: i32,
    elem_size: usize,
    max_bytes: usize,
    staged_bytes: &mut Vec<u8>,
    build: impl FnOnce(i32) -> HostWorldQuery,
) -> PreparedQuery {
    let Ok(cap) = usize::try_from(out_cap) else {
        return PreparedQuery {
            relocated: build(0),
            write_back: StagedWriteBack::None,
            immediate_error: Some(HostQueryResult::I32(-1)),
        };
    };
    let max_elems = max_bytes / elem_size;
    let capped = cap.min(max_elems);
    staged_bytes.resize(capped * elem_size, 0);
    PreparedQuery {
        relocated: build(capped as i32),
        write_back: StagedWriteBack::OnPositiveCount {
            dest_ptr: out_ptr,
            elem_size,
        },
        immediate_error: None,
    }
}

fn prepare_batch_get(
    ids_ptr: i32,
    out_ptr: i32,
    count: i32,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    limits: &WasmSandboxLimits,
) -> PreparedQuery {
    let fail = || PreparedQuery {
        relocated: HostWorldQuery::BatchGetTransforms {
            ids_ptr: 0,
            out_ptr: 0,
            count: 0,
        },
        write_back: StagedWriteBack::None,
        immediate_error: Some(HostQueryResult::I32(-1)),
    };
    let Ok(count_usize) = usize::try_from(count) else {
        return fail();
    };
    if count_usize > limits.max_batch_items {
        return fail();
    }
    let Some(ids_bytes) = count_usize.checked_mul(8) else {
        return fail();
    };
    let Some(out_bytes) = count_usize.checked_mul(core::mem::size_of::<BatchTransformEntry>())
    else {
        return fail();
    };
    let Ok(ids_raw) = read_guest_bytes(guest_mem, ids_ptr, ids_bytes as i32, ids_bytes) else {
        return fail();
    };
    let Ok(out_start) = usize::try_from(out_ptr) else {
        return fail();
    };
    if out_start
        .checked_add(out_bytes)
        .is_none_or(|end| end > guest_mem.len())
    {
        return fail();
    }

    staged_bytes.resize(ids_bytes + out_bytes, 0);
    staged_bytes[..ids_bytes].copy_from_slice(ids_raw);
    PreparedQuery {
        relocated: HostWorldQuery::BatchGetTransforms {
            ids_ptr: 0,
            out_ptr: ids_bytes as i32,
            count,
        },
        write_back: StagedWriteBack::AlwaysRange {
            dest_ptr: out_ptr,
            src_start: ids_bytes,
            byte_len: out_bytes,
        },
        immediate_error: None,
    }
}

pub(super) async fn await_world_query(
    mut caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> HostQueryResult {
    let mem_opt = caller
        .get_export(EXPORT_MEMORY)
        .and_then(Extern::into_memory);
    let limits = caller.data().limits;
    let exchange: Arc<Mutex<WasmtimeQueryExchange>> = Arc::clone(&caller.data().exchange);

    let prepared = {
        let mut ex = exchange.lock().unwrap_or_else(|e| e.into_inner());
        let prep = match mem_opt {
            Some(mem) => {
                prepare_query_stage(query, mem.data(&caller), &mut ex.staged_bytes, &limits)
            }
            None => prepare_query_stage(query, &[], &mut ex.staged_bytes, &limits),
        };
        if let Some(imm) = prep.immediate_error {
            return imm;
        }
        core::mem::swap(&mut ex.host, &mut caller.data_mut().host);
        ex.pending_query = Some(prep.relocated);
        prep.write_back
    };

    YieldOnceFuture { yielded: false }.await;

    let mut ex = exchange.lock().unwrap_or_else(|e| e.into_inner());
    core::mem::swap(&mut ex.host, &mut caller.data_mut().host);
    let mut res = ex.result;
    if let Some(mem) = mem_opt {
        res = apply_write_back(res, prepared, &ex.staged_bytes, mem.data_mut(&mut caller));
    } else if !matches!(prepared, StagedWriteBack::None) {
        res = match res {
            HostQueryResult::I32(_) => HostQueryResult::I32(0),
            other => other,
        };
    }
    res
}

fn apply_write_back(
    res: HostQueryResult,
    write_back: StagedWriteBack,
    staged: &[u8],
    guest_mem: &mut [u8],
) -> HostQueryResult {
    match write_back {
        StagedWriteBack::None => res,
        StagedWriteBack::OnSuccessOne { dest_ptr, byte_len } => {
            if matches!(res, HostQueryResult::I32(1))
                && write_guest_bytes(guest_mem, dest_ptr, &staged[..byte_len]).is_err()
            {
                return HostQueryResult::I32(0);
            }
            res
        }
        StagedWriteBack::OnPositiveCount {
            dest_ptr,
            elem_size,
        } => {
            if let HostQueryResult::I32(count) = res
                && count > 0
            {
                let total = (count as usize).saturating_mul(elem_size);
                if staged
                    .get(..total)
                    .is_none_or(|slice| write_guest_bytes(guest_mem, dest_ptr, slice).is_err())
                {
                    return HostQueryResult::I32(-1);
                }
            }
            res
        }
        StagedWriteBack::AlwaysRange {
            dest_ptr,
            src_start,
            byte_len,
        } => {
            if let HostQueryResult::I32(n) = res
                && n >= 0
            {
                let slice = staged.get(src_start..src_start + byte_len).unwrap_or(&[]);
                if write_guest_bytes(guest_mem, dest_ptr, slice).is_err() {
                    return HostQueryResult::I32(-1);
                }
            }
            res
        }
        StagedWriteBack::OnNonNegativeTruncated { dest_ptr, byte_cap } => {
            if let HostQueryResult::I32(total) = res
                && total > 0
            {
                let write_len = (total as usize).min(byte_cap).min(staged.len());
                if write_len > 0
                    && write_guest_bytes(guest_mem, dest_ptr, &staged[..write_len]).is_err()
                {
                    return HostQueryResult::I32(-2);
                }
            }
            res
        }
        StagedWriteBack::OnNonNegativeTruncatedElems {
            dest_ptr,
            elem_size,
            elem_cap,
        } => {
            if let HostQueryResult::I32(total) = res
                && total > 0
            {
                let write_len = (total as usize)
                    .min(elem_cap)
                    .saturating_mul(elem_size)
                    .min(staged.len());
                if write_len > 0
                    && write_guest_bytes(guest_mem, dest_ptr, &staged[..write_len]).is_err()
                {
                    return HostQueryResult::I32(-2);
                }
            }
            res
        }
    }
}

pub(super) async fn await_unit(caller: Caller<'_, WasmtimeStoreState>, query: HostWorldQuery) {
    let _ = await_world_query(caller, query).await;
}

pub(super) async fn await_i32(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> i32 {
    match await_world_query(caller, query).await {
        HostQueryResult::I32(v) => v,
        _ => 0,
    }
}

pub(super) async fn await_u32(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> u32 {
    match await_world_query(caller, query).await {
        HostQueryResult::U32(v) => v,
        _ => 0,
    }
}

pub(super) async fn await_i64(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> i64 {
    match await_world_query(caller, query).await {
        HostQueryResult::I64(v) => v,
        _ => 0,
    }
}

pub(super) async fn await_u64(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> u64 {
    match await_world_query(caller, query).await {
        HostQueryResult::U64(v) => v,
        _ => 0,
    }
}

pub(super) async fn await_f32(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> f32 {
    match await_world_query(caller, query).await {
        HostQueryResult::F32(v) => v,
        _ => 0.0,
    }
}

pub(super) async fn await_f64(
    caller: Caller<'_, WasmtimeStoreState>,
    query: HostWorldQuery,
) -> f64 {
    match await_world_query(caller, query).await {
        HostQueryResult::F64(v) => v,
        _ => 0.0,
    }
}

/// Registers every `"aeon"` C-ABI import function on a fresh `Linker<WasmtimeStoreState>`.
pub fn build_wasmtime_linker(engine: &Engine) -> Result<Linker<WasmtimeStoreState>, String> {
    let mut linker = Linker::new(engine);
    crate::bind_aeon_sync_imports!(
        linker: &mut linker,
        caller: Caller,
        error: Error,
        state: WasmtimeStoreState,
        caller_memory: caller_memory
    )?;
    crate::bind_aeon_query_imports!(
        backend: wasmtime,
        linker: &mut linker,
        await_unit: await_unit,
        await_i32: await_i32,
        await_u32: await_u32,
        await_i64: await_i64,
        await_u64: await_u64,
        await_f32: await_f32,
        await_f64: await_f64
    )?;
    Ok(linker)
}
