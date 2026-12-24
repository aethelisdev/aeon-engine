// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pass-plan compilers for `U4.2b` analytical gradients, gradient text, outer/inner box shadows
//! & glows, CPU-tessellated 2D Bezier/SVG vector canvases, and isolated shader effect scopes.

use ae_plugin_api::{UiGradient, UiRect, UiShaderEffect, UiShadowLayer, UiVectorCanvas};
use ae_ui_core::vector::tessellate_vector_canvas;
use ae_ui_reactive::ResolvedUiTextRun;
use glam::{Affine2, Vec2};

use crate::unified_renderer::glyph_cache::{TextRunShapeSpec, UiGlyphQuad};
use crate::unified_renderer::layer_plan_ops::{
    LayerFrameState, current_layer_xform_alpha, transformed_aabb,
};
use crate::unified_renderer::mask_layer_planner::{
    active_scissor_for_composite, active_scissor_or_culled, ensure_active_color_uniform,
    flush_pass_slice,
};
use crate::unified_renderer::mask_stack::matrix_has_rotation_or_skew;
use crate::unified_renderer::paint_effects::{
    PaintVertex, UiPaintDraw, UiPaintUniforms, pack_gradient_fields, paint_uniform_from_pass,
};
use crate::unified_renderer::pass_plan::{UiPassPlan, UiPlanStep};
use crate::unified_renderer::pass_splitter::{
    StreamBuildContext, push_flat_triangle_verts, push_inline_icon_quad,
};
use crate::unified_renderer::shader_effect::UiShaderEffectJob;
use crate::unified_renderer::texture_registry::WHITE_TEXTURE_INDEX;

/// Parameters forwarded to [`emit_gradient_quad_item`].
pub(crate) struct GradientQuadSpec<'a> {
    pub rect: UiRect,
    pub corner_radius: f32,
    pub border_width: f32,
    pub border_color: [f32; 4],
    pub gradient: &'a UiGradient,
}

struct PaintQuadEmitSpec {
    draw_rect: UiRect,
    host_center: Vec2,
    grad_rect: UiRect,
    xform: Affine2,
    uniform: UiPaintUniforms,
    texture_index: u32,
    scissor: Option<[u32; 4]>,
}

/// Emits an analytical SDF outer box shadow, centered glow, or inset inner shadow.
pub(crate) fn emit_box_shadow_item(
    rect: UiRect,
    corner_radius: f32,
    shadow: UiShadowLayer,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    if !ctx.quality_profile.box_shadows_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
        return;
    }
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    let clean = shadow.sanitized();
    let alpha = (clean.color[3] * layer_alpha).clamp(0.0, 1.0);
    if alpha <= 0.0005 {
        return;
    }

    let base_uniform_idx = ensure_active_color_uniform(ctx);
    let Some(pass_uniform) = ctx
        .out_plan
        .uniforms
        .get(base_uniform_idx as usize)
        .copied()
    else {
        return;
    };
    let hw = rect.width() * 0.5;
    let hh = rect.height() * 0.5;
    let mode = if clean.inset { 2.0 } else { 1.0 };
    let mut uniform = paint_uniform_from_pass(&pass_uniform, mode);
    uniform.mode_params[1] = corner_radius.max(0.0);
    uniform.box_params = [hw, hh, clean.blur_radius.max(0.0), clean.spread];
    uniform.grad_params = [clean.offset[0], clean.offset[1], 0.0, 0.0];
    uniform.shadow_color = [clean.color[0], clean.color[1], clean.color[2], alpha];

    let pad = if clean.inset {
        0.0
    } else {
        (clean.blur_radius.max(0.0) * 1.75) + clean.spread.max(0.0) + 2.0
    };
    let draw_rect = if clean.inset {
        rect
    } else {
        UiRect::new(
            rect.min_x + clean.offset[0] - pad,
            rect.min_y + clean.offset[1] - pad,
            rect.max_x + clean.offset[0] + pad,
            rect.max_y + clean.offset[1] + pad,
        )
    };
    let host_center = Vec2::new(
        (rect.min_x + rect.max_x) * 0.5,
        (rect.min_y + rect.max_y) * 0.5,
    );
    push_paint_quad(
        PaintQuadEmitSpec {
            draw_rect,
            host_center,
            grad_rect: rect,
            xform,
            uniform,
            texture_index: WHITE_TEXTURE_INDEX,
            scissor,
        },
        ctx,
    );
    ctx.out_plan.report.shadow_draw_count += 1;
}

/// Emits an analytical multi-stop `Linear`, `Radial`, or `Conic` rounded gradient quad.
pub(crate) fn emit_gradient_quad_item(
    spec: GradientQuadSpec<'_>,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let w = spec.rect.width();
    let h = spec.rect.height();
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    let base_uniform_idx = ensure_active_color_uniform(ctx);
    let Some(pass_uniform) = ctx
        .out_plan
        .uniforms
        .get(base_uniform_idx as usize)
        .copied()
    else {
        return;
    };
    let mut uniform = paint_uniform_from_pass(&pass_uniform, 0.0);
    uniform.mode_params[1] = spec.corner_radius.max(0.0);
    uniform.mode_params[2] = spec.border_width.max(0.0);
    uniform.box_params = [w * 0.5, h * 0.5, 0.0, 0.0];
    uniform.border_color = [
        spec.border_color[0],
        spec.border_color[1],
        spec.border_color[2],
        (spec.border_color[3] * layer_alpha).clamp(0.0, 1.0),
    ];
    pack_gradient_fields(spec.gradient, w / h.max(1e-4), &mut uniform);
    for stop in &mut uniform.stop_colors {
        stop[3] = (stop[3] * layer_alpha).clamp(0.0, 1.0);
    }
    let host_center = Vec2::new(
        (spec.rect.min_x + spec.rect.max_x) * 0.5,
        (spec.rect.min_y + spec.rect.max_y) * 0.5,
    );
    push_paint_quad(
        PaintQuadEmitSpec {
            draw_rect: spec.rect,
            host_center,
            grad_rect: spec.rect,
            xform,
            uniform,
            texture_index: WHITE_TEXTURE_INDEX,
            scissor,
        },
        ctx,
    );
    ctx.out_plan.report.gradient_draw_count += 1;
}

/// Emits a shaped text run colored by an analytical multi-stop [`UiGradient`].
pub(crate) fn emit_gradient_text_item(
    run: &ResolvedUiTextRun,
    gradient: &UiGradient,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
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
    if !ctx.scratch.glyphs.is_empty() {
        let glyphs = std::mem::take(&mut ctx.scratch.glyphs);
        emit_gradient_glyphs(&glyphs, run.bounds, gradient, xform, scissor, ctx);
        ctx.scratch.glyphs = glyphs;
    }
    let icons = std::mem::take(&mut ctx.scratch.icons);
    if !icons.is_empty() {
        let uniform_index = ensure_active_color_uniform(ctx);
        for icon in &icons {
            push_inline_icon_quad(icon, uniform_index, xform, scissor, ctx);
        }
    }
    ctx.scratch.icons = icons;
}

fn emit_gradient_glyphs(
    glyphs: &[UiGlyphQuad],
    bounds: UiRect,
    gradient: &UiGradient,
    xform: Affine2,
    scissor: Option<[u32; 4]>,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    flush_pass_slice(ctx);
    let base_uniform_idx = ensure_active_color_uniform(ctx);
    let Some(pass_uniform) = ctx
        .out_plan
        .uniforms
        .get(base_uniform_idx as usize)
        .copied()
    else {
        return;
    };
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    let mut uniform = paint_uniform_from_pass(&pass_uniform, 3.0);
    pack_gradient_fields(gradient, bw / bh, &mut uniform);
    let uniform_index = ctx.out_plan.paint_uniforms.len() as u32;
    ctx.out_plan.paint_uniforms.push(uniform);
    let dst_stencil_ref =
        (!ctx.scratch.stencil_stack.is_empty()).then_some(ctx.scratch.stencil_stack.len() as u32);
    for glyph in glyphs {
        let left = glyph.bounds[0];
        let top = glyph.bounds[1];
        let right = left + glyph.bounds[2];
        let bottom = top + glyph.bounds[3];
        let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let uvs = [
            [glyph.uv_rect[0], glyph.uv_rect[1]],
            [glyph.uv_rect[2], glyph.uv_rect[1]],
            [glyph.uv_rect[2], glyph.uv_rect[3]],
            [glyph.uv_rect[0], glyph.uv_rect[3]],
        ];
        let base_vertex = ctx.out_plan.paint_vertices.len() as u32;
        let index_start = ctx.out_plan.paint_indices.len() as u32;
        let outline_color = if glyph.mode_flag[0] < -1.5 || glyph.mode_flag[0] > 0.5 {
            glyph.color
        } else {
            glyph.outline_color
        };
        for idx in 0..4 {
            let wp = xform.transform_point2(Vec2::new(corners[idx][0], corners[idx][1]));
            let gu = (corners[idx][0] - bounds.min_x) / bw;
            let gv = (corners[idx][1] - bounds.min_y) / bh;
            ctx.out_plan.paint_vertices.push(PaintVertex {
                pos: [wp.x, wp.y],
                uv: uvs[idx],
                local_pos: [0.0, 0.0],
                grad_uv: [gu, gv],
                glyph_meta: [glyph.mode_flag[0], glyph.mode_flag[1], glyph.color[3], 0.0],
                outline_color,
                sdf_params: glyph.sdf_params,
            });
        }
        ctx.out_plan.paint_indices.extend_from_slice(&[
            base_vertex,
            base_vertex + 1,
            base_vertex + 2,
            base_vertex,
            base_vertex + 2,
            base_vertex + 3,
        ]);
        append_paint_draw(
            UiPaintDraw {
                target_layer_id: ctx.active_layer_id,
                depth_test: ctx.depth_test,
                dst_stencil_ref,
                texture_index: glyph.texture_slot,
                uniform_index,
                scissor_rect: scissor,
                index_start,
                index_count: 6,
            },
            ctx.out_plan,
        );
        ctx.out_plan.report.glyph_count += 1;
    }
    ctx.out_plan.report.gradient_draw_count += 1;
}

/// Tessellates a [`UiVectorCanvas`] on CPU and appends flat triangles to the main vertex buffer.
pub(crate) fn emit_vector_canvas_item(
    bounds: UiRect,
    vector: &UiVectorCanvas,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let mesh = tessellate_vector_canvas(vector);
    if mesh.triangles.is_empty() {
        return;
    }
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    let uniform_index = ensure_active_color_uniform(ctx);
    let origin_x = bounds.min_x;
    let origin_y = bounds.min_y;
    for tri in &mesh.triangles {
        let alpha = (tri.color[3] * layer_alpha).clamp(0.0, 1.0);
        if alpha <= 0.0005 {
            continue;
        }
        let positions = [
            [
                origin_x + tri.positions[0][0],
                origin_y + tri.positions[0][1],
            ],
            [
                origin_x + tri.positions[1][0],
                origin_y + tri.positions[1][1],
            ],
            [
                origin_x + tri.positions[2][0],
                origin_y + tri.positions[2][1],
            ],
        ];
        let color = [tri.color[0], tri.color[1], tri.color[2], alpha];
        push_flat_triangle_verts(positions, color, uniform_index, xform, scissor, ctx);
        ctx.out_plan.report.vector_triangle_count += 1;
    }
}

/// Opens an isolated pooled surface for a [`UiShaderEffect`] subtree (`PushShaderEffect`).
pub(crate) fn push_shader_effect_frame(
    bounds: UiRect,
    effect: UiShaderEffect,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let (xform, parent_alpha) = current_layer_xform_alpha(ctx);
    if !ctx.quality_profile.filter_stack_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
        ctx.scratch.layer_stack.push(LayerFrameState {
            xform,
            alpha: parent_alpha,
            isolated_id: None,
            dst_layer_id: ctx.active_layer_id,
            composite_alpha: 1.0,
            blend_mode: *b"norm",
            filter: Default::default(),
            dst_scissor: None,
            dst_stencil_ref: None,
            soft_mask: None,
            shader_effect: None,
        });
        return;
    }
    let enclosing_target = ctx.active_layer_id;
    let dst_scissor = active_scissor_for_composite(ctx);
    let dst_stencil_ref =
        (!ctx.scratch.stencil_stack.is_empty()).then_some(ctx.scratch.stencil_stack.len() as u32);
    flush_pass_slice(ctx);
    let new_id = ctx.out_plan.isolated_layer_count;
    ctx.out_plan.isolated_layer_count += 1;
    ctx.out_plan.report.isolated_layer_count = ctx.out_plan.isolated_layer_count;
    ctx.active_layer_id = Some(new_id);
    ctx.next_clear_on_load = true;
    ctx.active_slice_uses_stencil = !ctx.scratch.stencil_stack.is_empty();
    ctx.active_backdrop_capture = None;
    ctx.scratch.opaque_rects_since_capture.clear();

    let aabb = transformed_aabb(xform, bounds);
    let [ox, oy] = ctx.viewport_origin;
    let world_bounds = UiRect::new(aabb[0] + ox, aabb[1] + oy, aabb[2] + ox, aabb[3] + oy);
    ctx.scratch.layer_stack.push(LayerFrameState {
        xform,
        alpha: 1.0,
        isolated_id: Some(new_id),
        dst_layer_id: enclosing_target,
        composite_alpha: parent_alpha,
        blend_mode: *b"norm",
        filter: Default::default(),
        dst_scissor,
        dst_stencil_ref,
        soft_mask: None,
        shader_effect: Some((world_bounds, effect.sanitized())),
    });
}

/// Pops a [`UiShaderEffect`] scope only when the top frame matches `PushShaderEffect`.
pub(crate) fn pop_shader_effect_frame(ctx: &mut StreamBuildContext<'_, '_>) {
    if ctx.scratch.layer_stack.len() <= 1 {
        return;
    }
    if !ctx
        .scratch
        .layer_stack
        .last()
        .is_some_and(|f| f.shader_effect.is_some())
    {
        return;
    }
    let Some(frame) = ctx.scratch.layer_stack.pop() else {
        return;
    };
    if let (Some(layer_id), Some((bounds, effect))) = (frame.isolated_id, frame.shader_effect) {
        close_shader_effect_layer(layer_id, &frame, bounds, effect, ctx);
    }
}

/// Closes a [`UiShaderEffect`] isolated surface and appends its composite step.
pub(crate) fn close_shader_effect_layer(
    layer_id: usize,
    frame: &LayerFrameState,
    bounds: UiRect,
    effect: UiShaderEffect,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    flush_pass_slice(ctx);
    if any_step_targets_layer(layer_id, ctx.out_plan) {
        let job_idx = ctx.out_plan.shader_effect_jobs.len();
        ctx.out_plan.shader_effect_jobs.push(UiShaderEffectJob {
            source_layer_id: layer_id,
            dst_layer_id: frame.dst_layer_id,
            bounds,
            composite_alpha: frame.composite_alpha,
            effect,
            dst_scissor: frame.dst_scissor,
            dst_stencil_ref: frame.dst_stencil_ref,
        });
        ctx.out_plan.steps.push(UiPlanStep::ShaderEffect(job_idx));
        ctx.out_plan.report.shader_effect_count += 1;
    }
    ctx.active_layer_id = frame.dst_layer_id;
    ctx.next_clear_on_load = false;
    ctx.active_slice_uses_stencil = !ctx.scratch.stencil_stack.is_empty();
    ctx.active_backdrop_capture = None;
    ctx.scratch.opaque_rects_since_capture.clear();
}

/// Checks whether any emitted slice, paint draw, composite, or shader effect rendered into `layer_id`.
pub(crate) fn any_step_targets_layer(layer_id: usize, plan: &UiPassPlan) -> bool {
    plan.slices
        .iter()
        .any(|s| s.target_layer_id == Some(layer_id))
        || plan
            .paint_draws
            .iter()
            .any(|d| d.target_layer_id == Some(layer_id))
        || plan
            .composite_jobs
            .iter()
            .any(|j| j.dst_layer_id == Some(layer_id))
        || plan
            .shader_effect_jobs
            .iter()
            .any(|j| j.dst_layer_id == Some(layer_id))
}

fn push_paint_quad(spec: PaintQuadEmitSpec, ctx: &mut StreamBuildContext<'_, '_>) {
    flush_pass_slice(ctx);
    let uniform_index = ctx.out_plan.paint_uniforms.len() as u32;
    ctx.out_plan.paint_uniforms.push(spec.uniform);
    let corners = [
        [spec.draw_rect.min_x, spec.draw_rect.min_y],
        [spec.draw_rect.max_x, spec.draw_rect.min_y],
        [spec.draw_rect.max_x, spec.draw_rect.max_y],
        [spec.draw_rect.min_x, spec.draw_rect.max_y],
    ];
    let gw = spec.grad_rect.width().max(1e-4);
    let gh = spec.grad_rect.height().max(1e-4);
    let base_vertex = ctx.out_plan.paint_vertices.len() as u32;
    let index_start = ctx.out_plan.paint_indices.len() as u32;
    for corner in corners {
        let wp = spec.xform.transform_point2(Vec2::new(corner[0], corner[1]));
        let local = [
            corner[0] - spec.host_center.x,
            corner[1] - spec.host_center.y,
        ];
        let gu = (corner[0] - spec.grad_rect.min_x) / gw;
        let gv = (corner[1] - spec.grad_rect.min_y) / gh;
        ctx.out_plan.paint_vertices.push(PaintVertex {
            pos: [wp.x, wp.y],
            uv: [gu, gv],
            local_pos: local,
            grad_uv: [gu, gv],
            glyph_meta: [0.0; 4],
            outline_color: [0.0; 4],
            sdf_params: [0.0; 4],
        });
    }
    ctx.out_plan.paint_indices.extend_from_slice(&[
        base_vertex,
        base_vertex + 1,
        base_vertex + 2,
        base_vertex,
        base_vertex + 2,
        base_vertex + 3,
    ]);
    let dst_stencil_ref =
        (!ctx.scratch.stencil_stack.is_empty()).then_some(ctx.scratch.stencil_stack.len() as u32);
    append_paint_draw(
        UiPaintDraw {
            target_layer_id: ctx.active_layer_id,
            depth_test: ctx.depth_test,
            dst_stencil_ref,
            texture_index: spec.texture_index,
            uniform_index,
            scissor_rect: spec.scissor,
            index_start,
            index_count: 6,
        },
        ctx.out_plan,
    );
}

fn append_paint_draw(draw: UiPaintDraw, plan: &mut UiPassPlan) {
    let cur_len = plan.paint_draws.len();
    if let Some(UiPlanStep::PaintBatch { end, .. }) = plan.steps.last()
        && *end == cur_len
        && let Some(last_draw) = plan.paint_draws.last_mut()
        && last_draw.target_layer_id == draw.target_layer_id
        && last_draw.depth_test == draw.depth_test
        && last_draw.dst_stencil_ref == draw.dst_stencil_ref
        && last_draw.texture_index == draw.texture_index
        && last_draw.uniform_index == draw.uniform_index
        && last_draw.scissor_rect == draw.scissor_rect
        && last_draw.index_start.saturating_add(last_draw.index_count) == draw.index_start
    {
        last_draw.index_count = last_draw.index_count.saturating_add(draw.index_count);
        return;
    }
    let draw_idx = plan.paint_draws.len();
    plan.paint_draws.push(draw);
    if let Some(UiPlanStep::PaintBatch { start, end }) = plan.steps.last_mut()
        && *end == draw_idx
        && let Some(prev) = plan.paint_draws.get(*start)
        && prev.target_layer_id == draw.target_layer_id
        && prev.depth_test == draw.depth_test
        && prev.dst_stencil_ref.is_some() == draw.dst_stencil_ref.is_some()
    {
        *end = draw_idx + 1;
        return;
    }
    plan.steps.push(UiPlanStep::PaintBatch {
        start: draw_idx,
        end: draw_idx + 1,
    });
}
