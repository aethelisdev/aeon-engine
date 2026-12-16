// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified draw-stream compiler translating per-canvas items into [`UiPassPlan`] slices.
//!
//! Performs single-pass Z-ordered vertex generation, affine transform stack propagation around
//! each layer's local pivot, physical scissor stack intersection, batch merging across shared
//! textures and scissor rectangles, and `LoadOp::Load` pass splitting on `BackdropFilter`.

use ae_plugin_api::{UiRect, UiRenderTransform};
use ae_ui_reactive::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, ResolvedUiTextRun, ResolvedUiTriangle,
};
use glam::{Affine2, Mat2, Vec2};

use super::backdrop_blur::UiBackdropCapturePlan;
use super::frame_snapshot::UiFrameSnapshot;
use super::glyph_cache::{TextRunShapeSpec, UiGlyphAtlasCache, UiGlyphQuad, UiInlineIconPlacement};
use super::pass_plan::{UiDrawBatch, UiPassPlan, UiPassSlice, UiVertex};
use super::texture_registry::{UiTextureFrameSnapshot, WHITE_TEXTURE_INDEX};
use ae_ui_core::UiQualityProfile;

/// Scratch vectors reused across pass-plan builds to avoid per-frame allocations.
#[derive(Debug, Default)]
pub struct UiPlanScratch {
    glyphs: Vec<UiGlyphQuad>,
    icons: Vec<UiInlineIconPlacement>,
    layer_stack: Vec<(Affine2, f32)>,
    clip_stack: Vec<ClipState>,
    opaque_rects_since_capture: Vec<UiRect>,
}

#[derive(Debug, Clone, Copy)]
enum ClipState {
    Active([u32; 4]),
    Empty,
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
    /// Active UI quality profile governing `BackdropBlur` downsample depth and shadow tiers.
    pub quality_profile: UiQualityProfile,
}

/// Compiles all canvases in `snapshot` into a unified, Z-ordered [`UiPassPlan`].
///
/// Shapes text runs through `glyph_cache`, intersects nested `PushClip`/`PopClip` regions against
/// the physical target extent, accumulates affine transforms + opacity across `PushLayer`/`PopLayer`,
/// and splits render passes cleanly across `BackdropFilter` items.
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
            config.quality_profile,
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

struct StreamBuildContext<'a, 'g> {
    canvas_index: usize,
    view_proj_cols: [[f32; 4]; 4],
    depth_test: bool,
    use_scissor: bool,
    textures: &'a UiTextureFrameSnapshot,
    glyph_cache: Option<&'g mut UiGlyphAtlasCache>,
    scratch: &'a mut UiPlanScratch,
    out_plan: &'a mut UiPassPlan,
    quality_profile: UiQualityProfile,
    active_slice_start: usize,
    active_backdrop_capture: Option<usize>,
    next_clear_on_load: bool,
    next_after_backdrop: bool,
    next_backdrop_rect: Option<UiRect>,
    next_backdrop_blur: f32,
    next_trigger_backdrop_capture: Option<usize>,
}

fn compile_canvas_stream(
    spec: CanvasCompileSpec<'_>,
    textures: &UiTextureFrameSnapshot,
    glyph_cache: Option<&mut UiGlyphAtlasCache>,
    scratch: &mut UiPlanScratch,
    quality_profile: UiQualityProfile,
    out_plan: &mut UiPassPlan,
) {
    if spec.stream.items.is_empty() {
        return;
    }
    scratch.layer_stack.clear();
    scratch.layer_stack.push((Affine2::IDENTITY, 1.0));
    scratch.clip_stack.clear();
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
        quality_profile,
        active_slice_start,
        active_backdrop_capture: None,
        next_clear_on_load: spec.first_slice_clears,
        next_after_backdrop: false,
        next_backdrop_rect: None,
        next_backdrop_blur: 0.0,
        next_trigger_backdrop_capture: None,
    };

    for item in &spec.stream.items {
        process_draw_item(item, &mut ctx);
    }
    flush_pass_slice(&mut ctx);
}

fn process_draw_item(item: &ResolvedUiDrawItem, ctx: &mut StreamBuildContext<'_, '_>) {
    match item {
        ResolvedUiDrawItem::PushClip { clip, .. } => push_clip(clip.rect, ctx),
        ResolvedUiDrawItem::PopClip => {
            let _ = ctx.scratch.clip_stack.pop();
        }
        ResolvedUiDrawItem::PushLayer {
            transform,
            alpha,
            bounds,
            ..
        } => push_layer(transform, *alpha, *bounds, ctx),
        ResolvedUiDrawItem::PopLayer => {
            if ctx.scratch.layer_stack.len() > 1 {
                ctx.scratch.layer_stack.pop();
            }
        }
        ResolvedUiDrawItem::BackdropFilter {
            rect,
            corner_radius,
            blur_radius,
            ..
        } => process_backdrop_filter(*rect, *corner_radius, *blur_radius, ctx),
        ResolvedUiDrawItem::Quad { quad, .. } => emit_quad_item(quad, ctx),
        ResolvedUiDrawItem::Triangle { triangle, .. } => emit_triangle_item(triangle, ctx),
        ResolvedUiDrawItem::TextRun { run, .. } => emit_text_run_item(run, ctx),
    }
}

fn process_backdrop_filter(
    rect: UiRect,
    corner_radius: f32,
    blur_radius: f32,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let effective_blur = ctx.quality_profile.resolve_blur_radius(blur_radius);
    if effective_blur <= 0.0 {
        ctx.out_plan.report.culled_low_tier_blurs += 1;
        return;
    }
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer(ctx);
    let filter_aabb = transformed_aabb(xform, rect);
    let filter_rect = UiRect::new(
        filter_aabb[0],
        filter_aabb[1],
        filter_aabb[2],
        filter_aabb[3],
    );

    let reusable_cap = ctx.active_backdrop_capture.filter(|_| {
        !ctx.scratch
            .opaque_rects_since_capture
            .iter()
            .any(|opaque| rects_overlap(*opaque, filter_rect))
    });

    let capture_id = if let Some(existing_id) = reusable_cap {
        ctx.out_plan.report.shared_backdrop_reuses += 1;
        if let Some(cap) = ctx.out_plan.backdrop_captures.get_mut(existing_id) {
            cap.max_effective_radius = cap.max_effective_radius.max(effective_blur);
        }
        existing_id
    } else {
        flush_pass_slice(ctx);
        let new_id = ctx.out_plan.backdrop_captures.len();
        ctx.out_plan.backdrop_captures.push(UiBackdropCapturePlan {
            capture_index: new_id,
            max_effective_radius: effective_blur,
        });
        ctx.scratch.opaque_rects_since_capture.clear();
        ctx.active_backdrop_capture = Some(new_id);
        ctx.out_plan.report.backdrop_split_count += 1;
        ctx.out_plan.report.backdrop_capture_count += 1;
        ctx.next_clear_on_load = false;
        ctx.next_after_backdrop = true;
        ctx.next_backdrop_rect = Some(rect);
        ctx.next_backdrop_blur = effective_blur;
        ctx.next_trigger_backdrop_capture = Some(new_id);
        new_id
    };

    if rect.width() <= 0.0 || rect.height() <= 0.0 || layer_alpha <= 0.0005 {
        return;
    }
    let scale = ctx.out_plan.scale_factor;
    let logical_extent = [
        (ctx.out_plan.target_size[0] as f32 / scale).max(1.0),
        (ctx.out_plan.target_size[1] as f32 / scale).max(1.0),
    ];
    push_textured_rect_verts(
        RectEmitSpec {
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, layer_alpha],
            border_color: [0.0; 4],
            mode: RectSdfMode::Panel {
                corner_radius: corner_radius.max(0.0),
                border_width: 0.0,
            },
            screen_space_uv_extent: Some(logical_extent),
        },
        xform,
        RectTarget {
            canvas_index: ctx.canvas_index,
            texture_index: WHITE_TEXTURE_INDEX,
            backdrop_capture_id: Some(capture_id),
            scissor,
            slice_start: ctx.active_slice_start,
        },
        ctx.out_plan,
    );
}

fn rects_overlap(a: UiRect, b: UiRect) -> bool {
    a.min_x < b.max_x && a.max_x > b.min_x && a.min_y < b.max_y && a.max_y > b.min_y
}

fn flush_pass_slice(ctx: &mut StreamBuildContext<'_, '_>) {
    let end = ctx.out_plan.batches.len();
    if end > ctx.active_slice_start {
        ctx.out_plan.slices.push(UiPassSlice {
            canvas_index: ctx.canvas_index,
            view_proj_cols: ctx.view_proj_cols,
            depth_test: ctx.depth_test,
            clear_on_load: ctx.next_clear_on_load,
            after_backdrop_filter: ctx.next_after_backdrop,
            backdrop_rect: ctx.next_backdrop_rect,
            backdrop_blur_radius: ctx.next_backdrop_blur,
            trigger_backdrop_capture: ctx.next_trigger_backdrop_capture,
            batch_range: ctx.active_slice_start..end,
        });
        ctx.active_slice_start = end;
        ctx.next_clear_on_load = false;
        ctx.next_after_backdrop = false;
        ctx.next_trigger_backdrop_capture = None;
    }
}

fn current_layer(ctx: &StreamBuildContext<'_, '_>) -> (Affine2, f32) {
    ctx.scratch
        .layer_stack
        .last()
        .copied()
        .unwrap_or((Affine2::IDENTITY, 1.0))
}

fn push_layer(
    transform: &UiRenderTransform,
    opacity: f32,
    bounds: UiRect,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let (parent_xform, parent_alpha) = current_layer(ctx);
    let safe_alpha = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let local = affine_from_render_transform(transform, bounds);
    ctx.scratch
        .layer_stack
        .push((parent_xform * local, parent_alpha * safe_alpha));
}

fn push_clip(rect: UiRect, ctx: &mut StreamBuildContext<'_, '_>) {
    if !ctx.use_scissor {
        return;
    }
    let parent_clip = ctx.scratch.clip_stack.last().copied();
    if matches!(parent_clip, Some(ClipState::Empty)) {
        ctx.scratch.clip_stack.push(ClipState::Empty);
        return;
    }
    let (xform, _) = current_layer(ctx);
    let [tw, th] = ctx.out_plan.target_size;
    let scale = ctx.out_plan.scale_factor;
    let aabb = transformed_aabb(xform, rect);
    let min_x = (aabb[0] * scale).floor().max(0.0) as u32;
    let min_y = (aabb[1] * scale).floor().max(0.0) as u32;
    let max_x = (aabb[2] * scale).ceil().clamp(0.0, tw as f32) as u32;
    let max_y = (aabb[3] * scale).ceil().clamp(0.0, th as f32) as u32;
    let (p_left, p_top, p_right, p_bottom) = match parent_clip {
        Some(ClipState::Active([px, py, pw, ph])) => (px, py, px + pw, py + ph),
        _ => (0, 0, tw, th),
    };
    let left = min_x.max(p_left);
    let top = min_y.max(p_top);
    let right = max_x.min(p_right);
    let bottom = max_y.min(p_bottom);
    if right <= left || bottom <= top {
        ctx.scratch.clip_stack.push(ClipState::Empty);
    } else {
        ctx.scratch
            .clip_stack
            .push(ClipState::Active([left, top, right - left, bottom - top]));
    }
}

fn active_scissor_or_culled(ctx: &mut StreamBuildContext<'_, '_>) -> Result<Option<[u32; 4]>, ()> {
    if !ctx.use_scissor {
        return Ok(None);
    }
    match ctx.scratch.clip_stack.last().copied() {
        Some(ClipState::Empty) => {
            ctx.out_plan.report.culled_empty_clip_items += 1;
            Err(())
        }
        Some(ClipState::Active(rect)) => Ok(Some(rect)),
        None => Ok(Some([
            0,
            0,
            ctx.out_plan.target_size[0],
            ctx.out_plan.target_size[1],
        ])),
    }
}

fn emit_quad_item(quad: &ResolvedUiQuad, ctx: &mut StreamBuildContext<'_, '_>) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer(ctx);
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
    let (xform, layer_alpha) = current_layer(ctx);
    let alpha = layer_alpha * tri.color[3].clamp(0.0, 1.0);
    if alpha <= 0.0005 {
        return;
    }
    let color = [tri.color[0], tri.color[1], tri.color[2], alpha];
    let texture_index = ctx.textures.resolve_index(tri.texture_id);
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
    let (xform, layer_alpha) = current_layer(ctx);
    ctx.out_plan.report.text_run_count += 1;
    let Some(cache) = ctx.glyph_cache.as_deref_mut() else {
        return;
    };
    ctx.scratch.glyphs.clear();
    ctx.scratch.icons.clear();
    cache.shape_text_run(
        run,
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
                backdrop_capture_id: None,
                scissor,
                slice_start: ctx.active_slice_start,
            },
            ctx.out_plan,
        );
        ctx.out_plan.report.glyph_count += 1;
    }
    for icon in &ctx.scratch.icons {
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
                backdrop_capture_id: None,
                scissor,
                slice_start: ctx.active_slice_start,
            },
            ctx.out_plan,
        );
        ctx.out_plan.report.inline_icon_count += 1;
    }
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
        && last.backdrop_capture_id == spec.backdrop_capture_id
        && last.scissor_rect == spec.scissor_rect
    {
        last.index_count += spec.index_count;
        return;
    }
    out_plan.batches.push(UiDrawBatch {
        canvas_index: spec.canvas_index,
        texture_index: spec.texture_index,
        backdrop_capture_id: spec.backdrop_capture_id,
        scissor_rect: spec.scissor_rect,
        index_start: spec.index_start,
        index_count: spec.index_count,
    });
}

fn matrix_has_rotation_or_skew(mat: Mat2) -> bool {
    mat.x_axis.y.abs() > 1e-4
        || mat.y_axis.x.abs() > 1e-4
        || mat.x_axis.x < 0.0
        || mat.y_axis.y < 0.0
}

fn affine_from_render_transform(transform: &UiRenderTransform, bounds: UiRect) -> Affine2 {
    let pivot = Vec2::new(
        bounds.min_x + bounds.width() * sanitize_finite(transform.pivot[0], 0.5),
        bounds.min_y + bounds.height() * sanitize_finite(transform.pivot[1], 0.5),
    );
    let translation = Vec2::new(
        sanitize_finite(transform.translation[0], 0.0),
        sanitize_finite(transform.translation[1], 0.0),
    );
    let rot_rad = sanitize_finite(transform.rotation_deg, 0.0).to_radians();
    let sx = sanitize_finite(transform.scale[0], 1.0);
    let sy = sanitize_finite(transform.scale[1], 1.0);
    let kx = sanitize_finite(transform.shear[0], 0.0)
        .clamp(-89.0, 89.0)
        .to_radians()
        .tan();
    let ky = sanitize_finite(transform.shear[1], 0.0)
        .clamp(-89.0, 89.0)
        .to_radians()
        .tan();

    let linear = Mat2::from_angle(rot_rad)
        * Mat2::from_cols(Vec2::new(1.0, ky), Vec2::new(kx, 1.0))
        * Mat2::from_diagonal(Vec2::new(sx, sy));
    Affine2::from_translation(pivot + translation)
        * Affine2::from_mat2(linear)
        * Affine2::from_translation(-pivot)
}

fn transformed_aabb(xform: Affine2, rect: UiRect) -> [f32; 4] {
    let corners = [
        Vec2::new(rect.min_x, rect.min_y),
        Vec2::new(rect.max_x, rect.min_y),
        Vec2::new(rect.max_x, rect.max_y),
        Vec2::new(rect.min_x, rect.max_y),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for corner in corners {
        let p = xform.transform_point2(corner);
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    [min_x, min_y, max_x, max_y]
}

const fn sanitize_finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

const fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}
