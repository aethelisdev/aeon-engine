// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render-pass encoding helper for a single [`UiPassSlice`] and dynamic destination target
//! selection across main framebuffers and pooled isolated layers.

use crate::unified_renderer::backdrop_blur::UiBackdropBlurHost;
use crate::unified_renderer::gpu_helpers::build_depth_stencil_attachment;
use crate::unified_renderer::layer_composite::LayerCompositeHost;
use crate::unified_renderer::mask_stack::UiStencilBatchOp;
use crate::unified_renderer::paint_effects::{PaintBatchExec, PaintEffectsHost, UiPaintDraw};
use crate::unified_renderer::pass_plan::{UiPassPlan, UiPassSlice};
use crate::unified_renderer::pipeline::{StencilSurface, UiPipelineVariant, UiShaderPipelines};
use crate::unified_renderer::retained_layer::RetainedLayerCache;
use crate::unified_renderer::shader_effect::{
    ShaderEffectExec, ShaderEffectHost, UiShaderEffectJob,
};
use crate::unified_renderer::texture_registry::UiTextureRegistry;

/// Borrowed GPU resources used while encoding a single [`UiPassSlice`].
pub(crate) struct SliceEncodeContext<'a> {
    pub pipelines: &'a UiShaderPipelines,
    pub textures: &'a UiTextureRegistry,
    pub backdrop_blur: &'a UiBackdropBlurHost,
    pub stencil_surface: Option<&'a StencilSurface>,
    pub vertex_buffer: &'a wgpu::Buffer,
    pub index_buffer: &'a wgpu::Buffer,
    pub uniform_bind_group: &'a wgpu::BindGroup,
    pub uniform_stride: u32,
    pub bindless_bg: Option<&'a wgpu::BindGroup>,
    pub bindless_uniform_indices: &'a [u32],
    pub plan: &'a UiPassPlan,
}

/// Target surface attachment parameters for a single [`UiPassSlice`].
pub(crate) struct SliceExecTarget<'a> {
    pub dst_view: &'a wgpu::TextureView,
    pub color_load: wgpu::LoadOp<wgpu::Color>,
    pub color_format: wgpu::TextureFormat,
    pub depth_view: Option<&'a wgpu::TextureView>,
    pub clear_stencil: bool,
    pub full_extent: [u32; 2],
}

#[derive(Default)]
struct BatchBindCache {
    variant: Option<UiPipelineVariant>,
    bindless_active: Option<bool>,
    stencil_ref: Option<u32>,
    uniform_idx: Option<u32>,
    scissor: Option<[u32; 4]>,
    binding: Option<(Option<usize>, u32)>,
}

/// Resolves destination view and first-use clear color for a retained layer, pooled layer, or main target.
pub(crate) fn resolve_step_target<'a>(
    layer_id: Option<usize>,
    layer_composite: &'a LayerCompositeHost,
    retained_cache: &'a RetainedLayerCache,
    layer_cleared: &mut [bool],
    main_view: &'a wgpu::TextureView,
    main_clear: Option<wgpu::Color>,
    main_cleared: &mut bool,
) -> Option<(&'a wgpu::TextureView, Option<wgpu::Color>)> {
    match layer_id {
        Some(id) => {
            let first = !layer_cleared.get(id).copied().unwrap_or(true);
            if let Some(flag) = layer_cleared.get_mut(id) {
                *flag = true;
            }
            retained_cache
                .view_for_layer(id)
                .or_else(|| layer_composite.layer_view(id))
                .map(|v| (v, first.then_some(wgpu::Color::TRANSPARENT)))
        }
        None => {
            let clear = if !*main_cleared {
                *main_cleared = true;
                main_clear
            } else {
                None
            };
            Some((main_view, clear))
        }
    }
}

/// Encodes all draw batches belonging to `slice` into a single `wgpu::RenderPass`.
pub(crate) fn encode_single_slice(
    encoder: &mut wgpu::CommandEncoder,
    ctx: &SliceEncodeContext<'_>,
    exec: SliceExecTarget<'_>,
    slice: &UiPassSlice,
) {
    let use_stencil = slice.uses_stencil && ctx.stencil_surface.is_some();
    let use_depth = !use_stencil && slice.depth_test && exec.depth_view.is_some();
    let depth_stencil_attachment = build_depth_stencil_attachment(
        use_stencil,
        exec.clear_stencil,
        ctx.stencil_surface.map(|s| &s.view),
        use_depth,
        exec.depth_view,
    );
    let label = if slice.after_backdrop_filter {
        "ae_ui_unified_post_backdrop_pass"
    } else if slice.target_layer_id.is_some() {
        "ae_ui_unified_isolated_layer_pass"
    } else {
        "ae_ui_unified_pass"
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: exec.dst_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: exec.color_load,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_vertex_buffer(0, ctx.vertex_buffer.slice(..));
    pass.set_index_buffer(ctx.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

    let mut cache = BatchBindCache::default();
    for local_offset in 0..slice.batch_range.len() {
        encode_slice_batch(
            &mut pass,
            ctx,
            &exec,
            slice.batch_range.start + local_offset,
            use_stencil,
            use_depth,
            &mut cache,
        );
    }
}

fn encode_slice_batch<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    ctx: &'a SliceEncodeContext<'a>,
    exec: &SliceExecTarget<'_>,
    batch_idx: usize,
    use_stencil: bool,
    use_depth: bool,
    cache: &mut BatchBindCache,
) {
    let batch = &ctx.plan.batches[batch_idx];
    let (variant, needed_ref) = select_batch_variant(batch.stencil_op, use_stencil, use_depth);
    let use_bindless = batch.backdrop_capture_id.is_none()
        && ctx.bindless_bg.is_some()
        && ctx
            .pipelines
            .get_bindless_variant(exec.color_format, variant)
            .is_some();
    let pipe_cache_key = (variant, use_bindless);
    if cache.variant != Some(pipe_cache_key.0) || cache.bindless_active != Some(pipe_cache_key.1) {
        let pipeline = if use_bindless {
            ctx.pipelines
                .get_bindless_variant(exec.color_format, variant)
        } else {
            ctx.pipelines.get_variant(exec.color_format, variant)
        };
        let Some(pipeline) = pipeline else {
            return;
        };
        pass.set_pipeline(pipeline);
        cache.variant = Some(variant);
        cache.bindless_active = Some(use_bindless);
    }
    if let Some(ref_val) = needed_ref
        && cache.stencil_ref != Some(ref_val)
    {
        pass.set_stencil_reference(ref_val);
        cache.stencil_ref = Some(ref_val);
    }
    let uniform_idx = if use_bindless {
        ctx.bindless_uniform_indices
            .get(batch_idx)
            .copied()
            .unwrap_or(batch.uniform_index)
    } else {
        batch.uniform_index
    };
    if cache.uniform_idx != Some(uniform_idx) {
        let dyn_offset = uniform_idx.saturating_mul(ctx.uniform_stride);
        pass.set_bind_group(0, ctx.uniform_bind_group, &[dyn_offset]);
        cache.uniform_idx = Some(uniform_idx);
    }
    let scissor = batch
        .scissor_rect
        .unwrap_or([0, 0, exec.full_extent[0], exec.full_extent[1]]);
    if cache.scissor != Some(scissor) {
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        cache.scissor = Some(scissor);
    }
    let bind_key = if use_bindless {
        (None, u32::MAX)
    } else {
        (batch.backdrop_capture_id, batch.texture_index)
    };
    if cache.binding != Some(bind_key) {
        let bg = if use_bindless && let Some(bl_bg) = ctx.bindless_bg {
            bl_bg
        } else {
            match batch.backdrop_capture_id {
                Some(cap_id) => ctx
                    .backdrop_blur
                    .capture_bind_group(cap_id)
                    .unwrap_or_else(|| ctx.textures.bind_group(batch.texture_index)),
                None => ctx.textures.bind_group(batch.texture_index),
            }
        };
        pass.set_bind_group(1, bg, &[]);
        cache.binding = Some(bind_key);
    }
    let end = batch.index_start.saturating_add(batch.index_count);
    pass.draw_indexed(batch.index_start..end, 0, 0..1);
}

const fn select_batch_variant(
    op: UiStencilBatchOp,
    use_stencil: bool,
    use_depth: bool,
) -> (UiPipelineVariant, Option<u32>) {
    if use_stencil {
        match op {
            UiStencilBatchOp::Push { ref_before, .. } => {
                (UiPipelineVariant::OverlayStencilPush, Some(ref_before))
            }
            UiStencilBatchOp::Pop { ref_after, .. } => {
                (UiPipelineVariant::OverlayStencilPop, Some(ref_after))
            }
            UiStencilBatchOp::Draw { reference: 0 } | UiStencilBatchOp::None => {
                (UiPipelineVariant::OverlayStencilDrawUnmasked, Some(0))
            }
            UiStencilBatchOp::Draw { reference } => {
                (UiPipelineVariant::OverlayStencilDraw, Some(reference))
            }
        }
    } else if use_depth {
        (UiPipelineVariant::WorldDepth, None)
    } else {
        (UiPipelineVariant::Overlay, None)
    }
}

/// Shared framebuffer and layer targets passed to step encoding helpers.
pub(crate) struct StepEncodeEnv<'a> {
    pub(crate) color_format: wgpu::TextureFormat,
    pub(crate) target_size: [u32; 2],
    pub(crate) main_view: &'a wgpu::TextureView,
    pub(crate) main_clear: Option<wgpu::Color>,
    pub(crate) depth_view: Option<&'a wgpu::TextureView>,
    pub(crate) stencil_view: Option<&'a wgpu::TextureView>,
    pub(crate) layer_composite: &'a LayerCompositeHost,
    pub(crate) retained_cache: &'a RetainedLayerCache,
    pub(crate) textures: &'a UiTextureRegistry,
    pub(crate) paint_effects: &'a PaintEffectsHost,
    pub(crate) shader_effect: &'a ShaderEffectHost,
    pub(crate) layer_cleared: &'a mut [bool],
    pub(crate) main_cleared: &'a mut bool,
}

/// Encodes one contiguous analytical gradient/shadow/glow `PaintBatch` step.
pub(crate) fn encode_paint_batch_on_env(
    encoder: &mut wgpu::CommandEncoder,
    draws: &[UiPaintDraw],
    env: &mut StepEncodeEnv<'_>,
) {
    let Some(first) = draws.first() else {
        return;
    };
    let Some((dst_view, dst_clear)) = resolve_step_target(
        first.target_layer_id,
        env.layer_composite,
        env.retained_cache,
        env.layer_cleared,
        env.main_view,
        env.main_clear,
        env.main_cleared,
    ) else {
        return;
    };
    let color_load = dst_clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
    let resolve_bg = |tex_idx: u32| env.textures.bind_group(tex_idx);
    env.paint_effects.execute_batch(
        encoder,
        &PaintBatchExec {
            color_format: env.color_format,
            dst_view,
            color_load,
            depth_view: env.depth_view,
            stencil_view: env.stencil_view,
            full_extent: env.target_size,
            draws,
            resolve_texture_bg: &resolve_bg,
        },
    );
}

/// Encodes one parametric isolated `ShaderEffect` post-processing step.
pub(crate) fn encode_shader_effect_on_env(
    encoder: &mut wgpu::CommandEncoder,
    job_index: usize,
    job: &UiShaderEffectJob,
    env: &mut StepEncodeEnv<'_>,
) {
    let Some(src_bg) = env
        .retained_cache
        .bind_group_for_layer(job.source_layer_id)
        .or_else(|| env.layer_composite.layer_bind_group(job.source_layer_id))
    else {
        return;
    };
    let Some((dst_view, dst_clear)) = resolve_step_target(
        job.dst_layer_id,
        env.layer_composite,
        env.retained_cache,
        env.layer_cleared,
        env.main_view,
        env.main_clear,
        env.main_cleared,
    ) else {
        return;
    };
    env.shader_effect.execute_job(
        encoder,
        &ShaderEffectExec {
            color_format: env.color_format,
            job_index,
            job,
            src_bg,
            dst_view,
            dst_clear,
            stencil_view: env.stencil_view,
        },
    );
}

/// Encodes a single layer composite job (including optional pre-backdrop capture).
pub(crate) fn encode_composite_step_on_env(
    encoder: &mut wgpu::CommandEncoder,
    backdrop_blur: &UiBackdropBlurHost,
    color_texture: Option<&wgpu::Texture>,
    downsample_iters: u32,
    job_idx: usize,
    job: &crate::unified_renderer::layer_composite::UiLayerCompositeJob,
    env: &mut StepEncodeEnv<'_>,
) {
    if let crate::unified_renderer::layer_composite::UiCompositeSource::BackdropCapture(cap_id) =
        job.source
        && job.trigger_backdrop_capture
    {
        if job.dst_layer_id.is_none()
            && !*env.main_cleared
            && let Some(clear) = env.main_clear
        {
            *env.main_cleared = true;
            clear_target_only(encoder, env.main_view, clear, "ae_ui_pre_backdrop_clear");
        }
        let args = BackdropCaptureArgs {
            color_texture,
            color_format: env.color_format,
            layer_id: job.dst_layer_id,
            cap_id,
            downsample_iters,
        };
        encode_backdrop_capture_helper(encoder, backdrop_blur, env.layer_composite, args);
    }
    let Some((dst_view, dst_clear)) = resolve_step_target(
        job.dst_layer_id,
        env.layer_composite,
        env.retained_cache,
        env.layer_cleared,
        env.main_view,
        env.main_clear,
        env.main_cleared,
    ) else {
        return;
    };
    let override_src_bg = match job.source {
        crate::unified_renderer::layer_composite::UiCompositeSource::IsolatedLayer(id) => {
            env.retained_cache.bind_group_for_layer(id)
        }
        crate::unified_renderer::layer_composite::UiCompositeSource::BackdropCapture(_) => None,
    };
    env.layer_composite.execute_job(
        encoder,
        job_idx,
        &crate::unified_renderer::layer_composite::LayerCompositeExec {
            color_format: env.color_format,
            job,
            dst_view,
            dst_clear,
            backdrop_blur,
            mask_bg: env.textures.bind_group(job.mask_texture_slot),
            stencil_view: env.stencil_view,
            override_src_bg,
        },
    );
}

/// Parameters for encoding shared Dual-Kawase backdrop capture passes.
pub(crate) struct BackdropCaptureArgs<'a> {
    pub(crate) color_texture: Option<&'a wgpu::Texture>,
    pub(crate) color_format: wgpu::TextureFormat,
    pub(crate) layer_id: Option<usize>,
    pub(crate) cap_id: usize,
    pub(crate) downsample_iters: u32,
}

/// Encodes shared Dual-Kawase backdrop capture passes for an active layer or main color texture.
pub(crate) fn encode_backdrop_capture_helper(
    encoder: &mut wgpu::CommandEncoder,
    backdrop_blur: &UiBackdropBlurHost,
    layer_composite: &LayerCompositeHost,
    args: BackdropCaptureArgs<'_>,
) {
    let src_tex = args
        .layer_id
        .and_then(|id| layer_composite.layer_texture(id))
        .or(args.color_texture);
    if let Some(src_tex) = src_tex {
        backdrop_blur.encode_capture_passes(
            encoder,
            src_tex,
            args.color_format,
            args.cap_id,
            args.downsample_iters,
        );
    }
}

/// Clears a render-pass color attachment without drawing geometry.
pub(crate) fn clear_target_only(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    clear: wgpu::Color,
    label: &str,
) {
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}
