// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Textured SDF/flat rectangle vertex emission, draw-batch coalescing, and scale sanitization
//! extracted from [`super::pass_splitter`] for single-responsibility modularity.

use super::pass_plan::{UiDrawBatch, UiPassPlan, UiVertex};
use crate::unified_renderer::mask_stack::UiStencilBatchOp;
use ae_plugin_api::UiRect;
use glam::{Affine2, Vec2};

/// Shading mode encoded into vertex `rect_half_ext` and `sdf_params` for a quad.
pub(crate) enum RectSdfMode {
    Panel {
        corner_radius: f32,
        border_width: f32,
    },
    Glyph {
        mode_flag: [f32; 2],
        sdf_params: [f32; 4],
    },
    Flat,
}

/// Geometry, UV, color, and SDF inputs for emitting one quad into a [`UiPassPlan`].
pub(crate) struct RectEmitSpec {
    pub rect: UiRect,
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub border_color: [f32; 4],
    pub mode: RectSdfMode,
    pub screen_space_uv_extent: Option<[f32; 2]>,
    pub screen_space_uv_origin: [f32; 2],
}

/// Render-state key binding a quad's triangles to the active [`UiDrawBatch`].
pub(crate) struct RectTarget {
    pub canvas_index: usize,
    pub texture_index: u32,
    pub uniform_index: u32,
    pub stencil_op: UiStencilBatchOp,
    pub sdf_active: bool,
    pub backdrop_capture_id: Option<usize>,
    pub scissor: Option<[u32; 4]>,
    pub slice_start: usize,
}

/// Descriptor for appending or coalescing a contiguous range of triangle indices into `out_plan`.
pub(crate) struct BatchAppendSpec {
    pub slice_start: usize,
    pub canvas_index: usize,
    pub texture_index: u32,
    pub uniform_index: u32,
    pub stencil_op: UiStencilBatchOp,
    pub sdf_active: bool,
    pub backdrop_capture_id: Option<usize>,
    pub scissor_rect: Option<[u32; 4]>,
    pub index_start: u32,
    pub index_count: u32,
}

/// Transforms and appends one quad's 4 vertices and 6 indices into `out_plan`, merging adjacent
/// compatible draw batches automatically.
pub(crate) fn push_textured_rect_verts(
    spec: RectEmitSpec,
    xform: Affine2,
    target: RectTarget,
    out_plan: &mut UiPassPlan,
) {
    let left = spec.rect.min_x;
    let top = spec.rect.min_y;
    let right = spec.rect.max_x;
    let bottom = spec.rect.max_y;
    let hw = (right - left) * 0.5;
    let hh = (bottom - top) * 0.5;
    let (half_ext, sdf_params) = match spec.mode {
        RectSdfMode::Panel {
            corner_radius,
            border_width,
        } => ([hw, hh], [corner_radius, border_width, 0.0, 0.0]),
        RectSdfMode::Glyph {
            mode_flag,
            sdf_params,
        } => (mode_flag, sdf_params),
        RectSdfMode::Flat => ([0.0, 0.0], [0.0; 4]),
    };
    let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let uvs = [
        [spec.uv[0], spec.uv[1]],
        [spec.uv[2], spec.uv[1]],
        [spec.uv[2], spec.uv[3]],
        [spec.uv[0], spec.uv[3]],
    ];
    let locals = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];

    let base_vertex = out_plan.vertices.len() as u32;
    let index_start = out_plan.indices.len() as u32;
    for idx in 0..4 {
        let p = xform.transform_point2(Vec2::new(corners[idx][0], corners[idx][1]));
        let uv = match spec.screen_space_uv_extent {
            Some([lw, lh]) => [
                (p.x + spec.screen_space_uv_origin[0]) / lw,
                (p.y + spec.screen_space_uv_origin[1]) / lh,
            ],
            None => uvs[idx],
        };
        out_plan.vertices.push(UiVertex {
            pos: [p.x, p.y],
            uv,
            rect_local: locals[idx],
            rect_half_ext: half_ext,
            color: spec.color,
            border_color: spec.border_color,
            sdf_params,
        });
    }
    out_plan.indices.extend_from_slice(&[
        base_vertex,
        base_vertex + 1,
        base_vertex + 2,
        base_vertex,
        base_vertex + 2,
        base_vertex + 3,
    ]);
    append_or_merge_batch(
        out_plan,
        BatchAppendSpec {
            slice_start: target.slice_start,
            canvas_index: target.canvas_index,
            texture_index: target.texture_index,
            uniform_index: target.uniform_index,
            stencil_op: target.stencil_op,
            sdf_active: target.sdf_active,
            backdrop_capture_id: target.backdrop_capture_id,
            scissor_rect: target.scissor,
            index_start,
            index_count: 6,
        },
    );
}

/// Merges `spec` onto the trailing batch of the current pass slice when all pipeline state keys
/// match; otherwise pushes a fresh [`UiDrawBatch`].
pub(crate) fn append_or_merge_batch(out_plan: &mut UiPassPlan, spec: BatchAppendSpec) {
    if out_plan.batches.len() > spec.slice_start
        && let Some(last) = out_plan.batches.last_mut()
        && last.canvas_index == spec.canvas_index
        && last.texture_index == spec.texture_index
        && last.uniform_index == spec.uniform_index
        && last.stencil_op == spec.stencil_op
        && last.backdrop_capture_id == spec.backdrop_capture_id
        && last.scissor_rect == spec.scissor_rect
    {
        last.index_count += spec.index_count;
        return;
    }
    if spec.sdf_active {
        out_plan.report.analytical_sdf_mask_batches += 1;
    }
    out_plan.batches.push(UiDrawBatch {
        canvas_index: spec.canvas_index,
        texture_index: spec.texture_index,
        uniform_index: spec.uniform_index,
        stencil_op: spec.stencil_op,
        backdrop_capture_id: spec.backdrop_capture_id,
        scissor_rect: spec.scissor_rect,
        index_start: spec.index_start,
        index_count: spec.index_count,
    });
}

/// Clamps non-finite or non-positive DPI scale factors to `1.0`.
#[must_use]
pub(crate) const fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}
