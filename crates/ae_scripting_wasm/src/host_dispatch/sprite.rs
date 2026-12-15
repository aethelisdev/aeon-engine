// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side `SpriteRenderer` FIFO command buffering with intra-callback write-through shadow
//! tracking and zero-clone guest query resolution shared cleanly across `Wasmi` and `Wasmtime`.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use crate::abi_contract::{read_guest_bytes, write_guest_pod};
use ae_ecs::Entity;
use ae_plugin_api::SpriteDrawMode;
use ae_scripting::{
    ScriptReadView, SpriteReadCache, SpriteScriptCommand, resolve_sprite_snapshot,
    sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size, validate_sprite_uv_rect,
};

const MAX_SPRITE_PATH_BYTES: usize = 512;

/// Synchronous WASM query requests routed cleanly to `SpriteReadCache` + `SpriteWriteShadow`.
#[derive(Debug, Clone, Copy)]
pub enum HostSpriteQuery {
    /// Returns `1` (enabled), `0` (disabled), or `-1` (missing sprite/entity).
    GetEnabled { entity_bits: u64 },
    /// Returns encoded `u64` texture ID (`0` when untextured or absent).
    GetTextureId { entity_bits: u64 },
    /// Writes `[width, height]` (`[f32; 2]`) to `out_ptr` (`1` present, `0` absent, `-2` OOB).
    GetSize { entity_bits: u64, out_ptr: i32 },
    /// Returns draw mode discriminant (`-1` absent, `0=Simple, 1=Sliced, 2=Tiled`).
    GetDrawMode { entity_bits: u64 },
    /// Writes 9-slice `[left, bottom, right, top]` borders to `out_ptr` (`1`/`0`/`-2` OOB).
    GetSlicedBorders { entity_bits: u64, out_ptr: i32 },
    /// Writes `[r, g, b, a]` tint to `out_ptr` (`1` present, `0` absent, `-2` OOB).
    GetTint { entity_bits: u64, out_ptr: i32 },
    /// Returns `1` / `0` / `-1` (missing).
    GetFlipX { entity_bits: u64 },
    /// Returns `1` / `0` / `-1` (missing).
    GetFlipY { entity_bits: u64 },
    /// Writes `i32` `sorting_layer` to `out_ptr` (`1` present, `0` absent, `-2` OOB).
    GetSortingLayer { entity_bits: u64, out_ptr: i32 },
    /// Writes `i32` `order_in_layer` to `out_ptr` (`1` present, `0` absent, `-2` OOB).
    GetOrderInLayer { entity_bits: u64, out_ptr: i32 },
    /// Writes `[u0, v0, u1, v1]` UV rect to `out_ptr` (`1` present, `0` absent, `-2` OOB).
    GetUvRect { entity_bits: u64, out_ptr: i32 },
    /// Resolves non-blocking texture path, updates `sprite_shadow`, and queues `SetTexture`
    /// (`1` resolved, `0` fallback/missing, `-2` invalid guest memory or UTF-8).
    SetTexture {
        entity_bits: u64,
        ptr: i32,
        len: i32,
    },
}

impl HostStateBuffer {
    pub(super) fn push_sprite(&mut self, cmd: SpriteScriptCommand) {
        self.sprite_shadow.record_command(&cmd);
        self.push_ext_cmd(cmd);
    }

    /// Buffers `SpriteScriptCommand::SetEnabled` and updates intra-frame write shadow.
    pub fn queue_sprite_set_enabled(&mut self, entity_bits: u64, enabled: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            });
        }
    }

    /// Buffers `SpriteScriptCommand::SetSize` when dimensions are finite and non-negative.
    pub fn queue_sprite_set_size(&mut self, entity_bits: u64, size: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = validate_sprite_size(size)
        {
            self.push_sprite(SpriteScriptCommand::SetSize {
                entity_bits,
                size: clean,
            });
        }
    }

    /// Buffers `SpriteScriptCommand::SetDrawMode` when mode discriminant and slice borders are valid.
    pub fn queue_sprite_set_draw_mode(&mut self, entity_bits: u64, mode: i32, borders: [f32; 4]) {
        if Entity::from_bits(entity_bits).is_none() {
            return;
        }
        let parsed = match mode {
            0 => SpriteDrawMode::Simple,
            1 => SpriteDrawMode::Sliced { borders },
            2 => SpriteDrawMode::Tiled,
            _ => return,
        };
        if let Some(valid) = validate_sprite_draw_mode(parsed) {
            self.push_sprite(SpriteScriptCommand::SetDrawMode {
                entity_bits,
                draw_mode: valid,
            });
        }
    }

    /// Buffers `SpriteScriptCommand::SetTint` clamping RGB `[0, 100]` and Alpha `[0, 1]`.
    pub fn queue_sprite_set_tint(&mut self, entity_bits: u64, tint: [f32; 4]) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = sanitize_sprite_tint(tint)
        {
            self.push_sprite(SpriteScriptCommand::SetTint {
                entity_bits,
                tint: clean,
            });
        }
    }

    /// Buffers horizontal UV flip (`flip_x`) independently without modifying `flip_y`.
    pub fn queue_sprite_set_flip_x(&mut self, entity_bits: u64, flip_x: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: Some(flip_x),
                flip_y: None,
            });
        }
    }

    /// Buffers vertical UV flip (`flip_y`) independently without modifying `flip_x`.
    pub fn queue_sprite_set_flip_y(&mut self, entity_bits: u64, flip_y: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: None,
                flip_y: Some(flip_y),
            });
        }
    }

    /// Buffers both `flip_x` and `flip_y` together.
    pub fn queue_sprite_set_flip(&mut self, entity_bits: u64, flip_x: bool, flip_y: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: Some(flip_x),
                flip_y: Some(flip_y),
            });
        }
    }

    /// Buffers `sorting_layer` independently without modifying `order_in_layer`.
    pub fn queue_sprite_set_sorting_layer(&mut self, entity_bits: u64, layer: i32) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: Some(layer),
                order_in_layer: None,
            });
        }
    }

    /// Buffers `order_in_layer` independently without modifying `sorting_layer`.
    pub fn queue_sprite_set_order_in_layer(&mut self, entity_bits: u64, order: i32) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: None,
                order_in_layer: Some(order),
            });
        }
    }

    /// Buffers both `sorting_layer` and `order_in_layer`.
    pub fn queue_sprite_set_sorting(&mut self, entity_bits: u64, layer: i32, order: i32) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_sprite(SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: Some(layer),
                order_in_layer: Some(order),
            });
        }
    }

    /// Buffers `SpriteScriptCommand::SetUvRect` when bounds are finite and non-degenerate.
    pub fn queue_sprite_set_uv_rect(&mut self, entity_bits: u64, uv_rect: [f32; 4]) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = validate_sprite_uv_rect(uv_rect)
        {
            self.push_sprite(SpriteScriptCommand::SetUvRect {
                entity_bits,
                uv_rect: clean,
            });
        }
    }
}

#[inline]
fn has_writable_pod_bounds<T: bytemuck::Pod>(mem: &[u8], ptr: i32) -> bool {
    let Ok(start) = usize::try_from(ptr) else {
        return false;
    };
    start
        .checked_add(core::mem::size_of::<T>())
        .is_some_and(|end| end <= mem.len())
}

fn write_opt_pod_or_oob<T: bytemuck::Pod>(
    mem: &mut [u8],
    out_ptr: i32,
    val: Option<&T>,
) -> HostQueryResult {
    // Validate guest memory range first so invalid/OOB pointers deterministically return -2.
    if !has_writable_pod_bounds::<T>(mem, out_ptr) {
        return HostQueryResult::I32(-2);
    }
    let Some(v) = val else {
        return HostQueryResult::I32(0);
    };
    match write_guest_pod(mem, out_ptr, v) {
        Ok(()) => HostQueryResult::I32(1),
        Err(_) => HostQueryResult::I32(-2),
    }
}

/// Executes a synchronous WASM sprite query honoring intra-tick `SpriteWriteShadow`.
pub(super) fn resolve_wasm_sprite_query(
    query: HostSpriteQuery,
    mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
) -> HostQueryResult {
    let cache = read.extensions.and_then(|e| e.get::<SpriteReadCache>());
    let sh = Some(&host_buf.sprite_shadow);
    let snap = |bits: u64| -> Option<_> {
        Entity::from_bits(bits)?;
        resolve_sprite_snapshot(bits, cache, sh)
    };

    match query {
        HostSpriteQuery::GetEnabled { entity_bits } => {
            HostQueryResult::I32(snap(entity_bits).map_or(-1, |s| i32::from(s.enabled)))
        }
        HostSpriteQuery::GetTextureId { entity_bits } => {
            HostQueryResult::I64(snap(entity_bits).map_or(0, |s| s.texture_id as i64))
        }
        HostSpriteQuery::GetSize {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).map(|s| s.size);
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::GetDrawMode { entity_bits } => {
            HostQueryResult::I32(snap(entity_bits).map_or(-1, |s| match s.draw_mode {
                SpriteDrawMode::Simple => 0,
                SpriteDrawMode::Sliced { .. } => 1,
                SpriteDrawMode::Tiled => 2,
            }))
        }
        HostSpriteQuery::GetSlicedBorders {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).and_then(|s| match s.draw_mode {
                SpriteDrawMode::Sliced { borders } => Some(borders),
                SpriteDrawMode::Simple | SpriteDrawMode::Tiled => None,
            });
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::GetTint {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).map(|s| s.tint);
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::GetFlipX { entity_bits } => {
            HostQueryResult::I32(snap(entity_bits).map_or(-1, |s| i32::from(s.flip_x)))
        }
        HostSpriteQuery::GetFlipY { entity_bits } => {
            HostQueryResult::I32(snap(entity_bits).map_or(-1, |s| i32::from(s.flip_y)))
        }
        HostSpriteQuery::GetSortingLayer {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).map(|s| s.sorting_layer);
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::GetOrderInLayer {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).map(|s| s.order_in_layer);
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::GetUvRect {
            entity_bits,
            out_ptr,
        } => {
            let val = snap(entity_bits).map(|s| s.uv_rect);
            write_opt_pod_or_oob(mem, out_ptr, val.as_ref())
        }
        HostSpriteQuery::SetTexture {
            entity_bits,
            ptr,
            len,
        } => resolve_set_texture(entity_bits, ptr, len, mem, cache, host_buf),
    }
}

fn resolve_set_texture(
    entity_bits: u64,
    ptr: i32,
    len: i32,
    mem: &[u8],
    cache: Option<&SpriteReadCache>,
    host_buf: &mut HostStateBuffer,
) -> HostQueryResult {
    let Ok(bytes) = read_guest_bytes(mem, ptr, len, MAX_SPRITE_PATH_BYTES) else {
        return HostQueryResult::I32(-2);
    };
    let Ok(path) = core::str::from_utf8(bytes) else {
        return HostQueryResult::I32(-2);
    };
    if Entity::from_bits(entity_bits).is_none() || path.trim().is_empty() {
        return HostQueryResult::I32(0);
    }
    let Some(resolved) = cache
        .and_then(|c| c.texture_resolver())
        .and_then(|r| r.resolve_or_queue_texture(path))
    else {
        return HostQueryResult::I32(0);
    };
    host_buf.push_sprite(SpriteScriptCommand::SetTexture {
        entity_bits,
        handle: Some(resolved.handle),
        texture_id: resolved.texture_id,
    });
    HostQueryResult::I32(1)
}
