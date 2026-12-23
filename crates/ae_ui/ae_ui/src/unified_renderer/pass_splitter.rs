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
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, ResolvedUiTextRun, ResolvedUiTriangle,
};
use glam::{Affine2, Vec2};

use super::frame_snapshot::UiFrameSnapshot;
use super::glyph_cache::{TextRunShapeSpec, UiGlyphAtlasCache, UiGlyphQuad, UiInlineIconPlacement};
use super::layer_plan_ops::{
    LayerFrameState, current_layer_xform_alpha, pop_layer_frame, push_layer_frame,
    transformed_aabb, trigger_backdrop_filter,
};
use super::mask_layer_planner::{
    active_scissor_or_culled, active_stencil_draw_op, ensure_active_color_uniform,
    flush_pass_slice, pop_clip_mask, push_clip_mask,
};
use super::mask_stack::{
    ClipFrameAction, ScissorClipState, SdfMaskSlot, StencilMaskFrame, UiStencilBatchOp,
    matrix_has_rotation_or_skew,
};
use super::pass_plan::{UiDrawBatch, UiPassPlan, UiVertex};
use super::retained_layer::{
    UiRetainedLayerPlan, find_matching_retained_pop, fingerprint_retained_scope,
};
use super::texture_registry::{UiTextureFrameSnapshot, WHITE_TEXTURE_INDEX};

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
    first_slice_clears: bool,
}

pub(crate) struct StreamBuildContext<'a, 'g> {
    pub canvas_index: usize,
    pub view_proj_cols: [[f32; 4]; 4],
    pub depth_test: bool,
    pub use_scissor: bool,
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
            push_layer_frame(&UiRenderTransform::default(), 1.0, *bounds, true, &[], ctx);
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
        process_draw_item(item, ctx);
        idx += 1;
    }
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
            ..
        } => push_layer_frame(transform, *alpha, *bounds, *isolated, filters, ctx),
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
        } => super::paint_plan_ops::emit_box_shadow_item(*rect, *corner_radius, *shadow, ctx),
        ResolvedUiDrawItem::GradientQuad {
            rect,
            corner_radius,
            border_width,
            border_color,
            gradient,
            ..
        } => super::paint_plan_ops::emit_gradient_quad_item(
            super::paint_plan_ops::GradientQuadSpec {
                rect: *rect,
                corner_radius: *corner_radius,
                border_width: *border_width,
                border_color: *border_color,
                gradient,
            },
            ctx,
        ),
        ResolvedUiDrawItem::GradientTextRun { run, gradient, .. } => {
            super::paint_plan_ops::emit_gradient_text_item(run, gradient, ctx)
        }
        ResolvedUiDrawItem::VectorPath { bounds, vector, .. } => {
            super::paint_plan_ops::emit_vector_canvas_item(*bounds, vector, ctx)
        }
        ResolvedUiDrawItem::PushShaderEffect { bounds, effect, .. } => {
            super::paint_plan_ops::push_shader_effect_frame(*bounds, *effect, ctx)
        }
        ResolvedUiDrawItem::PopShaderEffect => super::paint_plan_ops::pop_shader_effect_frame(ctx),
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
    let texture_index = ctx.textures.resolve_index(quad.texture_id);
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
            uv: [quad.uv.min_x, quad.uv.min_y, quad.uv.max_x, quad.uv.max_y],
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
    let texture_index = ctx.textures.resolve_index(tri.texture_id);
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    let base_vertex = ctx.out_plan.vertices.len() as u32;
    let index_start = ctx.out_plan.indices.len() as u32;
    for (p, uv) in tri.positions.iter().zip(tri.uvs.iter()) {
        let wp = xform.transform_point2(Vec2::new(p[0], p[1]));
        ctx.out_plan.vertices.push(UiVertex {
            pos: [wp.x, wp.y],
            uv: *uv,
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

fn emit_text_run_item(run: &ResolvedUiTextRun, ctx: &mut StreamBuildContext<'_, '_>) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    ctx.out_plan.report.text_run_count += 1;
    let Some(cache) = ctx.glyph_cache.as_deref_mut() else {
        return;
    };
    ctx.scratch.glyphs.clear();
    ctx.scratch.icons.clear();
    let scaled_run;
    let effective_run = if (ctx.accessibility.text_scale - 1.0).abs() > 1e-4 {
        let mut copy = run.clone();
        copy.font_size = ctx.accessibility.effective_font_size(run.font_size);
        scaled_run = copy;
        &scaled_run
    } else {
        run
    };
    cache.shape_text_run(
        effective_run,
        TextRunShapeSpec {
            alpha: layer_alpha,
            raster_scale: ctx.out_plan.scale_factor,
            is_rotated_or_skewed: matrix_has_rotation_or_skew(xform.matrix2),
            is_world_space: ctx.depth_test || !ctx.use_scissor,
            enable_shadows: ctx.quality_profile.text_shadows_enabled,
        },
        &mut ctx.scratch.glyphs,
        &mut ctx.scratch.icons,
    );
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    for glyph in &ctx.scratch.glyphs {
        push_textured_rect_verts(
            RectEmitSpec {
                rect: UiRect::new(
                    glyph.bounds[0],
                    glyph.bounds[1],
                    glyph.bounds[0] + glyph.bounds[2],
                    glyph.bounds[1] + glyph.bounds[3],
                ),
                uv: glyph.uv_rect,
                color: glyph.color,
                border_color: glyph.outline_color,
                mode: RectSdfMode::Glyph {
                    mode_flag: glyph.mode_flag,
                    sdf_params: glyph.sdf_params,
                },
                screen_space_uv_extent: None,
            },
            xform,
            RectTarget {
                canvas_index: ctx.canvas_index,
                texture_index: glyph.texture_slot,
                uniform_index,
                stencil_op,
                sdf_active,
                backdrop_capture_id: None,
                scissor,
                slice_start: ctx.active_slice_start,
            },
            ctx.out_plan,
        );
        ctx.out_plan.report.glyph_count += 1;
    }
    let icons = std::mem::take(&mut ctx.scratch.icons);
    for icon in &icons {
        push_inline_icon_quad(icon, uniform_index, xform, scissor, ctx);
    }
    ctx.scratch.icons = icons;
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

pub(crate) fn push_inline_icon_quad(
    icon: &UiInlineIconPlacement,
    uniform_index: u32,
    xform: Affine2,
    scissor: Option<[u32; 4]>,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    let tex_slot = ctx.textures.resolve_index(Some(icon.texture_id));
    push_textured_rect_verts(
        RectEmitSpec {
            rect: UiRect::new(
                icon.bounds[0],
                icon.bounds[1],
                icon.bounds[0] + icon.bounds[2],
                icon.bounds[1] + icon.bounds[3],
            ),
            uv: [0.0, 0.0, 1.0, 1.0],
            color: icon.tint,
            border_color: [0.0; 4],
            mode: RectSdfMode::Flat,
            screen_space_uv_extent: None,
        },
        xform,
        RectTarget {
            canvas_index: ctx.canvas_index,
            texture_index: tex_slot,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: None,
            scissor,
            slice_start: ctx.active_slice_start,
        },
        ctx.out_plan,
    );
    ctx.out_plan.report.inline_icon_count += 1;
}

enum RectSdfMode {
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

struct RectEmitSpec {
    rect: UiRect,
    uv: [f32; 4],
    color: [f32; 4],
    border_color: [f32; 4],
    mode: RectSdfMode,
    screen_space_uv_extent: Option<[f32; 2]>,
}

struct RectTarget {
    canvas_index: usize,
    texture_index: u32,
    uniform_index: u32,
    stencil_op: UiStencilBatchOp,
    sdf_active: bool,
    backdrop_capture_id: Option<usize>,
    scissor: Option<[u32; 4]>,
    slice_start: usize,
}

fn push_textured_rect_verts(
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
            Some([lw, lh]) => [p.x / lw, p.y / lh],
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

struct BatchAppendSpec {
    slice_start: usize,
    canvas_index: usize,
    texture_index: u32,
    uniform_index: u32,
    stencil_op: UiStencilBatchOp,
    sdf_active: bool,
    backdrop_capture_id: Option<usize>,
    scissor_rect: Option<[u32; 4]>,
    index_start: u32,
    index_count: u32,
}

fn append_or_merge_batch(out_plan: &mut UiPassPlan, spec: BatchAppendSpec) {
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

const fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}
