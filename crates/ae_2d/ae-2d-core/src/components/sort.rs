// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use serde::{Deserialize, Serialize};

/// Mode determining how depth and rendering order are resolved in 2D space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortMode {
    /// Sorts purely based on `sorting_layer` followed by `order_in_layer`.
    #[default]
    LayerAndOrder,

    /// Sorts based on `sorting_layer`, then world-space Y position (lower Y drawn in front, standard for top-down games),
    /// and lastly `order_in_layer`.
    YSort,
}

/// Compact lossless 96-bit-in-`u128` sort key for zero-allocation sprite and 2D line ordering.
///
/// Encodes full signed 32-bit `sorting_layer`, signed 32-bit `order_in_layer` (or millimeter
/// fixed-point Y-depth), and 32-bit texture index with zero `i16` saturation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpriteSortKey(pub u128);

impl SpriteSortKey {
    /// Constructs the canonical sort key for a [`super::SpriteRenderer`] component.
    ///
    /// Shared as the single source of truth between 2D batch rendering and 2D editor picking.
    #[inline]
    #[must_use]
    pub fn from_sprite(sprite: &super::SpriteRenderer) -> Self {
        Self::from_layer_order_texture(
            sprite.sorting_layer,
            sprite.order_in_layer,
            sprite.texture_sort_id(),
        )
    }

    /// Constructs a lossless sort key from full `i32` layer, full `i32` order, and texture index.
    ///
    /// Bit layout:
    /// - `[95..64]` (32 bits): Signed `sorting_layer` mapped to unsigned (`layer as u32 ^ 0x8000_0000`).
    /// - `[63..32]` (32 bits): Signed `order_in_layer` mapped to unsigned (`order as u32 ^ 0x8000_0000`).
    /// - `[31..0]`  (32 bits): Texture handle index or raw asset identifier.
    #[inline]
    #[must_use]
    pub const fn from_layer_order_texture(layer: i32, order: i32, texture_index: u32) -> Self {
        let unsigned_layer = (layer as u32) ^ 0x8000_0000;
        let unsigned_order = (order as u32) ^ 0x8000_0000;

        let key = ((unsigned_layer as u128) << 64)
            | ((unsigned_order as u128) << 32)
            | (texture_index as u128);
        Self(key)
    }

    /// Constructs a sort key incorporating continuous Y-position for isometric/top-down rendering.
    ///
    /// Inverts Y so that entities positioned further down the screen (lower Y) receive a higher
    /// sort key, drawing them in front of entities further up, with millimeter precision across
    /// `[-2_147_483.0, 2_147_483.0]`.
    #[inline]
    #[must_use]
    pub fn from_y_sort(layer: i32, y_pos: f32, texture_index: u32) -> Self {
        let unsigned_layer = (layer as u32) ^ 0x8000_0000;
        let safe_y = if y_pos.is_finite() { -y_pos } else { 0.0 };
        let inverted_y = (safe_y.clamp(-2_147_483.0, 2_147_483.0) * 1_000.0) as i32;
        let unsigned_y = (inverted_y as u32) ^ 0x8000_0000;

        let key = ((unsigned_layer as u128) << 64)
            | ((unsigned_y as u128) << 32)
            | (texture_index as u128);
        Self(key)
    }

    /// Decodes the full signed 32-bit `(sorting_layer, order_in_layer)` pair stored in `[95..32]`.
    #[inline]
    #[must_use]
    pub const fn layer_and_order(self) -> (i32, i32) {
        let layer = (((self.0 >> 64) as u32) ^ 0x8000_0000) as i32;
        let order = (((self.0 >> 32) as u32) ^ 0x8000_0000) as i32;
        (layer, order)
    }

    /// Decodes the 32-bit texture handle index stored in bits `[31..0]`.
    #[inline]
    #[must_use]
    pub const fn texture_id(self) -> u32 {
        (self.0 & 0xFFFF_FFFF) as u32
    }
}
