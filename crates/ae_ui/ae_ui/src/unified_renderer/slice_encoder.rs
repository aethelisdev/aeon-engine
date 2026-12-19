// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render-pass encoding helper for a single [`UiPassSlice`] and dynamic destination target
//! selection across main framebuffers and pooled isolated layers.

use super::backdrop_blur::UiBackdropBlurHost;
use super::layer_composite::LayerCompositeHost;
use super::mask_stack::UiStencilBatchOp;
use super::pass_plan::{UiPassPlan, UiPassSlice};
use super::pipeline::{StencilSurface, UiPipelineVariant, UiShaderPipelines};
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

/// Resolves destination view and first-use clear color for either a pooled layer or main target.
pub(super) fn resolve_step_target<'a>(
    layer_id: Option<usize>,
    layer_composite: &'a LayerCompositeHost,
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
            layer_composite
                .layer_view(id)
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

    let depth_stencil_attachment = if use_stencil {
        ctx.stencil_surface
            .map(|s| wgpu::RenderPassDepthStencilAttachment {
                view: &s.view,
                depth_ops: Some(wgpu::Operations {
                    load: if exec.clear_stencil {
                        wgpu::LoadOp::Clear(1.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: if exec.clear_stencil {
                        wgpu::LoadOp::Clear(0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
            })
    } else if use_depth {
        exec.depth_view
            .map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            })
    } else {
        None
    };

    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(if slice.after_backdrop_filter {
            "ae_ui_unified_post_backdrop_pass"
        } else if slice.target_layer_id.is_some() {
            "ae_ui_unified_isolated_layer_pass"
        } else {
            "ae_ui_unified_pass"
        }),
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

    let mut active_variant: Option<UiPipelineVariant> = None;
    let mut active_stencil_ref: u32 = u32::MAX;
    let mut active_uniform: u32 = u32::MAX;
    let mut active_scissor = [u32::MAX; 4];
    let mut active_binding: (Option<usize>, u32) = (None, u32::MAX);

    for batch in &ctx.plan.batches[slice.batch_range.clone()] {
        let (variant, needed_ref) = if use_stencil {
            match batch.stencil_op {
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
        };

        if active_variant != Some(variant) {
            let Some(pipeline) = ctx.pipelines.get_variant(exec.color_format, variant) else {
                continue;
            };
            pass.set_pipeline(pipeline);
            active_variant = Some(variant);
        }
        if let Some(ref_val) = needed_ref
            && active_stencil_ref != ref_val
        {
            pass.set_stencil_reference(ref_val);
            active_stencil_ref = ref_val;
        }
        if active_uniform != batch.uniform_index {
            let dyn_offset = batch.uniform_index.saturating_mul(ctx.uniform_stride);
            pass.set_bind_group(0, ctx.uniform_bind_group, &[dyn_offset]);
            active_uniform = batch.uniform_index;
        }
        let scissor =
            batch
                .scissor_rect
                .unwrap_or([0, 0, exec.full_extent[0], exec.full_extent[1]]);
        if scissor != active_scissor {
            pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
            active_scissor = scissor;
        }
        let bind_key = (batch.backdrop_capture_id, batch.texture_index);
        if bind_key != active_binding {
            let bg = match batch.backdrop_capture_id {
                Some(cap_id) => ctx
                    .backdrop_blur
                    .capture_bind_group(cap_id)
                    .unwrap_or_else(|| ctx.textures.bind_group(batch.texture_index)),
                None => ctx.textures.bind_group(batch.texture_index),
            };
            pass.set_bind_group(1, bg, &[]);
            active_binding = bind_key;
        }
        let end = batch.index_start.saturating_add(batch.index_count);
        pass.draw_indexed(batch.index_start..end, 0, 0..1);
    }
}
