// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Value types, non-blocking asset resolver contracts, and input sanitizers for `SpriteRenderer`
//! scripting access across Rhai and WebAssembly runtimes.

use ae_plugin_api::{AssetHandle, SpriteDrawMode, SpriteRenderer};
use slotmap::{Key, KeyData};

/// Minimum non-degenerate width/height delta required for valid [`SpriteRenderer::uv_rect`] spans.
pub const SPRITE_UV_DEGENERATE_EPSILON: f32 = 1.0e-6;

/// Upper linear HDR multiplier clamp applied independently to RGB channels of `tint`.
pub const SPRITE_MAX_HDR_RGB: f32 = 100.0;

/// Encodes an optional generational [`AssetHandle`] into a stable `u64` script identifier (`0` = `None`).
///
/// Null default handles are normalized to `0` so scripts treat `texture_id == 0` unambiguously as
/// "untextured / missing".
#[inline]
#[must_use]
pub fn encode_asset_handle_u64(handle: Option<AssetHandle>) -> u64 {
    match handle {
        Some(h) if !h.is_null() => h.data().as_ffi(),
        _ => 0,
    }
}

/// Decodes a script `u64` identifier back into [`Option<AssetHandle>`] (`0` -> `None`).
#[inline]
#[must_use]
pub fn decode_asset_handle_u64(bits: u64) -> Option<AssetHandle> {
    if bits == 0 {
        return None;
    }
    let handle = AssetHandle::from(KeyData::from_ffi(bits));
    (!handle.is_null()).then_some(handle)
}

/// Resolved texture pair bridging runtime [`AssetHandle`] storage and script integer IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedSpriteTexture {
    /// Generational asset handle for ECS `SpriteRenderer::texture`.
    pub handle: AssetHandle,
    /// Packed `u64` texture identifier exposed to script `sprite_get_texture_id`.
    pub texture_id: u64,
}

impl ResolvedSpriteTexture {
    /// Wraps a loaded [`AssetHandle`] together with its canonical encoded `u64` texture identifier.
    #[inline]
    #[must_use]
    pub fn from_handle(handle: AssetHandle) -> Option<Self> {
        let texture_id = encode_asset_handle_u64(Some(handle));
        (texture_id != 0).then_some(Self { handle, texture_id })
    }
}

/// Non-blocking runtime texture path resolver attached to [`crate::SpriteReadCache`].
///
/// Implementations must never stall script worker threads with synchronous disk I/O or GPU waits:
/// return `Some(resolved)` when already loaded/registered, or queue background loading and return
/// `None` so callers keep their fallback texture and report `false`/`0`.
pub trait SpriteTextureResolver: Send + Sync {
    /// Looks up `asset_path` immediately or triggers async background loading without blocking.
    fn resolve_or_queue_texture(&self, asset_path: &str) -> Option<ResolvedSpriteTexture>;
}

/// Thread-safe, `Copy` snapshot of all 10 script-visible [`SpriteRenderer`] fields for one entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteSnapshot {
    /// Active visibility toggle.
    pub enabled: bool,
    /// Encoded `u64` texture identifier (`0` when untextured).
    pub texture_id: u64,
    /// Local planar extent `[width, height]` (`>= 0.0`).
    pub size: [f32; 2],
    /// Planar scaling/tiling mode (`Simple`, `Sliced`, or `Tiled`).
    pub draw_mode: SpriteDrawMode,
    /// Linear RGBA color tint (`RGB` in `[0.0, 100.0]`, `A` in `[0.0, 1.0]`).
    pub tint: [f32; 4],
    /// Horizontal UV flip toggle.
    pub flip_x: bool,
    /// Vertical UV flip toggle.
    pub flip_y: bool,
    /// High-level sorting layer.
    pub sorting_layer: i32,
    /// Fine draw order within `sorting_layer`.
    pub order_in_layer: i32,
    /// Atlas UV sub-rectangle `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
}

impl Default for SpriteSnapshot {
    fn default() -> Self {
        Self::from_component(&SpriteRenderer::default())
    }
}

impl SpriteSnapshot {
    /// Extracts all script-visible sprite attributes from an ECS [`SpriteRenderer`] component.
    #[inline]
    #[must_use]
    pub fn from_component(sprite: &SpriteRenderer) -> Self {
        Self {
            enabled: sprite.enabled,
            texture_id: encode_asset_handle_u64(sprite.texture),
            size: sprite.sanitized_size(),
            draw_mode: sprite.draw_mode,
            tint: sprite.tint,
            flip_x: sprite.flip_x,
            flip_y: sprite.flip_y,
            sorting_layer: sprite.sorting_layer,
            order_in_layer: sprite.order_in_layer,
            uv_rect: sprite.uv_rect,
        }
    }
}

/// Validates and clamps a linear RGBA tint (`RGB` -> `[0.0, 100.0]`, `Alpha` -> `[0.0, 1.0]`).
///
/// Returns `None` if any lane is non-finite (`NaN`/`+/-Inf`), rejecting corrupted script inputs.
#[inline]
#[must_use]
pub fn sanitize_sprite_tint(tint: [f32; 4]) -> Option<[f32; 4]> {
    if !tint[0].is_finite() || !tint[1].is_finite() || !tint[2].is_finite() || !tint[3].is_finite()
    {
        return None;
    }
    Some([
        tint[0].clamp(0.0, SPRITE_MAX_HDR_RGB),
        tint[1].clamp(0.0, SPRITE_MAX_HDR_RGB),
        tint[2].clamp(0.0, SPRITE_MAX_HDR_RGB),
        tint[3].clamp(0.0, 1.0),
    ])
}

/// Validates finite, non-negative sprite dimensions `[width, height]`, normalizing `-0.0` to `0.0`.
#[inline]
#[must_use]
pub fn validate_sprite_size(size: [f32; 2]) -> Option<[f32; 2]> {
    if !size[0].is_finite() || !size[1].is_finite() || size[0] < 0.0 || size[1] < 0.0 {
        return None;
    }
    Some([
        if size[0] == 0.0 { 0.0 } else { size[0] },
        if size[1] == 0.0 { 0.0 } else { size[1] },
    ])
}

/// Validates finite, non-degenerate UV rectangle `[u0, v0, u1, v1]` (`|u1 - u0| > 1e-6 && |v1 - v0| > 1e-6`).
///
/// Allows inverted UV coordinates (`u0 > u1` or `v0 > v1`) while rejecting collapsed/zero-span
/// rectangles and non-finite inputs.
#[inline]
#[must_use]
pub fn validate_sprite_uv_rect(uv_rect: [f32; 4]) -> Option<[f32; 4]> {
    if !uv_rect[0].is_finite()
        || !uv_rect[1].is_finite()
        || !uv_rect[2].is_finite()
        || !uv_rect[3].is_finite()
    {
        return None;
    }
    let du = (uv_rect[2] - uv_rect[0]).abs();
    let dv = (uv_rect[3] - uv_rect[1]).abs();
    (du > SPRITE_UV_DEGENERATE_EPSILON && dv > SPRITE_UV_DEGENERATE_EPSILON).then_some(uv_rect)
}

/// Validates [`SpriteDrawMode`] parameters, rejecting negative or non-finite 9-slice borders.
#[inline]
#[must_use]
pub fn validate_sprite_draw_mode(mode: SpriteDrawMode) -> Option<SpriteDrawMode> {
    match mode {
        SpriteDrawMode::Simple | SpriteDrawMode::Tiled => Some(mode),
        SpriteDrawMode::Sliced { borders } => {
            if !borders[0].is_finite()
                || !borders[1].is_finite()
                || !borders[2].is_finite()
                || !borders[3].is_finite()
                || borders[0] < 0.0
                || borders[1] < 0.0
                || borders[2] < 0.0
                || borders[3] < 0.0
            {
                return None;
            }
            Some(SpriteDrawMode::Sliced {
                borders: [
                    if borders[0] == 0.0 { 0.0 } else { borders[0] },
                    if borders[1] == 0.0 { 0.0 } else { borders[1] },
                    if borders[2] == 0.0 { 0.0 } else { borders[2] },
                    if borders[3] == 0.0 { 0.0 } else { borders[3] },
                ],
            })
        }
    }
}
