// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified draw-stream compiler translating per-canvas items into [`UiPassPlan`] slices.
//!
//! Performs single-pass Z-ordered vertex generation, affine transform stack propagation around
//! each layer's local pivot, nested SDF (`MAX_NESTED_SDF_MASKS = 4`) + hardware `stencil_ref`
//! clipping, isolated intermediate layer planning, and `LoadOp::Load` pass splitting.

use ae_plugin_api::{UiRect, UiRenderTransform};
use ae_ui_core::{UiAccessibilitySettings, UiHdrConfig, UiQualityProfile};
use ae_ui_reactive::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, ResolvedUiTriangle,
};
use glam::{Affine2, Vec2};

use crate::unified_renderer::frame_snapshot::UiFrameSnapshot;
use crate::unified_renderer::glyph_cache::{UiGlyphAtlasCache, UiGlyphQuad, UiInlineIconPlacement};
use crate::unified_renderer::layer_plan_ops::{
    LayerFrameState, LayerPushSpec, current_layer_xform_alpha, pop_layer_frame, push_layer_frame,
    transformed_aabb, trigger_backdrop_filter,
};
use crate::unified_renderer::mask_layer_planner::{
    active_scissor_or_culled, active_stencil_draw_op, ensure_active_color_uniform,
    flush_pass_slice, pop_clip_mask, push_clip_mask,
};
use crate::unified_renderer::mask_stack::{
    ClipFrameAction, ScissorClipState, SdfMaskSlot, StencilMaskFrame,
};
use crate::unified_renderer::pass_plan::{UiDrawBatch, UiPassPlan, UiVertex};
use crate::unified_renderer::retained_layer::{
    UiRetainedLayerPlan, find_matching_retained_pop, fingerprint_retained_scope,
};
use crate::unified_renderer::text_plan_ops::emit_text_run_item;
pub(crate) use crate::unified_renderer::text_plan_ops::push_inline_icon_quad;
use crate::unified_renderer::texture_registry::{UiTextureFrameSnapshot, WHITE_TEXTURE_INDEX};

/// Scratch vectors reused across pass-plan builds to avoid per-frame allocations.
#[derive(Debug, Default)]
pub struct UiPlanScratch {
    pub(crate) glyphs: Vec<UiGlyphQuad>,
    pub(crate) icons: Vec<UiInlineIconPlacement>,
    pub(crate) layer_stack: Vec<LayerFrameState>,
    pub(crate) clip_stack: Vec<(ScissorClipState, ClipFrameAction)>,
    pub(crate) sdf_masks: Vec<SdfMaskSlot>,
    pub(crate) stencil_stack: Vec<StencilMaskFrame>,
    pub(crate) opaque_rects_since_capture: Vec<UiRect>,
    pub(crate) coalesce_buf: Vec<UiDrawBatch>,
}

/// Configuration controlling pass-plan compilation over a [`UiFrameSnapshot`].
#[derive(Debug, Clone, Copy)]
pub struct PassPlanConfig {
    /// Physical render target extent `[width, height]`.
    pub target_size: [u32; 2],
    /// Framebuffer DPI scale factor.
    pub scale_factor: f32,
    /// When `true`, the first pass slice uses `LoadOp::Clear`; all split slices use `LoadOp::Load`.
    pub clear_first_pass: bool,
    /// Active UI quality profile governing `BackdropBlur`, filters, shadows, and isolated layers.
    pub quality_profile: UiQualityProfile,
    /// HDR paper-white and wide-gamut configuration folded into draw uniforms and cache keys.
    pub hdr: UiHdrConfig,
    /// Accessibility settings (`color_blind_mode`, `text_scale`, `high_contrast`, `reduce_motion`).
    pub accessibility: UiAccessibilitySettings,
}

/// Compiles all canvases in `snapshot` into a unified, Z-ordered [`UiPassPlan`].
///
/// Shapes text runs through `glyph_cache`, tracks analytical SDF + hardware stencil masks,
/// routes isolated/filtered subtrees into pooled intermediate layers, and splits render passes
/// cleanly across `BackdropFilter` and composite boundaries.
pub fn build_pass_plan(
    snapshot: &UiFrameSnapshot,
    textures: &UiTextureFrameSnapshot,
    glyph_cache: Option<&mut UiGlyphAtlasCache>,
    scratch: &mut UiPlanScratch,
    config: PassPlanConfig,
    out_plan: &mut UiPassPlan,
) {
    out_plan.clear();
    out_plan.target_size = [config.target_size[0].max(1), config.target_size[1].max(1)];
    out_plan.scale_factor = sanitize_scale(config.scale_factor);
    out_plan.texture_slot_count = textures.total_slots().max(3);

    let mut glyph_cache = glyph_cache;
    for (canvas_index, canvas) in snapshot.canvases().iter().enumerate() {
        compile_canvas_stream(
            CanvasCompileSpec {
                canvas_index,
                stream: &canvas.stream,
                view_proj_cols: canvas.projection.to_view_proj_cols(),
                depth_test: canvas.projection.depth_test(),
                use_scissor: canvas.projection.uses_screen_scissor(),
                viewport_origin: canvas.projection.viewport_origin(),
                canvas_screen_scissor: canvas
                    .projection
                    .screen_scissor_rect(out_plan.scale_factor, out_plan.target_size),
                first_slice_clears: config.clear_first_pass && canvas_index == 0,
            },
            textures,
            glyph_cache.as_deref_mut(),
            scratch,
            config,
            out_plan,
        );
    }
    out_plan.report.batch_count = out_plan.batches.len();
    out_plan.report.pass_slice_count = out_plan.slices.len();
}

struct CanvasCompileSpec<'a> {
    canvas_index: usize,
    stream: &'a ResolvedUiDrawStream,
    view_proj_cols: [[f32; 4]; 4],
    depth_test: bool,
    use_scissor: bool,
    viewport_origin: [f32; 2],
    canvas_screen_scissor: Option<[u32; 4]>,
    first_slice_clears: bool,
}

pub(crate) struct StreamBuildContext<'a, 'g> {
    pub canvas_index: usize,
    pub view_proj_cols: [[f32; 4]; 4],
    pub depth_test: bool,
    pub use_scissor: bool,
    pub viewport_origin: [f32; 2],
    pub canvas_screen_scissor: Option<[u32; 4]>,
    pub textures: &'a UiTextureFrameSnapshot,
    pub glyph_cache: Option<&'g mut UiGlyphAtlasCache>,
    pub scratch: &'a mut UiPlanScratch,
    pub out_plan: &'a mut UiPassPlan,
    pub quality_profile: UiQualityProfile,
    pub hdr: UiHdrConfig,
    pub accessibility: UiAccessibilitySettings,
    pub active_slice_start: usize,
    pub active_layer_id: Option<usize>,
    pub active_slice_uses_stencil: bool,
    pub cached_color_uniform: Option<(u32, usize)>,
    pub active_backdrop_capture: Option<usize>,
    pub next_clear_on_load: bool,
    pub next_after_backdrop: bool,
    pub next_backdrop_rect: Option<UiRect>,
    pub next_backdrop_blur: f32,
    pub next_trigger_backdrop_capture: Option<usize>,
}

fn compile_canvas_stream(
    spec: CanvasCompileSpec<'_>,
    textures: &UiTextureFrameSnapshot,
    glyph_cache: Option<&mut UiGlyphAtlasCache>,
    scratch: &mut UiPlanScratch,
    config: PassPlanConfig,
    out_plan: &mut UiPassPlan,
) {
    if spec.stream.items.is_empty() {
        return;
    }
    scratch.layer_stack.clear();
    scratch.layer_stack.push(LayerFrameState::default());
    scratch.clip_stack.clear();
    scratch.sdf_masks.clear();
    scratch.stencil_stack.clear();
    scratch.opaque_rects_since_capture.clear();

    let active_slice_start = out_plan.batches.len();
    let mut ctx = StreamBuildContext {
        canvas_index: spec.canvas_index,
        view_proj_cols: spec.view_proj_cols,
        depth_test: spec.depth_test,
        use_scissor: spec.use_scissor,
        viewport_origin: spec.viewport_origin,
        canvas_screen_scissor: spec.canvas_screen_scissor,
        textures,
        glyph_cache,
        scratch,
        out_plan,
        quality_profile: config.quality_profile,
        hdr: config.hdr,
        accessibility: config.accessibility.sanitized(),
        active_slice_start,
        active_layer_id: None,
        active_slice_uses_stencil: false,
        cached_color_uniform: None,
        active_backdrop_capture: None,
        next_clear_on_load: spec.first_slice_clears,
        next_after_backdrop: false,
        next_backdrop_rect: None,
        next_backdrop_blur: 0.0,
        next_trigger_backdrop_capture: None,
    };

    compile_item_range(&spec.stream.items, 0, spec.stream.items.len(), &mut ctx);
    while !ctx.scratch.clip_stack.is_empty() {
        pop_clip_mask(&mut ctx);
    }
    while ctx.scratch.layer_stack.len() > 1 {
        pop_layer_frame(&mut ctx);
    }
    flush_pass_slice(&mut ctx);
}

fn compile_item_range(
    items: &[ResolvedUiDrawItem],
    start: usize,
    end: usize,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let mut idx = start;
    while idx < end {
        let item = &items[idx];
        if let ResolvedUiDrawItem::PushRetainedLayer {
            node_bits,
            cache_key,
            bounds,
            force_dirty,
            render_every_n_frames,
        } = item
        {
            let pop_idx = find_matching_retained_pop(items, idx).min(end);
            let inner_end = pop_idx;
            let (parent_xform, parent_alpha) = current_layer_xform_alpha(ctx);
            let digest = fingerprint_retained_scope(
                *cache_key
                    ^ ((ctx.accessibility.color_blind_mode as u64) << 48)
                    ^ u64::from(ctx.accessibility.text_scale.to_bits()),
                *bounds,
                parent_xform,
                parent_alpha,
                ctx.out_plan.scale_factor,
                ctx.hdr,
                &items[idx + 1..inner_end],
            );
            flush_pass_slice(ctx);
            let render_step_start = ctx.out_plan.steps.len();
            push_layer_frame(
                LayerPushSpec {
                    transform: &UiRenderTransform::default(),
                    opacity: 1.0,
                    bounds: *bounds,
                    isolated: true,
                    filters: &[],
                    blend_mode: *b"norm",
                },
                ctx,
            );
            let layer_id = ctx.active_layer_id;
            compile_item_range(items, idx + 1, inner_end, ctx);
            flush_pass_slice(ctx);
            let render_step_end = ctx.out_plan.steps.len();
            pop_layer_frame(ctx);
            if let Some(lid) = layer_id {
                ctx.out_plan.retained_layers.push(UiRetainedLayerPlan {
                    entity_bits: *node_bits,
                    layer_id: lid,
                    digest,
                    force_dirty: *force_dirty,
                    render_every_n_frames: *render_every_n_frames,
                    render_step_range: render_step_start..render_step_end,
                });
            }
            idx = pop_idx.saturating_add(1);
            continue;
        }
        if let Some(consumed) = try_emit_parallel_flat_quad_run(items, idx, end, ctx) {
            idx += consumed;
            continue;
        }
        process_draw_item(item, ctx);
        idx += 1;
    }
}

fn try_emit_parallel_flat_quad_run(
    items: &[ResolvedUiDrawItem],
    start: usize,
    end: usize,
    ctx: &mut StreamBuildContext<'_, '_>,
) -> Option<usize> {
    let ResolvedUiDrawItem::Quad { quad: first, .. } = &items[start] else {
        return None;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    if xform != Affine2::IDENTITY
        || (layer_alpha - 1.0).abs() > f32::EPSILON
        || !ctx.scratch.sdf_masks.is_empty()
        || ctx.active_backdrop_capture.is_some()
    {
        return None;
    }
    let first_tex = first.texture_id;
    let mut run_len = 1_usize;
    while start + run_len < end {
        let ResolvedUiDrawItem::Quad { quad, .. } = &items[start + run_len] else {
            break;
        };
        if quad.texture_id != first_tex {
            break;
        }
        run_len += 1;
    }
    if run_len < crate::unified_renderer::parallel_paint::DEFAULT_PARALLEL_QUAD_THRESHOLD {
        return None;
    }
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return Some(run_len);
    };
    let mut batch_quads = Vec::with_capacity(run_len);
    for item in &items[start..start + run_len] {
        if let ResolvedUiDrawItem::Quad { quad, .. } = item
            && quad.rect.width() > 0.0
            && quad.rect.height() > 0.0
            && (quad.color[3].clamp(0.0, 1.0) > 0.0005
                || (quad.border_width > 0.0 && quad.border_color[3].clamp(0.0, 1.0) > 0.0005))
        {
            batch_quads.push(*quad);
        }
    }
    if batch_quads.is_empty() {
        return Some(run_len);
    }
    let texture_index = ctx.textures.resolve_index(first_tex);
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    for q in &mut batch_quads {
        let (_, remapped_uv) = ctx.textures.resolve_index_and_uv(q.texture_id, q.uv);
        q.uv = remapped_uv;
    }
    let (verts, indices) =
        crate::unified_renderer::parallel_paint::record_canvas_quads_parallel(&batch_quads, true);
    let base_vert = ctx.out_plan.vertices.len() as u32;
    let index_start = ctx.out_plan.indices.len() as u32;
    let index_count = indices.len() as u32;
    ctx.out_plan.vertices.extend_from_slice(&verts);
    ctx.out_plan
        .indices
        .extend(indices.into_iter().map(|i| i.saturating_add(base_vert)));
    ctx.out_plan
        .batches
        .push(crate::unified_renderer::pass_plan::UiDrawBatch {
            canvas_index: ctx.canvas_index,
            texture_index,
            uniform_index,
            stencil_op,
            backdrop_capture_id: None,
            scissor_rect: scissor,
            index_start,
            index_count,
        });
    ctx.out_plan.report.quad_count += batch_quads.len();
    Some(run_len)
}

fn process_draw_item(item: &ResolvedUiDrawItem, ctx: &mut StreamBuildContext<'_, '_>) {
    match item {
        ResolvedUiDrawItem::PushClip { clip, .. } => push_clip_mask(*clip, ctx),
        ResolvedUiDrawItem::PopClip => pop_clip_mask(ctx),
        ResolvedUiDrawItem::PushLayer {
            transform,
            alpha,
            bounds,
            isolated,
            filters,
            blend_mode,
            ..
        } => push_layer_frame(
            LayerPushSpec {
                transform,
                opacity: *alpha,
                bounds: *bounds,
                isolated: *isolated,
                filters,
                blend_mode: *blend_mode,
            },
            ctx,
        ),
        ResolvedUiDrawItem::PopLayer => pop_layer_frame(ctx),
        ResolvedUiDrawItem::BackdropFilter {
            rect,
            corner_radius,
            blur_radius,
            ..
        } => trigger_backdrop_filter(*rect, *corner_radius, *blur_radius, ctx),
        ResolvedUiDrawItem::Quad { quad, .. } => emit_quad_item(quad, ctx),
        ResolvedUiDrawItem::Triangle { triangle, .. } => emit_triangle_item(triangle, ctx),
        ResolvedUiDrawItem::TextRun { run, .. } => emit_text_run_item(run, ctx),
        ResolvedUiDrawItem::BoxShadow {
            rect,
            corner_radius,
            shadow,
            ..
        } => crate::unified_renderer::paint_plan_ops::emit_box_shadow_item(
            *rect,
            *corner_radius,
            *shadow,
            ctx,
        ),
        ResolvedUiDrawItem::GradientQuad {
            rect,
            corner_radius,
            border_width,
            border_color,
            gradient,
            ..
        } => crate::unified_renderer::paint_plan_ops::emit_gradient_quad_item(
            crate::unified_renderer::paint_plan_ops::GradientQuadSpec {
                rect: *rect,
                corner_radius: *corner_radius,
                border_width: *border_width,
                border_color: *border_color,
                gradient,
            },
            ctx,
        ),
        ResolvedUiDrawItem::GradientTextRun { run, gradient, .. } => {
            crate::unified_renderer::paint_plan_ops::emit_gradient_text_item(run, gradient, ctx)
        }
        ResolvedUiDrawItem::VectorPath { bounds, vector, .. } => {
            crate::unified_renderer::paint_plan_ops::emit_vector_canvas_item(*bounds, vector, ctx)
        }
        ResolvedUiDrawItem::PushShaderEffect { bounds, effect, .. } => {
            crate::unified_renderer::paint_plan_ops::push_shader_effect_frame(*bounds, *effect, ctx)
        }
        ResolvedUiDrawItem::PopShaderEffect => {
            crate::unified_renderer::paint_plan_ops::pop_shader_effect_frame(ctx)
        }
        ResolvedUiDrawItem::RenderTargetSurface {
            rect,
            uv,
            texture_id,
            tint,
            corner_radius,
            ..
        } => emit_quad_item(
            &ResolvedUiQuad {
                rect: *rect,
                uv: *uv,
                color: *tint,
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: *corner_radius,
                texture_id: Some(*texture_id),
            },
            ctx,
        ),
        ResolvedUiDrawItem::PushRetainedLayer { .. } | ResolvedUiDrawItem::PopRetainedLayer => {}
    }
}

pub(crate) struct BackdropQuadSpec {
    pub rect: UiRect,
    pub corner_radius: f32,
    pub layer_alpha: f32,
    pub logical_extent: [f32; 2],
    pub xform: Affine2,
    pub capture_id: usize,
    pub scissor: Option<[u32; 4]>,
}

pub(crate) fn emit_backdrop_quad(spec: BackdropQuadSpec, ctx: &mut StreamBuildContext<'_, '_>) {
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    push_textured_rect_verts(
        RectEmitSpec {
            rect: spec.rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, spec.layer_alpha],
            border_color: [0.0; 4],
            mode: RectSdfMode::Panel {
                corner_radius: spec.corner_radius.max(0.0),
                border_width: 0.0,
            },
            screen_space_uv_extent: Some(spec.logical_extent),
            screen_space_uv_origin: ctx.viewport_origin,
        },
        spec.xform,
        RectTarget {
            canvas_index: ctx.canvas_index,
            texture_index: WHITE_TEXTURE_INDEX,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: Some(spec.capture_id),
            scissor: spec.scissor,
            slice_start: ctx.active_slice_start,
        },
        ctx.out_plan,
    );
}

fn emit_quad_item(quad: &ResolvedUiQuad, ctx: &mut StreamBuildContext<'_, '_>) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    let alpha = layer_alpha * quad.color[3].clamp(0.0, 1.0);
    let border_alpha = layer_alpha * quad.border_color[3].clamp(0.0, 1.0);
    if alpha <= 0.0005 && (quad.border_width <= 0.0 || border_alpha <= 0.0005) {
        return;
    }
    if quad.rect.width() <= 0.0 || quad.rect.height() <= 0.0 {
        return;
    }
    let (texture_index, resolved_uv) = ctx.textures.resolve_index_and_uv(quad.texture_id, quad.uv);
    if alpha >= 0.995 && ctx.active_backdrop_capture.is_some() {
        let box_bounds = transformed_aabb(xform, quad.rect);
        ctx.scratch.opaque_rects_since_capture.push(UiRect::new(
            box_bounds[0],
            box_bounds[1],
            box_bounds[2],
            box_bounds[3],
        ));
    }
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    push_textured_rect_verts(
        RectEmitSpec {
            rect: quad.rect,
            uv: [
                resolved_uv.min_x,
                resolved_uv.min_y,
                resolved_uv.max_x,
                resolved_uv.max_y,
            ],
            color: [quad.color[0], quad.color[1], quad.color[2], alpha],
            border_color: [
                quad.border_color[0],
                quad.border_color[1],
                quad.border_color[2],
                border_alpha,
            ],
            mode: RectSdfMode::Panel {
                corner_radius: quad.corner_radius.max(0.0),
                border_width: quad.border_width.max(0.0),
            },
            screen_space_uv_extent: None,
            screen_space_uv_origin: [0.0, 0.0],
        },
        xform,
        RectTarget {
            canvas_index: ctx.canvas_index,
            texture_index,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: None,
            scissor,
            slice_start: ctx.active_slice_start,
        },
        ctx.out_plan,
    );
    ctx.out_plan.report.quad_count += 1;
}

fn emit_triangle_item(tri: &ResolvedUiTriangle, ctx: &mut StreamBuildContext<'_, '_>) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    let alpha = layer_alpha * tri.color[3].clamp(0.0, 1.0);
    if alpha <= 0.0005 {
        return;
    }
    let color = [tri.color[0], tri.color[1], tri.color[2], alpha];
    let (texture_index, tri_uv_region) = ctx
        .textures
        .resolve_index_and_uv(tri.texture_id, UiRect::new(0.0, 0.0, 1.0, 1.0));
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    let base_vertex = ctx.out_plan.vertices.len() as u32;
    let index_start = ctx.out_plan.indices.len() as u32;
    let du = tri_uv_region.max_x - tri_uv_region.min_x;
    let dv = tri_uv_region.max_y - tri_uv_region.min_y;
    for (p, uv) in tri.positions.iter().zip(tri.uvs.iter()) {
        let wp = xform.transform_point2(Vec2::new(p[0], p[1]));
        ctx.out_plan.vertices.push(UiVertex {
            pos: [wp.x, wp.y],
            uv: [
                tri_uv_region.min_x + uv[0] * du,
                tri_uv_region.min_y + uv[1] * dv,
            ],
            rect_local: [0.0, 0.0],
            rect_half_ext: [0.0, 0.0],
            color,
            border_color: [0.0; 4],
            sdf_params: [0.0; 4],
        });
    }
    ctx.out_plan
        .indices
        .extend_from_slice(&[base_vertex, base_vertex + 1, base_vertex + 2]);
    append_or_merge_batch(
        ctx.out_plan,
        BatchAppendSpec {
            slice_start: ctx.active_slice_start,
            canvas_index: ctx.canvas_index,
            texture_index,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: None,
            scissor_rect: scissor,
            index_start,
            index_count: 3,
        },
    );
    ctx.out_plan.report.triangle_count += 1;
}

pub(crate) fn push_flat_triangle_verts(
    positions: [[f32; 2]; 3],
    color: [f32; 4],
    uniform_index: u32,
    xform: Affine2,
    scissor: Option<[u32; 4]>,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    let base_vertex = ctx.out_plan.vertices.len() as u32;
    let index_start = ctx.out_plan.indices.len() as u32;
    for p in positions {
        let wp = xform.transform_point2(Vec2::new(p[0], p[1]));
        ctx.out_plan.vertices.push(UiVertex {
            pos: [wp.x, wp.y],
            uv: [0.0, 0.0],
            rect_local: [0.0, 0.0],
            rect_half_ext: [0.0, 0.0],
            color,
            border_color: [0.0; 4],
            sdf_params: [0.0; 4],
        });
    }
    ctx.out_plan
        .indices
        .extend_from_slice(&[base_vertex, base_vertex + 1, base_vertex + 2]);
    append_or_merge_batch(
        ctx.out_plan,
        BatchAppendSpec {
            slice_start: ctx.active_slice_start,
            canvas_index: ctx.canvas_index,
            texture_index: WHITE_TEXTURE_INDEX,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: None,
            scissor_rect: scissor,
            index_start,
            index_count: 3,
        },
    );
}

pub(crate) use super::rect_batch::{
    BatchAppendSpec, RectEmitSpec, RectSdfMode, RectTarget, append_or_merge_batch,
    push_textured_rect_verts, sanitize_scale,
};
