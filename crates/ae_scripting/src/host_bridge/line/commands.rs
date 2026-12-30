// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred `LineRenderer` extension commands pushed into [`ExtensionCommandQueue`] in FIFO order.
//!
//! Keeps [`crate::ScriptCommand`] decoupled from ribbon geometry and bake workflows (`Rule 17.1`).

use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};

/// Deferred `LineRenderer` mutation or async fire-and-forget bake queued via
/// [`ExtensionCommandQueue`].
#[derive(Debug, Clone, PartialEq)]
pub enum LineScriptCommand {
    /// Toggles `LineRenderer::enabled` visibility.
    SetEnabled {
        /// Target entity packed bits.
        entity_bits: u64,
        /// New enabled flag.
        enabled: bool,
    },
    /// Replaces all 3D control points in a single contiguous batch.
    SetPoints {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite 3D control points.
        points: Vec<[f32; 3]>,
    },
    /// Replaces all control points from contiguous 2D `[x, y]` coordinates expanded onto `z`.
    SetPoints2D {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite 2D control points.
        points: Vec<[f32; 2]>,
        /// Constant Z plane assigned to each expanded point.
        z: f32,
    },
    /// Updates one existing control point by index (`0..points.len()`).
    SetPoint {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Control point index.
        index: usize,
        /// Validated finite 3D coordinate.
        point: [f32; 3],
    },
    /// Updates `LineRenderer::width_multiplier` (`>= 0.0`).
    SetWidthMultiplier {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite non-negative width multiplier.
        width: f32,
    },
    /// Updates `LineRenderer::uv_scroll`.
    SetUvScroll {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite `[u, v]` scroll velocity.
        scroll: [f32; 2],
    },
    /// Updates `LineRenderer::emissive_intensity` (`>= 0.0`).
    SetEmissiveIntensity {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Validated finite non-negative emissive intensity.
        intensity: f32,
    },
    /// Updates `LineRenderer::closed_loop`.
    SetClosedLoop {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Closed loop flag.
        closed: bool,
    },
    /// Updates `sorting_layer` and/or `order_in_layer` independently.
    SetSorting {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Optional sorting layer update.
        sorting_layer: Option<i32>,
        /// Optional order-in-layer update.
        order_in_layer: Option<i32>,
    },
    /// Schedules an end-of-frame fire-and-forget bake from `entity_bits` into `target_entity_bits`'s
    /// `ModelId` component (registered in `AssetManager::models`).
    BakeToModel {
        /// Source entity carrying `LineRenderer`.
        entity_bits: u64,
        /// Target entity receiving the baked `ModelId`.
        target_entity_bits: u64,
    },
    /// Schedules an end-of-frame fire-and-forget bake into `Collider2D` (`Polyline`).
    BakeToCollider2D {
        /// Source entity carrying `LineRenderer`.
        entity_bits: u64,
        /// Non-negative RDP simplification tolerance.
        tolerance: f32,
    },
}

impl ExtensionCommand for LineScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
