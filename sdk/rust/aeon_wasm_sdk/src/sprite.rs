// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for reading and mutating `SpriteRenderer` components
//! in zero-allocation WebAssembly scripts, including write-through shadow consistency.

use crate::ffi;
use crate::world::Entity;

/// Draw scaling mode for a `SpriteRenderer` component matching the host engine ABI.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SpriteDrawMode {
    /// Scales the sprite uniformly across its target quad (`0`).
    #[default]
    Simple = 0,
    /// Preserves unstretched corner caps using normalized `[left, bottom, right, top]` borders (`1`).
    Sliced = 1,
    /// Repeats texture coordinates across the target size without stretch (`2`).
    Tiled = 2,
}

impl SpriteDrawMode {
    /// Decodes a raw host ABI integer into [`SpriteDrawMode`], returning `None` if absent (`-1`) or invalid.
    #[must_use]
    pub const fn from_abi(raw: i32) -> Option<Self> {
        match raw {
            0 => Some(Self::Simple),
            1 => Some(Self::Sliced),
            2 => Some(Self::Tiled),
            _ => None,
        }
    }

    /// Encodes the draw mode into its host ABI integer discriminator.
    #[must_use]
    pub const fn as_abi(self) -> i32 {
        self as i32
    }
}

/// Sets whether `entity`'s `SpriteRenderer` participates in 2D rendering.
///
/// Updates the lane write-through shadow immediately for same-tick reads.
pub fn sprite_set_enabled(entity: impl Into<Entity>, enabled: bool) {
    ffi::ae_sprite_set_enabled(entity.into().to_bits(), i32::from(enabled));
}

/// Loads/assigns a texture asset at `path` onto `entity`'s `SpriteRenderer` without blocking.
///
/// Returns `true` if the asset resolved and the write-through `texture_id` shadow updated;
/// returns `false` if missing, invalid, or rejected by bounds checks.
pub fn sprite_set_texture(entity: impl Into<Entity>, path: &str) -> bool {
    sprite_set_texture_raw(entity, path) == 1
}

/// Assigns a texture asset at `path` and returns the raw ABI status code (`1` ok, `0` missing/fallback, `-2` OOB/UTF-8 error).
pub fn sprite_set_texture_raw(entity: impl Into<Entity>, path: &str) -> i32 {
    ffi::sprite_set_texture_raw(entity.into().to_bits(), path)
}

/// Sets the world-unit `size: [width, height]` of `entity`'s `SpriteRenderer`.
pub fn sprite_set_size(entity: impl Into<Entity>, size: [f32; 2]) {
    ffi::ae_sprite_set_size(entity.into().to_bits(), size[0], size[1]);
}

/// Sets the [`SpriteDrawMode`] and normalized `[left, bottom, right, top]` 9-slice borders of `entity`.
pub fn sprite_set_draw_mode(
    entity: impl Into<Entity>,
    mode: SpriteDrawMode,
    sliced_borders: [f32; 4],
) {
    ffi::ae_sprite_set_draw_mode(
        entity.into().to_bits(),
        mode.as_abi(),
        sliced_borders[0],
        sliced_borders[1],
        sliced_borders[2],
        sliced_borders[3],
    );
}

/// Sets the RGBA tint of `entity` (`RGB` clamped to `[0.0, 100.0]`, `Alpha` clamped to `[0.0, 1.0]`).
pub fn sprite_set_tint(entity: impl Into<Entity>, tint: [f32; 4]) {
    ffi::ae_sprite_set_tint(entity.into().to_bits(), tint[0], tint[1], tint[2], tint[3]);
}

/// Sets horizontal UV mirroring (`flip_x`) on `entity`'s `SpriteRenderer`.
pub fn sprite_set_flip_x(entity: impl Into<Entity>, flip_x: bool) {
    ffi::ae_sprite_set_flip_x(entity.into().to_bits(), i32::from(flip_x));
}

/// Sets vertical UV mirroring (`flip_y`) on `entity`'s `SpriteRenderer`.
pub fn sprite_set_flip_y(entity: impl Into<Entity>, flip_y: bool) {
    ffi::ae_sprite_set_flip_y(entity.into().to_bits(), i32::from(flip_y));
}

/// Sets both horizontal and vertical UV mirroring flags atomically on `entity`'s `SpriteRenderer`.
pub fn sprite_set_flip(entity: impl Into<Entity>, flip_x: bool, flip_y: bool) {
    ffi::ae_sprite_set_flip(
        entity.into().to_bits(),
        i32::from(flip_x),
        i32::from(flip_y),
    );
}

/// Sets the primary sorting layer (`i32`) of `entity`'s `SpriteRenderer`.
pub fn sprite_set_sorting_layer(entity: impl Into<Entity>, layer: i32) {
    ffi::ae_sprite_set_sorting_layer(entity.into().to_bits(), layer);
}

/// Sets the intra-layer tie-breaker order (`i32`) of `entity`'s `SpriteRenderer`.
pub fn sprite_set_order_in_layer(entity: impl Into<Entity>, order: i32) {
    ffi::ae_sprite_set_order_in_layer(entity.into().to_bits(), order);
}

/// Sets both `sorting_layer` and `order_in_layer` atomically on `entity`'s `SpriteRenderer`.
pub fn sprite_set_sorting(entity: impl Into<Entity>, layer: i32, order: i32) {
    ffi::ae_sprite_set_sorting(entity.into().to_bits(), layer, order);
}

/// Sets the normalized atlas sub-rectangle `[u_min, v_min, u_max, v_max]` on `entity`'s `SpriteRenderer`.
pub fn sprite_set_uv_rect(entity: impl Into<Entity>, uv_rect: [f32; 4]) {
    ffi::ae_sprite_set_uv_rect(
        entity.into().to_bits(),
        uv_rect[0],
        uv_rect[1],
        uv_rect[2],
        uv_rect[3],
    );
}

/// Reads whether `entity`'s `SpriteRenderer` is enabled, returning `None` if absent.
#[must_use]
pub fn sprite_get_enabled(entity: impl Into<Entity>) -> Option<bool> {
    match ffi::ae_sprite_get_enabled(entity.into().to_bits()) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Reads `entity`'s current resolved `texture_id` (`0` when absent or untextured).
#[must_use]
pub fn sprite_get_texture_id(entity: impl Into<Entity>) -> u64 {
    u64::try_from(ffi::ae_sprite_get_texture_id(entity.into().to_bits())).unwrap_or(0)
}

/// Reads `entity`'s world-unit `[width, height]`, returning `None` if absent.
#[must_use]
pub fn sprite_get_size(entity: impl Into<Entity>) -> Option<[f32; 2]> {
    let mut out = [0.0_f32; 2];
    (ffi::sprite_get_size_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

/// Reads `entity`'s active [`SpriteDrawMode`], returning `None` if absent.
#[must_use]
pub fn sprite_get_draw_mode(entity: impl Into<Entity>) -> Option<SpriteDrawMode> {
    SpriteDrawMode::from_abi(ffi::ae_sprite_get_draw_mode(entity.into().to_bits()))
}

/// Reads `entity`'s normalized `[left, bottom, right, top]` 9-slice borders, returning `None` if absent.
#[must_use]
pub fn sprite_get_sliced_borders(entity: impl Into<Entity>) -> Option<[f32; 4]> {
    let mut out = [0.0_f32; 4];
    (ffi::sprite_get_sliced_borders_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

/// Reads `entity`'s `[r, g, b, a]` tint, returning `None` if absent.
#[must_use]
pub fn sprite_get_tint(entity: impl Into<Entity>) -> Option<[f32; 4]> {
    let mut out = [0.0_f32; 4];
    (ffi::sprite_get_tint_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

/// Reads `entity`'s horizontal flip flag (`flip_x`), returning `None` if absent.
#[must_use]
pub fn sprite_get_flip_x(entity: impl Into<Entity>) -> Option<bool> {
    match ffi::ae_sprite_get_flip_x(entity.into().to_bits()) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Reads `entity`'s vertical flip flag (`flip_y`), returning `None` if absent.
#[must_use]
pub fn sprite_get_flip_y(entity: impl Into<Entity>) -> Option<bool> {
    match ffi::ae_sprite_get_flip_y(entity.into().to_bits()) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Reads `entity`'s primary `sorting_layer`, returning `None` if absent.
#[must_use]
pub fn sprite_get_sorting_layer(entity: impl Into<Entity>) -> Option<i32> {
    let mut out = 0_i32;
    (ffi::sprite_get_sorting_layer_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

/// Reads `entity`'s `order_in_layer`, returning `None` if absent.
#[must_use]
pub fn sprite_get_order_in_layer(entity: impl Into<Entity>) -> Option<i32> {
    let mut out = 0_i32;
    (ffi::sprite_get_order_in_layer_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

/// Reads `entity`'s normalized `[u_min, v_min, u_max, v_max]` UV rectangle, returning `None` if absent.
#[must_use]
pub fn sprite_get_uv_rect(entity: impl Into<Entity>) -> Option<[f32; 4]> {
    let mut out = [0.0_f32; 4];
    (ffi::sprite_get_uv_rect_raw(entity.into().to_bits(), &mut out) == 1).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_mode_abi_roundtrip_and_invalid_rejection() {
        assert_eq!(SpriteDrawMode::default(), SpriteDrawMode::Simple);
        for mode in [
            SpriteDrawMode::Simple,
            SpriteDrawMode::Sliced,
            SpriteDrawMode::Tiled,
        ] {
            assert_eq!(SpriteDrawMode::from_abi(mode.as_abi()), Some(mode));
        }

        // Negative / out-of-range discriminators must never coerce to a valid mode.
        assert_eq!(SpriteDrawMode::from_abi(-1), None);
        assert_eq!(SpriteDrawMode::from_abi(3), None);
        assert_eq!(SpriteDrawMode::from_abi(i32::MIN), None);
        assert_eq!(SpriteDrawMode::from_abi(i32::MAX), None);
    }

    #[test]
    fn host_stub_sprite_queries_fail_closed_on_missing_entity() {
        let missing = Entity::from_bits(0);
        assert_eq!(sprite_get_enabled(missing), None);
        assert_eq!(sprite_get_texture_id(missing), 0);
        assert_eq!(sprite_get_size(missing), None);
        assert_eq!(sprite_get_draw_mode(missing), None);
        assert_eq!(sprite_get_sliced_borders(missing), None);
        assert_eq!(sprite_get_tint(missing), None);
        assert_eq!(sprite_get_flip_x(missing), None);
        assert_eq!(sprite_get_flip_y(missing), None);
        assert_eq!(sprite_get_sorting_layer(missing), None);
        assert_eq!(sprite_get_order_in_layer(missing), None);
        assert_eq!(sprite_get_uv_rect(missing), None);
        assert!(!sprite_set_texture(missing, "textures/nonexistent.png"));
    }
}
