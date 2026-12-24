// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Mask-stack, hardware-stencil quad, scissor intersection, and dynamic uniform planners used by
//! [`crate::unified_renderer::pass_splitter`] and [`crate::unified_renderer::layer_plan_ops`].

use ae_plugin_api::{UiMaskShape, UiRect};
use ae_ui_reactive::ResolvedUiClipRect;
use glam::{Affine2, Vec2};

use crate::unified_renderer::frame_snapshot::{intersect_scissor_rects, local_aabb_to_scissor};
use crate::unified_renderer::layer_composite::UiLayerFilterState;
use crate::unified_renderer::layer_plan_ops::{
    LayerFrameState, current_layer_xform_alpha, pop_layer_frame, sanitize_finite, transformed_aabb,
};
use crate::unified_renderer::mask_stack::{
    ClipFrameAction, MAX_NESTED_SDF_MASKS, ScissorClipState, SdfMaskSlot, StencilMaskFrame,
    UiStencilBatchOp, build_color_pass_uniforms, build_soft_alpha_spec,
    build_stencil_mask_uniforms, compute_local_mask_inverse, matrix_has_rotation_or_skew,
    sdf_kind_code,
};
use crate::unified_renderer::pass_plan::{UiDrawBatch, UiPassSlice, UiPlanStep, UiVertex};
use crate::unified_renderer::pass_splitter::StreamBuildContext;

pub(crate) fn push_clip_mask(clip: ResolvedUiClipRect, ctx: &mut StreamBuildContext<'_, '_>) {
    let scissor_state = compute_next_scissor(clip.rect, ctx);
    if matches!(scissor_state, ScissorClipState::Empty) {
        ctx.scratch
            .clip_stack
            .push((ScissorClipState::Empty, ClipFrameAction::ScissorOnly));
        return;
    }
    let xform = ctx
        .scratch
        .layer_stack
        .last()
        .map_or(Affine2::IDENTITY, |l| l.xform);

    match clip.shape {
        UiMaskShape::AlphaTexture {
            threshold: None, ..
        } => push_soft_alpha_mask(clip, xform, scissor_state, ctx),
        UiMaskShape::AlphaTexture {
            texture_id,
            threshold: Some(thresh),
            inverted,
            ..
        } => push_hard_alpha_stencil(
            clip.rect,
            xform,
            texture_id,
            thresh,
            inverted,
            scissor_state,
            ctx,
        ),
        UiMaskShape::Rect if !matrix_has_rotation_or_skew(xform.matrix2) => {
            ctx.scratch
                .clip_stack
                .push((scissor_state, ClipFrameAction::ScissorOnly));
        }
        UiMaskShape::Rect | UiMaskShape::RoundedRect | UiMaskShape::Circle => {
            push_geometric_mask(clip, xform, scissor_state, ctx);
        }
    }
}

pub(crate) fn pop_clip_mask(ctx: &mut StreamBuildContext<'_, '_>) {
    let Some((_, action)) = ctx.scratch.clip_stack.pop() else {
        return;
    };
    match action {
        ClipFrameAction::ScissorOnly => {}
        ClipFrameAction::SdfAnalytical => {
            let _ = ctx.scratch.sdf_masks.pop();
            ctx.cached_color_uniform = None;
        }
        ClipFrameAction::Stencil => {
            if let Some(frame) = ctx.scratch.stencil_stack.pop() {
                emit_stencil_quad_batch(
                    frame.rect,
                    frame.xform,
                    frame.texture_id,
                    frame.uniform,
                    frame.scissor,
                    UiStencilBatchOp::Pop {
                        ref_after: frame.ref_after,
                        ref_before: frame.ref_before,
                    },
                    ctx,
                );
            }
            ctx.active_slice_uses_stencil = true;
        }
        ClipFrameAction::SoftLayer { synthetic_layer } => {
            if synthetic_layer {
                pop_layer_frame(ctx);
            }
        }
    }
}

fn push_soft_alpha_mask(
    clip: ResolvedUiClipRect,
    xform: Affine2,
    scissor_state: ScissorClipState,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let Some(spec) = build_soft_alpha_spec(clip, xform) else {
        ctx.scratch
            .clip_stack
            .push((ScissorClipState::Empty, ClipFrameAction::ScissorOnly));
        return;
    };
    if let Some(top) = ctx.scratch.layer_stack.last_mut()
        && top.isolated_id.is_some()
        && top.soft_mask.is_none()
    {
        top.soft_mask = Some(spec);
        ctx.scratch.clip_stack.push((
            scissor_state,
            ClipFrameAction::SoftLayer {
                synthetic_layer: false,
            },
        ));
        return;
    }
    if !ctx.quality_profile.isolated_layers_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
        ctx.scratch
            .clip_stack
            .push((scissor_state, ClipFrameAction::ScissorOnly));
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

    ctx.scratch.layer_stack.push(LayerFrameState {
        xform,
        alpha: 1.0,
        isolated_id: Some(new_id),
        dst_layer_id: enclosing_target,
        composite_alpha: 1.0,
        blend_mode: *b"norm",
        filter: UiLayerFilterState::default(),
        dst_scissor,
        dst_stencil_ref,
        soft_mask: Some(spec),
        shader_effect: None,
    });
    ctx.scratch.clip_stack.push((
        scissor_state,
        ClipFrameAction::SoftLayer {
            synthetic_layer: true,
        },
    ));
}

fn push_hard_alpha_stencil(
    rect: UiRect,
    xform: Affine2,
    texture_id: u64,
    thresh: f32,
    inverted: bool,
    scissor_state: ScissorClipState,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    if ctx.depth_test {
        ctx.scratch
            .clip_stack
            .push((scissor_state, ClipFrameAction::ScissorOnly));
        return;
    }
    let scissor = match scissor_state {
        ScissorClipState::Active(r) => Some(r),
        _ => None,
    };
    let uniform = build_stencil_mask_uniforms(
        ctx.view_proj_cols,
        None,
        Some((sanitize_finite(thresh, 0.5).clamp(0.0, 1.0), inverted)),
    );
    push_stencil_frame_common(
        rect,
        xform,
        Some(texture_id),
        uniform,
        scissor,
        scissor_state,
        ctx,
    );
}

fn push_geometric_mask(
    clip: ResolvedUiClipRect,
    xform: Affine2,
    scissor_state: ScissorClipState,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let Some((inv_xform, half_ext)) = compute_local_mask_inverse(clip.rect, xform) else {
        ctx.scratch
            .clip_stack
            .push((ScissorClipState::Empty, ClipFrameAction::ScissorOnly));
        return;
    };
    let kind_f32 = sdf_kind_code(clip.shape).unwrap_or(0.0);
    let slot = SdfMaskSlot {
        inv_xform,
        half_ext,
        corner_radius: sanitize_finite(clip.corner_radius, 0.0).max(0.0),
        kind_f32,
    };

    if ctx.scratch.sdf_masks.len() < MAX_NESTED_SDF_MASKS {
        ctx.scratch.sdf_masks.push(slot);
        ctx.cached_color_uniform = None;
        ctx.scratch
            .clip_stack
            .push((scissor_state, ClipFrameAction::SdfAnalytical));
        return;
    }
    if ctx.depth_test {
        ctx.scratch
            .clip_stack
            .push((scissor_state, ClipFrameAction::ScissorOnly));
        return;
    }

    ctx.out_plan.report.stencil_mask_overflows += 1;
    let scissor = match scissor_state {
        ScissorClipState::Active(r) => Some(r),
        _ => None,
    };
    let uniform = build_stencil_mask_uniforms(ctx.view_proj_cols, Some(slot), None);
    push_stencil_frame_common(clip.rect, xform, None, uniform, scissor, scissor_state, ctx);
}

fn push_stencil_frame_common(
    rect: UiRect,
    xform: Affine2,
    texture_id: Option<u64>,
    uniform: crate::unified_renderer::pipeline::UiPassUniforms,
    scissor: Option<[u32; 4]>,
    scissor_state: ScissorClipState,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    if !ctx.active_slice_uses_stencil && ctx.out_plan.batches.len() > ctx.active_slice_start {
        flush_pass_slice(ctx);
    }
    ctx.active_slice_uses_stencil = true;
    let ref_before = ctx.scratch.stencil_stack.len() as u32;
    let ref_after = ref_before.saturating_add(1).min(255);
    let frame = StencilMaskFrame {
        rect,
        xform,
        texture_id,
        uniform,
        scissor,
        ref_before,
        ref_after,
    };
    emit_stencil_quad_batch(
        frame.rect,
        frame.xform,
        frame.texture_id,
        frame.uniform,
        frame.scissor,
        UiStencilBatchOp::Push {
            ref_before,
            ref_after,
        },
        ctx,
    );
    ctx.scratch.stencil_stack.push(frame);
    ctx.scratch
        .clip_stack
        .push((scissor_state, ClipFrameAction::Stencil));
}

fn emit_stencil_quad_batch(
    rect: UiRect,
    xform: Affine2,
    texture_id: Option<u64>,
    uniform: crate::unified_renderer::pipeline::UiPassUniforms,
    scissor: Option<[u32; 4]>,
    stencil_op: UiStencilBatchOp,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let uniform_index = ctx.out_plan.uniforms.len() as u32;
    ctx.out_plan.uniforms.push(uniform);
    ctx.cached_color_uniform = None;

    let left = rect.min_x;
    let top = rect.min_y;
    let right = rect.max_x;
    let bottom = rect.max_y;
    let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let base_vertex = ctx.out_plan.vertices.len() as u32;
    let index_start = ctx.out_plan.indices.len() as u32;
    for idx in 0..4 {
        let p = xform.transform_point2(Vec2::new(corners[idx][0], corners[idx][1]));
        ctx.out_plan.vertices.push(UiVertex {
            pos: [p.x, p.y],
            uv: uvs[idx],
            rect_local: [0.0, 0.0],
            rect_half_ext: [0.0, 0.0],
            color: [1.0; 4],
            border_color: [0.0; 4],
            sdf_params: [0.0; 4],
        });
    }
    ctx.out_plan.indices.extend_from_slice(&[
        base_vertex,
        base_vertex + 1,
        base_vertex + 2,
        base_vertex,
        base_vertex + 2,
        base_vertex + 3,
    ]);
    let texture_index = ctx.textures.resolve_index(texture_id);
    ctx.out_plan.batches.push(UiDrawBatch {
        canvas_index: ctx.canvas_index,
        texture_index,
        uniform_index,
        stencil_op,
        backdrop_capture_id: None,
        scissor_rect: scissor,
        index_start,
        index_count: 6,
    });
}

pub(crate) fn ensure_active_color_uniform(ctx: &mut StreamBuildContext<'_, '_>) -> u32 {
    if let Some((idx, cached_count)) = ctx.cached_color_uniform
        && cached_count == ctx.scratch.sdf_masks.len()
    {
        return idx;
    }
    let idx = ctx.out_plan.uniforms.len() as u32;
    let uniform = build_color_pass_uniforms(
        ctx.view_proj_cols,
        &ctx.scratch.sdf_masks,
        ctx.hdr,
        ctx.accessibility,
    );
    ctx.out_plan.uniforms.push(uniform);
    ctx.cached_color_uniform = Some((idx, ctx.scratch.sdf_masks.len()));
    idx
}

pub(crate) fn active_stencil_draw_op(ctx: &StreamBuildContext<'_, '_>) -> UiStencilBatchOp {
    if !ctx.active_slice_uses_stencil && ctx.scratch.stencil_stack.is_empty() {
        UiStencilBatchOp::None
    } else {
        UiStencilBatchOp::Draw {
            reference: ctx.scratch.stencil_stack.len() as u32,
        }
    }
}

pub(crate) fn flush_pass_slice(ctx: &mut StreamBuildContext<'_, '_>) {
    let raw_end = ctx.out_plan.batches.len();
    if raw_end > ctx.active_slice_start {
        crate::unified_renderer::parallel_paint::coalesce_draw_batches_into(
            &ctx.out_plan.batches[ctx.active_slice_start..raw_end],
            &mut ctx.scratch.coalesce_buf,
        );
        ctx.out_plan.batches.truncate(ctx.active_slice_start);
        ctx.out_plan
            .batches
            .extend_from_slice(&ctx.scratch.coalesce_buf);
        let end = ctx.out_plan.batches.len();
        let slice_uses_stencil = ctx.active_slice_uses_stencil
            || ctx.out_plan.batches[ctx.active_slice_start..end]
                .iter()
                .any(|b| !matches!(b.stencil_op, UiStencilBatchOp::None));
        let slice_idx = ctx.out_plan.slices.len();
        ctx.out_plan.slices.push(UiPassSlice {
            canvas_index: ctx.canvas_index,
            view_proj_cols: ctx.view_proj_cols,
            depth_test: ctx.depth_test,
            target_layer_id: ctx.active_layer_id,
            uses_stencil: slice_uses_stencil,
            clear_on_load: ctx.next_clear_on_load,
            after_backdrop_filter: ctx.next_after_backdrop,
            backdrop_rect: ctx.next_backdrop_rect,
            backdrop_blur_radius: ctx.next_backdrop_blur,
            trigger_backdrop_capture: ctx.next_trigger_backdrop_capture,
            batch_range: ctx.active_slice_start..end,
        });
        ctx.out_plan.steps.push(UiPlanStep::DrawSlice(slice_idx));
        ctx.active_slice_start = end;
        ctx.next_clear_on_load = false;
        ctx.next_after_backdrop = false;
        ctx.next_trigger_backdrop_capture = None;
        ctx.active_slice_uses_stencil = !ctx.scratch.stencil_stack.is_empty();
    }
}

pub(crate) fn active_scissor_or_culled(
    ctx: &mut StreamBuildContext<'_, '_>,
) -> Result<Option<[u32; 4]>, ()> {
    if !ctx.use_scissor {
        return Ok(None);
    }
    let resolved = match ctx.scratch.clip_stack.last().map(|(s, _)| *s) {
        Some(ScissorClipState::Empty) => None,
        Some(ScissorClipState::Active(rect)) => Some(rect),
        Some(ScissorClipState::Unbounded) | None => ctx.canvas_screen_scissor.or(Some([
            0,
            0,
            ctx.out_plan.target_size[0],
            ctx.out_plan.target_size[1],
        ])),
    };
    match resolved {
        Some([_, _, w, h]) if w > 0 && h > 0 => Ok(resolved),
        _ => {
            ctx.out_plan.report.culled_empty_clip_items += 1;
            Err(())
        }
    }
}

pub(crate) fn active_scissor_for_composite(ctx: &StreamBuildContext<'_, '_>) -> Option<[u32; 4]> {
    if !ctx.use_scissor {
        return None;
    }
    match ctx.scratch.clip_stack.last().map(|(s, _)| *s) {
        Some(ScissorClipState::Active(rect)) => Some(rect),
        Some(ScissorClipState::Empty) => Some([0, 0, 0, 0]),
        Some(ScissorClipState::Unbounded) | None => ctx.canvas_screen_scissor,
    }
}

fn compute_next_scissor(rect: UiRect, ctx: &StreamBuildContext<'_, '_>) -> ScissorClipState {
    if !ctx.use_scissor {
        return ScissorClipState::Unbounded;
    }
    let parent_clip = ctx.scratch.clip_stack.last().map(|(s, _)| *s);
    if matches!(parent_clip, Some(ScissorClipState::Empty)) {
        return ScissorClipState::Empty;
    }
    let (xform, _) = current_layer_xform_alpha(ctx);
    let local_aabb = transformed_aabb(xform, rect);
    let Some(next_sc) = local_aabb_to_scissor(
        local_aabb,
        ctx.viewport_origin,
        ctx.out_plan.scale_factor,
        ctx.out_plan.target_size,
    ) else {
        return ScissorClipState::Empty;
    };
    let parent_rect = match parent_clip {
        Some(ScissorClipState::Active(rect)) => rect,
        _ => ctx.canvas_screen_scissor.unwrap_or([
            0,
            0,
            ctx.out_plan.target_size[0],
            ctx.out_plan.target_size[1],
        ]),
    };
    match intersect_scissor_rects(next_sc, parent_rect) {
        Some(rect) => ScissorClipState::Active(rect),
        None => ScissorClipState::Empty,
    }
}
