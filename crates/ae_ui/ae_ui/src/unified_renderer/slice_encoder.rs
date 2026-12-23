// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render-pass encoding helper for a single [`UiPassSlice`] and dynamic destination target
//! selection across main framebuffers and pooled isolated layers.

use super::backdrop_blur::UiBackdropBlurHost;
use super::gpu_helpers::build_depth_stencil_attachment;
use super::layer_composite::LayerCompositeHost;
use super::mask_stack::UiStencilBatchOp;
use super::pass_plan::{UiDrawBatch, UiPassPlan, UiPassSlice};
use super::pipeline::{StencilSurface, UiPipelineVariant, UiShaderPipelines};
use super::retained_layer::RetainedLayerCache;
use super::texture_registry::UiTextureRegistry;

/// Borrowed GPU resources used while encoding a single [`UiPassSlice`].
pub(super) struct SliceEncodeContext<'a> {
    pub pipelines: &'a UiShaderPipelines,
    pub textures: &'a UiTextureRegistry,
    pub backdrop_blur: &'a UiBackdropBlurHost,
    pub stencil_surface: Option<&'a StencilSurface>,
    pub vertex_buffer: &'a wgpu::Buffer,
    pub index_buffer: &'a wgpu::Buffer,
    pub uniform_bind_group: &'a wgpu::BindGroup,
    pub uniform_stride: u32,
    pub plan: &'a UiPassPlan,
}

/// Target surface attachment parameters for a single [`UiPassSlice`].
pub(super) struct SliceExecTarget<'a> {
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
    stencil_ref: Option<u32>,
    uniform_idx: Option<u32>,
    scissor: Option<[u32; 4]>,
    binding: Option<(Option<usize>, u32)>,
}

/// Resolves destination view and first-use clear color for a retained layer, pooled layer, or main target.
pub(super) fn resolve_step_target<'a>(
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
pub(super) fn encode_single_slice(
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
    for batch in &ctx.plan.batches[slice.batch_range.clone()] {
        encode_slice_batch(
            &mut pass,
            ctx,
            &exec,
            batch,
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
    batch: &UiDrawBatch,
    use_stencil: bool,
    use_depth: bool,
    cache: &mut BatchBindCache,
) {
    let (variant, needed_ref) = select_batch_variant(batch.stencil_op, use_stencil, use_depth);
    if cache.variant != Some(variant) {
        let Some(pipeline) = ctx.pipelines.get_variant(exec.color_format, variant) else {
            return;
        };
        pass.set_pipeline(pipeline);
        cache.variant = Some(variant);
    }
    if let Some(ref_val) = needed_ref
        && cache.stencil_ref != Some(ref_val)
    {
        pass.set_stencil_reference(ref_val);
        cache.stencil_ref = Some(ref_val);
    }
    if cache.uniform_idx != Some(batch.uniform_index) {
        let dyn_offset = batch.uniform_index.saturating_mul(ctx.uniform_stride);
        pass.set_bind_group(0, ctx.uniform_bind_group, &[dyn_offset]);
        cache.uniform_idx = Some(batch.uniform_index);
    }
    let scissor = batch
        .scissor_rect
        .unwrap_or([0, 0, exec.full_extent[0], exec.full_extent[1]]);
    if cache.scissor != Some(scissor) {
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        cache.scissor = Some(scissor);
    }
    let bind_key = (batch.backdrop_capture_id, batch.texture_index);
    if cache.binding != Some(bind_key) {
        let bg = match batch.backdrop_capture_id {
            Some(cap_id) => ctx
                .backdrop_blur
                .capture_bind_group(cap_id)
                .unwrap_or_else(|| ctx.textures.bind_group(batch.texture_index)),
            None => ctx.textures.bind_group(batch.texture_index),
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
