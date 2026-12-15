// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred `SpriteRenderer` extension commands pushed into [`ExtensionCommandQueue`] in FIFO order.
//!
//! Keeps [`crate::ScriptCommand`] decoupled from 2D rendering details (`Rule 17.1`).

use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use ae_plugin_api::{AssetHandle, SpriteDrawMode};

/// Deferred `SpriteRenderer` mutation queued via [`ExtensionCommandQueue`].
///
/// Applied by `ae_app` at phase end after parallel/sequential script scopes finish, followed
/// by a `SpriteReadCache` refresh and `SpriteWriteShadow::clear()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpriteScriptCommand {
    /// Toggles `SpriteRenderer::enabled` visibility.
    SetEnabled {
        /// Target entity packed bits.
        entity_bits: u64,
        /// New enabled state.
        enabled: bool,
    },
    /// Sets `SpriteRenderer::size` (`[width, height] >= 0.0`).
    SetSize {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite non-negative extent.
        size: [f32; 2],
    },
    /// Updates `SpriteRenderer::draw_mode` (`Simple`, `Sliced`, or `Tiled`).
    SetDrawMode {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated draw mode variant and border thickness.
        draw_mode: SpriteDrawMode,
    },
    /// Updates `SpriteRenderer::tint` (`RGB` clamped `[0.0, 100.0]`, `A` clamped `[0.0, 1.0]`).
    SetTint {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Clamped finite RGBA tint.
        tint: [f32; 4],
    },
    /// Updates `flip_x` and/or `flip_y` independently without clobbering the untouched axis.
    SetFlip {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Optional horizontal flip update.
        flip_x: Option<bool>,
        /// Optional vertical flip update.
        flip_y: Option<bool>,
    },
    /// Updates `sorting_layer` and/or `order_in_layer` independently without cross-field overwrite.
    SetSorting {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Optional sorting layer update.
        sorting_layer: Option<i32>,
        /// Optional draw order update within sorting layer.
        order_in_layer: Option<i32>,
    },
    /// Updates normalized atlas sub-rectangle `uv_rect` (`|du| > 1e-6 && |dv| > 1e-6`).
    SetUvRect {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated non-degenerate `[u0, v0, u1, v1]` bounds.
        uv_rect: [f32; 4],
    },
    /// Assigns a resolved [`AssetHandle`] (or clears texture when `None`) onto `SpriteRenderer`.
    SetTexture {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Resolved asset handle (`None` preserves/clears according to command source).
        handle: Option<AssetHandle>,
        /// Canonical `u64` script texture ID paired with `handle`.
        texture_id: u64,
    },
}

impl ExtensionCommand for SpriteScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
