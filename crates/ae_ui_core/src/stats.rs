// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame UI draw, layout rebuild, relayout isolation, and virtualization telemetry (`UiFrameStats`).

use serde::{Deserialize, Serialize};

/// Deterministic frame telemetry snapshot tracking UI layout, batching, culling, and pool metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiFrameStats {
    /// Total GPU draw calls submitted for UI canvases this frame.
    pub draw_calls: u32,
    /// Merged quad/glyph instanced batches emitted after sorting and clipping splits.
    pub batch_count: u32,
    /// Total UI quads emitted (panels, borders, images, 9-slices, tiles).
    pub quad_count: u32,
    /// Total arbitrary-angle triangles emitted (Radial360, vectors).
    pub triangle_count: u32,
    /// Total shaped/rendered text glyphs emitted this frame.
    pub glyph_count: u32,
    /// Number of full or isolated-boundary `taffy` layout solves executed this frame.
    pub layout_rebuilds: u32,
    /// Total UI nodes re-solved during layout passes.
    pub relayout_nodes_solved: u32,
    /// Total UI nodes whose paint draw stream was regenerated.
    pub paint_rebuilds: u32,
    /// Nodes skipped due to invisibility, zero size, or viewport/scissor culling.
    pub culled_nodes: u32,
    /// Number of active recycled slots across virtualized lists.
    pub virtual_list_active_slots: u32,
    /// Combined dataset item count backed by active virtualized lists.
    pub virtual_list_total_items: u32,
}

impl UiFrameStats {
    /// Clears all per-frame counters back to `0` without reallocating.
    pub fn reset_frame(&mut self) {
        *self = Self::default();
    }

    /// Accumulates stats from one solved layout pass.
    pub fn record_layout_pass(&mut self, solved_nodes: usize, full_or_boundary_rebuilds: u32) {
        self.layout_rebuilds = self
            .layout_rebuilds
            .saturating_add(full_or_boundary_rebuilds);
        self.relayout_nodes_solved = self
            .relayout_nodes_solved
            .saturating_add(u32::try_from(solved_nodes).unwrap_or(u32::MAX));
    }

    /// Accumulates emitted geometry primitive counts.
    pub fn record_primitives(&mut self, quads: u32, triangles: u32, glyphs: u32) {
        self.quad_count = self.quad_count.saturating_add(quads);
        self.triangle_count = self.triangle_count.saturating_add(triangles);
        self.glyph_count = self.glyph_count.saturating_add(glyphs);
    }
}
