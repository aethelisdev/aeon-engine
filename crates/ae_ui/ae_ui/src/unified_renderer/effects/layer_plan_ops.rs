// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated-layer state management, filter folding, backdrop grading, and affine transform
//! helpers used by [`crate::unified_renderer::pass_splitter`] and [`crate::unified_renderer::mask_layer_planner`].

use ae_plugin_api::{UiFilterOp, UiRect, UiRenderTransform, UiShaderEffect};
use glam::{Affine2, Mat2, Vec2};

use crate::unified_renderer::backdrop_blur::UiBackdropCapturePlan;
use crate::unified_renderer::layer_composite::{
    UiCompositeSource, UiLayerCompositeJob, UiLayerDropShadow, UiLayerFilterState,
};
use crate::unified_renderer::mask_layer_planner::{
    active_scissor_for_composite, active_scissor_or_culled, flush_pass_slice,
};
use crate::unified_renderer::mask_stack::SoftAlphaMaskSpec;
use crate::unified_renderer::pass_plan::UiPlanStep;
use crate::unified_renderer::pass_splitter::StreamBuildContext;
use crate::unified_renderer::texture_registry::WHITE_TEXTURE_INDEX;

#[derive(Debug, Clone)]
pub(crate) struct LayerFrameState {
    pub xform: Affine2,
    pub alpha: f32,
    pub isolated_id: Option<usize>,
    pub dst_layer_id: Option<usize>,
    pub composite_alpha: f32,
    pub blend_mode: [u8; 4],
    pub filter: UiLayerFilterState,
    pub dst_scissor: Option<[u32; 4]>,
    pub dst_stencil_ref: Option<u32>,
    pub soft_mask: Option<SoftAlphaMaskSpec>,
    pub shader_effect: Option<(UiRect, UiShaderEffect)>,
}

#[derive(Debug, Clone, Copy)]
struct PendingBackdropAdjust {
    rect: UiRect,
    blur_radius: f32,
    brightness: f32,
    contrast: f32,
    saturate: f32,
}

impl Default for LayerFrameState {
    fn default() -> Self {
        Self {
            xform: Affine2::IDENTITY,
            alpha: 1.0,
            isolated_id: None,
            dst_layer_id: None,
            composite_alpha: 1.0,
            blend_mode: *b"norm",
            filter: UiLayerFilterState::default(),
            dst_scissor: None,
            dst_stencil_ref: None,
            soft_mask: None,
            shader_effect: None,
        }
    }
}

pub(crate) struct LayerPushSpec<'a> {
    pub transform: &'a UiRenderTransform,
    pub opacity: f32,
    pub bounds: UiRect,
    pub isolated: bool,
    pub filters: &'a [UiFilterOp],
    pub blend_mode: [u8; 4],
}

pub(crate) fn push_layer_frame(spec: LayerPushSpec<'_>, ctx: &mut StreamBuildContext<'_, '_>) {
    let LayerPushSpec {
        transform,
        opacity,
        bounds,
        isolated,
        filters,
        blend_mode,
    } = spec;
    let parent = ctx.scratch.layer_stack.last().cloned().unwrap_or_default();
    let safe_alpha = sanitize_finite(opacity, 1.0).clamp(0.0, 1.0);
    let xform = parent.xform * affine_from_render_transform(transform, bounds);
    let combined_alpha = parent.alpha * safe_alpha;

    let mut backdrop_adjust: Option<PendingBackdropAdjust> = None;
    let mut filter = UiLayerFilterState::default();
    let mut has_raw_filter = false;

    for &op in filters {
        match op {
            UiFilterOp::BackdropFilter {
                blur_radius,
                brightness,
                contrast,
                saturate,
            } => {
                let r = sanitize_finite(blur_radius, 0.0).max(0.0);
                let br = sanitize_finite(brightness, 1.0).max(0.0);
                let co = sanitize_finite(contrast, 1.0).max(0.0);
                let sa = sanitize_finite(saturate, 1.0).max(0.0);
                if (br - 1.0).abs() > 1e-4 || (co - 1.0).abs() > 1e-4 || (sa - 1.0).abs() > 1e-4 {
                    backdrop_adjust = Some(PendingBackdropAdjust {
                        rect: bounds,
                        blur_radius: r,
                        brightness: br,
                        contrast: co,
                        saturate: sa,
                    });
                } else if r > 0.0 {
                    trigger_backdrop_filter_with(bounds, 0.0, r, xform, combined_alpha, ctx);
                }
            }
            UiFilterOp::Blur(r) => {
                has_raw_filter = true;
                if ctx.quality_profile.filter_stack_enabled {
                    filter.blur_radius = filter.blur_radius.max(sanitize_finite(r, 0.0).max(0.0));
                }
            }
            UiFilterOp::Brightness(v) => {
                has_raw_filter = true;
                if ctx.quality_profile.filter_stack_enabled {
                    filter.brightness *= sanitize_finite(v, 1.0).max(0.0);
                }
            }
            UiFilterOp::Contrast(v) => {
                has_raw_filter = true;
                if ctx.quality_profile.filter_stack_enabled {
                    filter.contrast *= sanitize_finite(v, 1.0).max(0.0);
                }
            }
            UiFilterOp::Saturate(v) => {
                has_raw_filter = true;
                if ctx.quality_profile.filter_stack_enabled {
                    filter.saturate *= sanitize_finite(v, 1.0).max(0.0);
                }
            }
            UiFilterOp::DropShadow {
                offset,
                blur_radius,
                color,
            } => {
                has_raw_filter = true;
                if ctx.quality_profile.filter_stack_enabled
                    && ctx.quality_profile.box_shadows_enabled
                {
                    filter.drop_shadow = Some(UiLayerDropShadow {
                        offset: [
                            sanitize_finite(offset[0], 0.0),
                            sanitize_finite(offset[1], 0.0),
                        ],
                        blur_radius: sanitize_finite(blur_radius, 0.0).max(0.0),
                        color: [
                            sanitize_finite(color[0], 0.0).clamp(0.0, 1.0),
                            sanitize_finite(color[1], 0.0).clamp(0.0, 1.0),
                            sanitize_finite(color[2], 0.0).clamp(0.0, 1.0),
                            sanitize_finite(color[3], 0.0).clamp(0.0, 1.0),
                        ],
                    });
                } else {
                    ctx.out_plan.report.culled_low_tier_filters += 1;
                }
            }
        }
    }

    if let Some(adj) = backdrop_adjust {
        emit_graded_backdrop(adj, xform, parent.alpha * safe_alpha, ctx);
    }
    if has_raw_filter && !ctx.quality_profile.filter_stack_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
    }

    let wants_isolated =
        isolated || filter != UiLayerFilterState::default() || blend_mode != *b"norm";
    if wants_isolated && !ctx.quality_profile.isolated_layers_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
    }

    if wants_isolated && ctx.quality_profile.isolated_layers_enabled {
        let enclosing_target = ctx.active_layer_id;
        let dst_scissor = active_scissor_for_composite(ctx);
        let dst_stencil_ref = (!ctx.scratch.stencil_stack.is_empty())
            .then_some(ctx.scratch.stencil_stack.len() as u32);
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
            composite_alpha: parent.alpha * safe_alpha,
            blend_mode,
            filter,
            dst_scissor,
            dst_stencil_ref,
            soft_mask: None,
            shader_effect: None,
        });
    } else {
        ctx.scratch.layer_stack.push(LayerFrameState {
            xform,
            alpha: parent.alpha * safe_alpha,
            isolated_id: None,
            dst_layer_id: ctx.active_layer_id,
            composite_alpha: 1.0,
            blend_mode: *b"norm",
            filter: UiLayerFilterState::default(),
            dst_scissor: None,
            dst_stencil_ref: None,
            soft_mask: None,
            shader_effect: None,
        });
    }
}

pub(crate) fn pop_layer_frame(ctx: &mut StreamBuildContext<'_, '_>) {
    if ctx.scratch.layer_stack.len() <= 1 {
        return;
    }
    if ctx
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
    if let Some(layer_id) = frame.isolated_id {
        close_isolated_layer(layer_id, &frame, ctx);
    }
}

fn close_isolated_layer(
    layer_id: usize,
    frame: &LayerFrameState,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    flush_pass_slice(ctx);
    let rendered_any_slice =
        crate::unified_renderer::paint_plan_ops::any_step_targets_layer(layer_id, ctx.out_plan);
    if rendered_any_slice {
        let mask_slot = frame.soft_mask.map_or(WHITE_TEXTURE_INDEX, |m| {
            ctx.textures.resolve_index(Some(m.texture_id))
        });
        let job_idx = ctx.out_plan.composite_jobs.len();
        ctx.out_plan.composite_jobs.push(UiLayerCompositeJob {
            source: UiCompositeSource::IsolatedLayer(layer_id),
            dst_layer_id: frame.dst_layer_id,
            composite_alpha: frame.composite_alpha,
            filter: frame.filter,
            dst_scissor: frame.dst_scissor,
            dst_stencil_ref: frame.dst_stencil_ref,
            mask_texture_slot: mask_slot,
            trigger_backdrop_capture: false,
            blend_mode: frame.blend_mode,
            soft_mask: frame.soft_mask,
        });
        ctx.out_plan.steps.push(UiPlanStep::CompositeLayer(job_idx));
        ctx.out_plan.report.layer_composite_count += 1;
    }
    ctx.active_layer_id = frame.dst_layer_id;
    ctx.next_clear_on_load = false;
    ctx.active_slice_uses_stencil = !ctx.scratch.stencil_stack.is_empty();
    ctx.active_backdrop_capture = None;
    ctx.scratch.opaque_rects_since_capture.clear();
}

pub(crate) fn trigger_backdrop_filter(
    rect: UiRect,
    corner_radius: f32,
    blur_radius: f32,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    trigger_backdrop_filter_with(rect, corner_radius, blur_radius, xform, layer_alpha, ctx);
}

fn trigger_backdrop_filter_with(
    rect: UiRect,
    corner_radius: f32,
    blur_radius: f32,
    xform: Affine2,
    layer_alpha: f32,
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
    let capture_id = prepare_backdrop_capture(rect, effective_blur, xform, ctx);
    if rect.width() <= 0.0 || rect.height() <= 0.0 || layer_alpha <= 0.0005 {
        return;
    }
    let scale = ctx.out_plan.scale_factor;
    let logical_extent = [
        (ctx.out_plan.target_size[0] as f32 / scale).max(1.0),
        (ctx.out_plan.target_size[1] as f32 / scale).max(1.0),
    ];
    crate::unified_renderer::pass_splitter::emit_backdrop_quad(
        crate::unified_renderer::pass_splitter::BackdropQuadSpec {
            rect,
            corner_radius,
            layer_alpha,
            logical_extent,
            xform,
            capture_id,
            scissor,
        },
        ctx,
    );
}

fn emit_graded_backdrop(
    adj: PendingBackdropAdjust,
    xform: Affine2,
    layer_alpha: f32,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    if !ctx.quality_profile.filter_stack_enabled {
        ctx.out_plan.report.culled_low_tier_filters += 1;
        return;
    }
    let effective_blur = if ctx.quality_profile.backdrop_blur_enabled && adj.blur_radius > 0.0 {
        ctx.quality_profile.resolve_blur_radius(adj.blur_radius)
    } else {
        if adj.blur_radius > 0.0 && !ctx.quality_profile.backdrop_blur_enabled {
            ctx.out_plan.report.culled_low_tier_blurs += 1;
        }
        0.0
    };
    let capture_id = prepare_backdrop_capture(adj.rect, effective_blur, xform, ctx);
    let trigger_here = ctx.next_trigger_backdrop_capture == Some(capture_id);
    if trigger_here {
        ctx.next_trigger_backdrop_capture = None;
    }
    flush_pass_slice(ctx);
    let rect_aabb = transformed_aabb(xform, adj.rect);
    let Some(mut sc) = crate::unified_renderer::frame_snapshot::local_aabb_to_scissor(
        rect_aabb,
        ctx.viewport_origin,
        ctx.out_plan.scale_factor,
        ctx.out_plan.target_size,
    ) else {
        return;
    };
    if let Some(clip) = active_scissor_or_culled(ctx).ok().flatten() {
        let Some(clipped) =
            crate::unified_renderer::frame_snapshot::intersect_scissor_rects(sc, clip)
        else {
            return;
        };
        sc = clipped;
    }
    let dst_stencil_ref =
        (!ctx.scratch.stencil_stack.is_empty()).then_some(ctx.scratch.stencil_stack.len() as u32);
    let job_idx = ctx.out_plan.composite_jobs.len();
    ctx.out_plan.composite_jobs.push(UiLayerCompositeJob {
        source: UiCompositeSource::BackdropCapture(capture_id),
        dst_layer_id: ctx.active_layer_id,
        composite_alpha: layer_alpha,
        filter: UiLayerFilterState {
            blur_radius: 0.0,
            brightness: adj.brightness,
            contrast: adj.contrast,
            saturate: adj.saturate,
            drop_shadow: None,
        },
        dst_scissor: Some(sc),
        dst_stencil_ref,
        mask_texture_slot: WHITE_TEXTURE_INDEX,
        trigger_backdrop_capture: trigger_here,
        blend_mode: *b"norm",
        soft_mask: None,
    });
    ctx.out_plan.steps.push(UiPlanStep::CompositeLayer(job_idx));
    ctx.out_plan.report.layer_composite_count += 1;
}

fn prepare_backdrop_capture(
    rect: UiRect,
    effective_blur: f32,
    xform: Affine2,
    ctx: &mut StreamBuildContext<'_, '_>,
) -> usize {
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

    if let Some(existing_id) = reusable_cap {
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
        ctx.next_after_backdrop = true;
        ctx.next_backdrop_rect = Some(rect);
        ctx.next_backdrop_blur = effective_blur;
        ctx.next_trigger_backdrop_capture = Some(new_id);
        new_id
    }
}

pub(crate) fn current_layer_xform_alpha(ctx: &StreamBuildContext<'_, '_>) -> (Affine2, f32) {
    ctx.scratch
        .layer_stack
        .last()
        .map_or((Affine2::IDENTITY, 1.0), |l| (l.xform, l.alpha))
}

fn rects_overlap(a: UiRect, b: UiRect) -> bool {
    a.min_x < b.max_x && a.max_x > b.min_x && a.min_y < b.max_y && a.max_y > b.min_y
}

pub(crate) fn affine_from_render_transform(
    transform: &UiRenderTransform,
    bounds: UiRect,
) -> Affine2 {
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

pub(crate) fn transformed_aabb(xform: Affine2, rect: UiRect) -> [f32; 4] {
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

pub(crate) const fn sanitize_finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
