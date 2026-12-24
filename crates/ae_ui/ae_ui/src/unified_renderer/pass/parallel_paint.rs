// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic multi-threaded `rayon` quad geometry recording and Z-order-preserving adjacent
//! batch coalescing keyed by [`UiBindlessBatchKey`].
//!
//! Parallel chunk outputs are merged strictly in slice order with index rebasing so 1-thread and
//! N-thread recordings remain bit-for-bit identical.

use ae_ui_reactive::ResolvedUiQuad;
use rayon::prelude::*;

use crate::unified_renderer::mask_stack::UiStencilBatchOp;
use crate::unified_renderer::pass_plan::{UiDrawBatch, UiVertex};

/// Minimum quad count required before dispatching `rayon` chunk parallelism.
pub const DEFAULT_PARALLEL_QUAD_THRESHOLD: usize = 64;

/// Compact `Copy` state key identifying draw batches eligible for adjacent bindless coalescing
/// without altering Z-order painter semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UiBindlessBatchKey {
    /// Owning canvas packet index.
    pub canvas_index: usize,
    /// Dense bindless texture slot index.
    pub texture_index: u32,
    /// Uniform projection + analytical SDF mask index.
    pub uniform_index: u32,
    /// Hardware stencil mode.
    pub stencil_op: UiStencilBatchOp,
    /// Optional downsampled backdrop blur capture slot.
    pub backdrop_capture_id: Option<usize>,
    /// Physical scissor clip rectangle.
    pub scissor_rect: Option<[u32; 4]>,
}

impl UiBindlessBatchKey {
    /// Extracts the coalescing key from a [`UiDrawBatch`].
    #[must_use]
    pub const fn from_batch(batch: &UiDrawBatch) -> Self {
        Self {
            canvas_index: batch.canvas_index,
            texture_index: batch.texture_index,
            uniform_index: batch.uniform_index,
            stencil_op: batch.stencil_op,
            backdrop_capture_id: batch.backdrop_capture_id,
            scissor_rect: batch.scissor_rect,
        }
    }
}

/// Coalesces strictly adjacent [`UiDrawBatch`] entries sharing an identical
/// [`UiBindlessBatchKey`] and contiguous index range into `out_batches`.
///
/// Reuses `out_batches` capacity cleanly for zero steady-state reallocations.
pub fn coalesce_draw_batches_into(batches: &[UiDrawBatch], out_batches: &mut Vec<UiDrawBatch>) {
    out_batches.clear();
    for &batch in batches {
        if batch.index_count == 0 {
            continue;
        }
        if let Some(prev) = out_batches.last_mut() {
            let same_key =
                UiBindlessBatchKey::from_batch(prev) == UiBindlessBatchKey::from_batch(&batch);
            let contiguous =
                prev.index_start.checked_add(prev.index_count) == Some(batch.index_start);
            if same_key && contiguous {
                prev.index_count = prev.index_count.saturating_add(batch.index_count);
                continue;
            }
        }
        out_batches.push(batch);
    }
}

/// Records `quads` into `(vertices, indices)` deterministically.
///
/// Splits contiguous chunks across `rayon` when `parallel` is `true` and
/// `quads.len() >= DEFAULT_PARALLEL_QUAD_THRESHOLD`; otherwise records sequentially. Both paths
/// emit bit-for-bit identical vertex and index buffers.
#[must_use]
pub fn record_canvas_quads_parallel(
    quads: &[ResolvedUiQuad],
    parallel: bool,
) -> (Vec<UiVertex>, Vec<u32>) {
    if quads.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if !parallel || quads.len() < DEFAULT_PARALLEL_QUAD_THRESHOLD {
        let mut verts = Vec::with_capacity(quads.len() * 4);
        let mut indices = Vec::with_capacity(quads.len() * 6);
        append_quad_chunk(quads, &mut verts, &mut indices);
        return (verts, indices);
    }

    let chunk_len = quads
        .len()
        .div_ceil(rayon::current_num_threads().max(1))
        .max(16);
    let chunk_outputs: Vec<Vec<UiVertex>> = quads
        .par_chunks(chunk_len)
        .map(|slice| {
            let mut local_verts = Vec::with_capacity(slice.len() * 4);
            for quad in slice {
                push_quad_vertices(quad, &mut local_verts);
            }
            local_verts
        })
        .collect();

    let total_verts = quads.len() * 4;
    let mut verts = Vec::with_capacity(total_verts);
    let mut indices = Vec::with_capacity(quads.len() * 6);
    for chunk in chunk_outputs {
        for quad_verts in chunk.as_chunks::<4>().0 {
            let base = verts.len() as u32;
            push_quad_indices(base, &mut indices);
            verts.extend_from_slice(quad_verts);
        }
    }
    (verts, indices)
}

fn append_quad_chunk(quads: &[ResolvedUiQuad], verts: &mut Vec<UiVertex>, indices: &mut Vec<u32>) {
    for quad in quads {
        let base = verts.len() as u32;
        push_quad_vertices(quad, verts);
        push_quad_indices(base, indices);
    }
}

fn push_quad_indices(base: u32, indices: &mut Vec<u32>) {
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn push_quad_vertices(quad: &ResolvedUiQuad, out: &mut Vec<UiVertex>) {
    let hw = (quad.rect.width() * 0.5).max(0.0);
    let hh = (quad.rect.height() * 0.5).max(0.0);
    let x0 = quad.rect.min_x;
    let y0 = quad.rect.min_y;
    let x1 = quad.rect.max_x;
    let y1 = quad.rect.max_y;
    let u0 = quad.uv.min_x;
    let v0 = quad.uv.min_y;
    let u1 = quad.uv.max_x;
    let v1 = quad.uv.max_y;
    let half_ext = [hw, hh];
    let sdf_params = [
        quad.corner_radius.max(0.0),
        quad.border_width.max(0.0),
        0.0,
        0.0,
    ];

    out.extend_from_slice(&[
        UiVertex {
            pos: [x0, y0],
            uv: [u0, v0],
            rect_local: [-hw, -hh],
            rect_half_ext: half_ext,
            color: quad.color,
            border_color: quad.border_color,
            sdf_params,
        },
        UiVertex {
            pos: [x1, y0],
            uv: [u1, v0],
            rect_local: [hw, -hh],
            rect_half_ext: half_ext,
            color: quad.color,
            border_color: quad.border_color,
            sdf_params,
        },
        UiVertex {
            pos: [x1, y1],
            uv: [u1, v1],
            rect_local: [hw, hh],
            rect_half_ext: half_ext,
            color: quad.color,
            border_color: quad.border_color,
            sdf_params,
        },
        UiVertex {
            pos: [x0, y1],
            uv: [u0, v1],
            rect_local: [-hw, hh],
            rect_half_ext: half_ext,
            color: quad.color,
            border_color: quad.border_color,
            sdf_params,
        },
    ]);
}
