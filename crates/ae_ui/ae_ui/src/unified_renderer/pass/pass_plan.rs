// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU vertex format, render-pass slices, draw batches, and pre-submission pass-split validator.
//!
//! Defines the retained GPU frame geometry buffers ([`UiPassPlan`]), per-slice metadata preserving
//! `LoadOp::Load` across canvas and `BackdropFilter` splits, telemetry counters, and invariants.

use std::ops::Range;

use crate::unified_renderer::backdrop_blur::UiBackdropCapturePlan;
use crate::unified_renderer::layer_composite::{UiCompositeSource, UiLayerCompositeJob};
use crate::unified_renderer::mask_stack::UiStencilBatchOp;
use crate::unified_renderer::paint_effects::{PaintVertex, UiPaintDraw, UiPaintUniforms};
use crate::unified_renderer::pipeline::UiPassUniforms;
use crate::unified_renderer::retained_layer::UiRetainedLayerPlan;
use crate::unified_renderer::shader_effect::UiShaderEffectJob;
use ae_plugin_api::UiRect;
use bytemuck::{Pod, Zeroable};

/// Interleaved per-vertex GPU attributes consumed by `unified_renderer/shader.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    /// Canvas-space or screen-logical position `[x, y]`.
    pub pos: [f32; 2],
    /// Normalized texture UV coordinates `[u, v]`.
    pub uv: [f32; 2],
    /// Position relative to the quad center in local unrotated space for SDF distance evaluation.
    pub rect_local: [f32; 2],
    /// Half-extents `[width * 0.5, height * 0.5]` when rendering an SDF rounded quad; `[0, 0]` disables SDF.
    pub rect_half_ext: [f32; 2],
    /// Straight RGBA fill or glyph modulation tint.
    pub color: [f32; 4],
    /// Straight RGBA border stroke color.
    pub border_color: [f32; 4],
    /// Additional SDF parameters `[corner_radius, border_width, 0.0, 0.0]`.
    pub sdf_params: [f32; 4],
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x2,
    3 => Float32x2,
    4 => Float32x4,
    5 => Float32x4,
    6 => Float32x4
];

impl UiVertex {
    /// Vertex buffer layout descriptor matching `VertexIn` inside `shader.wgsl`.
    pub const BUFFER_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &VERTEX_ATTRS,
    };
}

/// Contiguous indexed draw call sharing texture binding, uniform masks, stencil role, and scissor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiDrawBatch {
    /// Index of the owning canvas packet inside [`crate::unified_renderer::frame_snapshot::UiFrameSnapshot`].
    pub canvas_index: usize,
    /// Dense slot index inside [`crate::unified_renderer::texture_registry::UiTextureRegistry`].
    pub texture_index: u32,
    /// Index into [`UiPassPlan::uniforms`] selecting active projection + up to 4 SDF masks.
    pub uniform_index: u32,
    /// Hardware stencil mode executed for this batch.
    pub stencil_op: UiStencilBatchOp,
    /// Optional shared downsampled blur capture slot overriding `texture_index` when binding `@group(1)`.
    pub backdrop_capture_id: Option<usize>,
    /// Physical framebuffer scissor rectangle `[x, y, width, height]`, or `None` for 3D world canvases.
    pub scissor_rect: Option<[u32; 4]>,
    /// Starting offset in [`UiPassPlan::indices`].
    pub index_start: u32,
    /// Number of indices emitted by this batch.
    pub index_count: u32,
}

/// Ordered execution step scheduled by [`crate::unified_renderer::pass_splitter::build_pass_plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPlanStep {
    /// Execute render pass slice [`UiPassPlan::slices`]`[index]`.
    DrawSlice(usize),
    /// Execute intermediate blur/filter/mask composition [`UiPassPlan::composite_jobs`]`[index]`.
    CompositeLayer(usize),
    /// Execute analytical gradient/shadow/glow draws [`UiPassPlan::paint_draws`]`[start..end]`.
    PaintBatch {
        /// Starting index inside [`UiPassPlan::paint_draws`].
        start: usize,
        /// Exclusive ending index inside [`UiPassPlan::paint_draws`].
        end: usize,
    },
    /// Execute parametric shader effect pass [`UiPassPlan::shader_effect_jobs`]`[index]`.
    ShaderEffect(usize),
}

/// Single `wgpu::RenderPass` slice delimited by canvas boundaries, isolated layers, or `BackdropFilter` splits.
#[derive(Debug, Clone, PartialEq)]
pub struct UiPassSlice {
    /// Owning canvas index whose view-projection matrix binds to `@group(0)`.
    pub canvas_index: usize,
    /// Column-major 4x4 projection/world matrix uploaded for this pass slice.
    pub view_proj_cols: [[f32; 4]; 4],
    /// Enables hardware depth comparison (`LessEqual`, write disabled) for occluded world-space UI.
    pub depth_test: bool,
    /// When `Some(id)`, targets pooled isolated RGBA surface `id`; `None` targets main framebuffer.
    pub target_layer_id: Option<usize>,
    /// `true` when any batch inside this slice binds a `Depth24PlusStencil8` stencil pipeline.
    pub uses_stencil: bool,
    /// Whether the pass begins with `LoadOp::Clear`; subsequent main slices strictly use `LoadOp::Load`.
    pub clear_on_load: bool,
    /// True when this slice opens immediately after a `BackdropFilter` pass-split boundary.
    pub after_backdrop_filter: bool,
    /// Optional logical bounds of the triggering `BackdropFilter` element.
    pub backdrop_rect: Option<UiRect>,
    /// Blur radius requested by the triggering `BackdropFilter` node.
    pub backdrop_blur_radius: f32,
    /// Shared Dual-Kawase capture slot to populate via `copy_texture_to_texture` + blur BEFORE opening this slice.
    pub trigger_backdrop_capture: Option<usize>,
    /// Range of [`UiDrawBatch`] indices executed within this render pass.
    pub batch_range: Range<usize>,
}

/// Telemetry counters summarizing frame batching, geometry emission, and pass splitting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiRenderReport {
    /// Total solid/textured/SDF quads emitted across all canvases.
    pub quad_count: usize,
    /// Total arbitrary triangles emitted across all canvases.
    pub triangle_count: usize,
    /// Total text runs processed across all canvases.
    pub text_run_count: usize,
    /// Total shaped glyph quads emitted into the unified vertex stream.
    pub glyph_count: usize,
    /// Total `[icon:...]` inline icon quads emitted along text baselines.
    pub inline_icon_count: usize,
    /// Total GPU indexed draw batches produced after merging compatible runs.
    pub batch_count: usize,
    /// Total render pass slices scheduled across canvases and backdrop boundaries.
    pub pass_slice_count: usize,
    /// Number of `BackdropFilter` pass-split boundaries encountered.
    pub backdrop_split_count: usize,
    /// Number of unique downsampled backdrop blur captures executed on GPU.
    pub backdrop_capture_count: usize,
    /// Number of `BackdropFilter` panels that reused an already-captured shared blur surface.
    pub shared_backdrop_reuses: usize,
    /// Total Dual-Kawase downsample + upsample GPU passes executed across all captures.
    pub backdrop_kawase_passes: usize,
    /// Number of `BackdropFilter` items culled under `UiQualityTier::Low` fallback.
    pub culled_low_tier_blurs: usize,
    /// Number of filter-stack or isolated-layer operations culled under `UiQualityTier::Low`.
    pub culled_low_tier_filters: usize,
    /// Number of batches utilizing analytical `MAX_NESTED_SDF_MASKS = 4` fragment masks.
    pub analytical_sdf_mask_batches: usize,
    /// Number of nested masks or hard alpha textures that spilled to hardware `stencil_ref`.
    pub stencil_mask_overflows: usize,
    /// Number of pooled offscreen isolated layers allocated for the frame.
    pub isolated_layer_count: usize,
    /// Number of deferred layer compositing passes executed.
    pub layer_composite_count: usize,
    /// Number of items skipped cleanly due to degenerate/zero-area scissor intersections.
    pub culled_empty_clip_items: usize,
    /// Number of analytical `Linear`/`Radial`/`Conic` gradient draw items (panels + text runs).
    pub gradient_draw_count: usize,
    /// Number of analytical SDF outer shadow, glow, and inner inset shadow draws.
    pub shadow_draw_count: usize,
    /// Number of CPU-tessellated triangles emitted by `UiVectorCanvas` shapes and SVG paths.
    pub vector_triangle_count: usize,
    /// Number of isolated `UiShaderEffect` post-process passes scheduled.
    pub shader_effect_count: usize,
    /// Number of `UiRetainedLayer` scopes served from cached offscreen surfaces.
    pub retained_cache_hits: usize,
    /// Number of `UiRetainedLayer` scopes re-rasterized into offscreen cache surfaces.
    pub retained_cache_misses: usize,
}

/// Reusable planned GPU frame containing vertices, indices, uniforms, slices, and composite jobs.
#[derive(Debug, Clone, Default)]
pub struct UiPassPlan {
    /// Unified interleaved vertex stream for all UI canvases in this frame.
    pub vertices: Vec<UiVertex>,
    /// Unified `u32` triangle list index buffer.
    pub indices: Vec<u32>,
    /// Dynamic-offset uniform snapshots uploaded sequentially to GPU `@group(0)`.
    pub uniforms: Vec<UiPassUniforms>,
    /// Merged draw batches ordered strictly in painter Z-order.
    pub batches: Vec<UiDrawBatch>,
    /// Ordered render pass slices preserving `LoadOp::Load` continuity across splits.
    pub slices: Vec<UiPassSlice>,
    /// Ordered deferred isolated-layer / soft-mask / filter composite jobs.
    pub composite_jobs: Vec<UiLayerCompositeJob>,
    /// Analytical gradient/shadow/glow vertex stream consumed by `PaintEffectsHost`.
    pub paint_vertices: Vec<PaintVertex>,
    /// Analytical gradient/shadow/glow triangle list index buffer.
    pub paint_indices: Vec<u32>,
    /// Dynamic-offset uniform snapshots consumed by `paint_effects.wgsl`.
    pub paint_uniforms: Vec<UiPaintUniforms>,
    /// Ordered analytical gradient/shadow/glow draw commands.
    pub paint_draws: Vec<UiPaintDraw>,
    /// Ordered parametric GPU shader effect jobs.
    pub shader_effect_jobs: Vec<UiShaderEffectJob>,
    /// Retained offscreen layer plans evaluated against `RetainedLayerCache`.
    pub retained_layers: Vec<UiRetainedLayerPlan>,
    /// Interleaved frame execution schedule of render slices and layer composites.
    pub steps: Vec<UiPlanStep>,
    /// Number of pooled isolated offscreen surfaces referenced by slices and composite jobs.
    pub isolated_layer_count: usize,
    /// Shared Dual-Kawase backdrop blur captures triggered during this frame.
    pub backdrop_captures: Vec<UiBackdropCapturePlan>,
    /// Target physical surface extent `[width, height]` used for scissor clamping.
    pub target_size: [u32; 2],
    /// DPI scale factor mapping logical coordinates to physical pixels.
    pub scale_factor: f32,
    /// Registered texture slot count against which batches are validated.
    pub texture_slot_count: usize,
    /// Quantitative summary metrics for frame profiling and assertions.
    pub report: UiRenderReport,
}

impl UiPassPlan {
    /// Clears slice/batch/geometry vectors while retaining allocated heap capacity across frames.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.uniforms.clear();
        self.batches.clear();
        self.slices.clear();
        self.composite_jobs.clear();
        self.paint_vertices.clear();
        self.paint_indices.clear();
        self.paint_uniforms.clear();
        self.paint_draws.clear();
        self.shader_effect_jobs.clear();
        self.retained_layers.clear();
        self.steps.clear();
        self.isolated_layer_count = 0;
        self.backdrop_captures.clear();
        self.report = UiRenderReport::default();
    }
}

/// Validation failure detected by [`PassSplitValidator`] prior to GPU pass encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassSplitError {
    /// Framebuffer dimensions contain zero width or height.
    NonPositiveTargetSize([u32; 2]),
    /// A pass slice references batch indices beyond `plan.batches.len()`.
    SliceBatchRangeOutOfBounds {
        /// Offending slice index.
        slice_index: usize,
        /// Slice start index.
        start: usize,
        /// Slice end index.
        end: usize,
        /// Actual total batch count.
        batch_len: usize,
    },
    /// A subsequent pass slice attempted `LoadOp::Clear` instead of `LoadOp::Load`.
    SplitSliceRequestsClear {
        /// Offending slice index.
        slice_index: usize,
    },
    /// A batch contains a zero-area scissor rectangle `[x, y, w, h]`.
    EmptyScissorRect {
        /// Offending batch index.
        batch_index: usize,
        /// Invalid scissor rectangle.
        scissor: [u32; 4],
    },
    /// A batch scissor rectangle extends past the physical render target bounds.
    ScissorOutOfBounds {
        /// Offending batch index.
        batch_index: usize,
        /// Out-of-bounds scissor rectangle.
        scissor: [u32; 4],
        /// Render target dimensions `[width, height]`.
        target_size: [u32; 2],
    },
    /// A batch references an unregistered texture slot index.
    TextureSlotOutOfBounds {
        /// Offending batch index.
        batch_index: usize,
        /// Requested slot index.
        texture_index: u32,
        /// Available slot count.
        slot_count: usize,
    },
    /// A batch index span exceeds `plan.indices.len()`.
    IndexRangeOutOfBounds {
        /// Offending batch index.
        batch_index: usize,
        /// Requested end offset.
        end: usize,
        /// Available index buffer length.
        indices_len: usize,
    },
    /// A batch or slice references an unregistered `backdrop_capture_id`.
    BackdropCaptureOutOfBounds {
        /// Requested capture index.
        capture_index: usize,
        /// Number of allocated captures in `plan.backdrop_captures`.
        capture_len: usize,
    },
    /// A batch references a uniform snapshot beyond `plan.uniforms.len()`.
    UniformIndexOutOfBounds {
        /// Offending batch index.
        batch_index: usize,
        /// Requested uniform snapshot index.
        uniform_index: u32,
        /// Available uniform snapshots in `plan.uniforms`.
        uniform_len: usize,
    },
    /// A slice or composite job references an isolated layer slot beyond `plan.isolated_layer_count`.
    IsolatedLayerOutOfBounds {
        /// Requested isolated layer slot index.
        layer_index: usize,
        /// Allocated pooled isolated layer count.
        layer_count: usize,
    },
    /// A [`UiPlanStep`] references a slice or composite job beyond its collection length.
    StepReferenceOutOfBounds {
        /// Offending step index.
        step_index: usize,
    },
    /// Hardware stencil push/pop counts did not return cleanly to `stencil_ref == 0`.
    StencilStackImbalance {
        /// Resulting depth (`!= 0` indicates missing pop or underflowing pop).
        final_depth: i32,
    },
}

/// Contract verifier ensuring every planned pass slice and scissor batch is safe for GPU execution.
#[derive(Debug, Clone, Copy, Default)]
pub struct PassSplitValidator;

impl PassSplitValidator {
    /// Validates structural invariants of [`UiPassPlan`] before GPU encoding begins.
    ///
    /// Rejects invalid target extents, out-of-bounds slice/index/uniform/layer spans,
    /// unbalanced hardware stencil pushes/pops, unregistered texture slots, degenerate or
    /// overflowing scissor rects, and non-`Load` post-split passes on the main surface.
    pub fn validate(plan: &UiPassPlan) -> Result<(), PassSplitError> {
        let [tw, th] = plan.target_size;
        if tw == 0 || th == 0 {
            return Err(PassSplitError::NonPositiveTargetSize(plan.target_size));
        }
        let mut seen_main_slice = false;
        for (slice_index, slice) in plan.slices.iter().enumerate() {
            if slice.batch_range.start > slice.batch_range.end
                || slice.batch_range.end > plan.batches.len()
            {
                return Err(PassSplitError::SliceBatchRangeOutOfBounds {
                    slice_index,
                    start: slice.batch_range.start,
                    end: slice.batch_range.end,
                    batch_len: plan.batches.len(),
                });
            }
            if let Some(layer_id) = slice.target_layer_id
                && layer_id >= plan.isolated_layer_count
            {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: layer_id,
                    layer_count: plan.isolated_layer_count,
                });
            }
            if slice.target_layer_id.is_none() {
                if (seen_main_slice || slice.after_backdrop_filter) && slice.clear_on_load {
                    return Err(PassSplitError::SplitSliceRequestsClear { slice_index });
                }
                seen_main_slice = true;
            }
            if let Some(cap_id) = slice.trigger_backdrop_capture
                && cap_id >= plan.backdrop_captures.len()
            {
                return Err(PassSplitError::BackdropCaptureOutOfBounds {
                    capture_index: cap_id,
                    capture_len: plan.backdrop_captures.len(),
                });
            }
        }
        for job in &plan.composite_jobs {
            match job.source {
                UiCompositeSource::IsolatedLayer(id) if id >= plan.isolated_layer_count => {
                    return Err(PassSplitError::IsolatedLayerOutOfBounds {
                        layer_index: id,
                        layer_count: plan.isolated_layer_count,
                    });
                }
                UiCompositeSource::BackdropCapture(id) if id >= plan.backdrop_captures.len() => {
                    return Err(PassSplitError::BackdropCaptureOutOfBounds {
                        capture_index: id,
                        capture_len: plan.backdrop_captures.len(),
                    });
                }
                _ => {}
            }
            if let Some(dst) = job.dst_layer_id
                && dst >= plan.isolated_layer_count
            {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: dst,
                    layer_count: plan.isolated_layer_count,
                });
            }
        }
        for retained in &plan.retained_layers {
            if retained.layer_id >= plan.isolated_layer_count {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: retained.layer_id,
                    layer_count: plan.isolated_layer_count,
                });
            }
            if retained.render_step_range.start > retained.render_step_range.end
                || retained.render_step_range.end > plan.steps.len()
            {
                return Err(PassSplitError::StepReferenceOutOfBounds {
                    step_index: retained.render_step_range.start,
                });
            }
        }
        for (step_index, step) in plan.steps.iter().enumerate() {
            match *step {
                UiPlanStep::DrawSlice(id) if id >= plan.slices.len() => {
                    return Err(PassSplitError::StepReferenceOutOfBounds { step_index });
                }
                UiPlanStep::CompositeLayer(id) if id >= plan.composite_jobs.len() => {
                    return Err(PassSplitError::StepReferenceOutOfBounds { step_index });
                }
                UiPlanStep::PaintBatch { start, end }
                    if start >= end || end > plan.paint_draws.len() =>
                {
                    return Err(PassSplitError::StepReferenceOutOfBounds { step_index });
                }
                UiPlanStep::ShaderEffect(id) if id >= plan.shader_effect_jobs.len() => {
                    return Err(PassSplitError::StepReferenceOutOfBounds { step_index });
                }
                _ => {}
            }
        }
        for (draw_index, draw) in plan.paint_draws.iter().enumerate() {
            validate_paint_draw(draw_index, draw, plan, tw, th)?;
        }
        for job in &plan.shader_effect_jobs {
            if job.source_layer_id >= plan.isolated_layer_count {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: job.source_layer_id,
                    layer_count: plan.isolated_layer_count,
                });
            }
            if let Some(dst) = job.dst_layer_id
                && dst >= plan.isolated_layer_count
            {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: dst,
                    layer_count: plan.isolated_layer_count,
                });
            }
        }
        for retained in &plan.retained_layers {
            if retained.layer_id >= plan.isolated_layer_count {
                return Err(PassSplitError::IsolatedLayerOutOfBounds {
                    layer_index: retained.layer_id,
                    layer_count: plan.isolated_layer_count,
                });
            }
            if retained.render_step_range.start > retained.render_step_range.end
                || retained.render_step_range.end > plan.steps.len()
            {
                return Err(PassSplitError::StepReferenceOutOfBounds {
                    step_index: retained.render_step_range.start,
                });
            }
        }
        let mut stencil_depth: i32 = 0;
        for (batch_index, batch) in plan.batches.iter().enumerate() {
            validate_batch(batch_index, batch, plan, tw, th)?;
            match batch.stencil_op {
                UiStencilBatchOp::Push { .. } => stencil_depth += 1,
                UiStencilBatchOp::Pop { .. } => {
                    stencil_depth -= 1;
                    if stencil_depth < 0 {
                        return Err(PassSplitError::StencilStackImbalance {
                            final_depth: stencil_depth,
                        });
                    }
                }
                UiStencilBatchOp::None | UiStencilBatchOp::Draw { .. } => {}
            }
        }
        if stencil_depth != 0 {
            return Err(PassSplitError::StencilStackImbalance {
                final_depth: stencil_depth,
            });
        }
        Ok(())
    }
}

fn validate_paint_draw(
    draw_index: usize,
    draw: &crate::unified_renderer::paint_effects::UiPaintDraw,
    plan: &UiPassPlan,
    tw: u32,
    th: u32,
) -> Result<(), PassSplitError> {
    if (draw.uniform_index as usize) >= plan.paint_uniforms.len() {
        return Err(PassSplitError::UniformIndexOutOfBounds {
            batch_index: draw_index,
            uniform_index: draw.uniform_index,
            uniform_len: plan.paint_uniforms.len(),
        });
    }
    if (draw.texture_index as usize) >= plan.texture_slot_count {
        return Err(PassSplitError::TextureSlotOutOfBounds {
            batch_index: draw_index,
            texture_index: draw.texture_index,
            slot_count: plan.texture_slot_count,
        });
    }
    if let Some(layer_id) = draw.target_layer_id
        && layer_id >= plan.isolated_layer_count
    {
        return Err(PassSplitError::IsolatedLayerOutOfBounds {
            layer_index: layer_id,
            layer_count: plan.isolated_layer_count,
        });
    }
    let end = (draw.index_start as usize).saturating_add(draw.index_count as usize);
    if end > plan.paint_indices.len() {
        return Err(PassSplitError::IndexRangeOutOfBounds {
            batch_index: draw_index,
            end,
            indices_len: plan.paint_indices.len(),
        });
    }
    if let Some(scissor) = draw.scissor_rect {
        if scissor[2] == 0 || scissor[3] == 0 {
            return Err(PassSplitError::EmptyScissorRect {
                batch_index: draw_index,
                scissor,
            });
        }
        let right = scissor[0].saturating_add(scissor[2]);
        let bottom = scissor[1].saturating_add(scissor[3]);
        if right > tw || bottom > th {
            return Err(PassSplitError::ScissorOutOfBounds {
                batch_index: draw_index,
                scissor,
                target_size: plan.target_size,
            });
        }
    }
    Ok(())
}

fn validate_batch(
    batch_index: usize,
    batch: &UiDrawBatch,
    plan: &UiPassPlan,
    tw: u32,
    th: u32,
) -> Result<(), PassSplitError> {
    if (batch.uniform_index as usize) >= plan.uniforms.len() {
        return Err(PassSplitError::UniformIndexOutOfBounds {
            batch_index,
            uniform_index: batch.uniform_index,
            uniform_len: plan.uniforms.len(),
        });
    }
    if let Some(cap_id) = batch.backdrop_capture_id
        && cap_id >= plan.backdrop_captures.len()
    {
        return Err(PassSplitError::BackdropCaptureOutOfBounds {
            capture_index: cap_id,
            capture_len: plan.backdrop_captures.len(),
        });
    }
    if (batch.texture_index as usize) >= plan.texture_slot_count {
        return Err(PassSplitError::TextureSlotOutOfBounds {
            batch_index,
            texture_index: batch.texture_index,
            slot_count: plan.texture_slot_count,
        });
    }
    let end = (batch.index_start as usize).saturating_add(batch.index_count as usize);
    if end > plan.indices.len() {
        return Err(PassSplitError::IndexRangeOutOfBounds {
            batch_index,
            end,
            indices_len: plan.indices.len(),
        });
    }
    if let Some(scissor) = batch.scissor_rect {
        if scissor[2] == 0 || scissor[3] == 0 {
            return Err(PassSplitError::EmptyScissorRect {
                batch_index,
                scissor,
            });
        }
        let right = scissor[0].saturating_add(scissor[2]);
        let bottom = scissor[1].saturating_add(scissor[3]);
        if right > tw || bottom > th {
            return Err(PassSplitError::ScissorOutOfBounds {
                batch_index,
                scissor,
                target_size: plan.target_size,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validator_rejects_clear_on_split_and_oob_texture() {
        let mut plan = UiPassPlan {
            target_size: [100, 100],
            texture_slot_count: 2,
            uniforms: vec![UiPassUniforms {
                view_proj: [[0.0; 4]; 4],
                mask_inv_row0: [[0.0; 4]; 4],
                mask_inv_row1: [[0.0; 4]; 4],
                mask_shape: [[0.0; 4]; 4],
                mask_meta: [0.0; 4],
                gamut_row0: [1.0, 0.0, 0.0, 0.0],
                gamut_row1: [0.0, 1.0, 0.0, 0.0],
                gamut_row2: [0.0, 0.0, 1.0, 0.0],
                hdr_params: [1.0, 0.0, 0.0, 0.0],
            }],
            indices: vec![0, 1, 2],
            batches: vec![UiDrawBatch {
                canvas_index: 0,
                texture_index: 5,
                uniform_index: 0,
                stencil_op: UiStencilBatchOp::None,
                backdrop_capture_id: None,
                scissor_rect: Some([0, 0, 50, 50]),
                index_start: 0,
                index_count: 3,
            }],
            slices: vec![UiPassSlice {
                canvas_index: 0,
                view_proj_cols: [[0.0; 4]; 4],
                depth_test: false,
                target_layer_id: None,
                uses_stencil: false,
                clear_on_load: true,
                after_backdrop_filter: true,
                backdrop_rect: None,
                backdrop_blur_radius: 0.0,
                trigger_backdrop_capture: None,
                batch_range: 0..1,
            }],
            steps: vec![UiPlanStep::DrawSlice(0)],
            ..Default::default()
        };
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::SplitSliceRequestsClear { slice_index: 0 })
        );
        plan.slices[0].clear_on_load = false;
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::TextureSlotOutOfBounds {
                batch_index: 0,
                texture_index: 5,
                slot_count: 2
            })
        );
    }

    #[test]
    fn validator_rejects_empty_paint_batch_and_oob_paint_draw() {
        let mut plan = UiPassPlan {
            target_size: [100, 100],
            texture_slot_count: 3,
            paint_uniforms: vec![crate::unified_renderer::paint_effects::UiPaintUniforms {
                view_proj: [[0.0; 4]; 4],
                mask_inv_row0: [[0.0; 4]; 4],
                mask_inv_row1: [[0.0; 4]; 4],
                mask_shape: [[0.0; 4]; 4],
                mask_meta: [0.0; 4],
                mode_params: [0.0; 4],
                box_params: [0.0; 4],
                grad_params: [0.0; 4],
                grad_center: [0.0; 4],
                stop_offsets_0: [0.0; 4],
                stop_offsets_1: [0.0; 4],
                stop_colors: [[0.0; 4]; 8],
                border_color: [0.0; 4],
                shadow_color: [0.0; 4],
                gamut_row0: [1.0, 0.0, 0.0, 0.0],
                gamut_row1: [0.0, 1.0, 0.0, 0.0],
                gamut_row2: [0.0, 0.0, 1.0, 0.0],
                hdr_params: [1.0, 0.0, 0.0, 0.0],
            }],
            paint_indices: vec![0, 1, 2],
            paint_draws: vec![crate::unified_renderer::paint_effects::UiPaintDraw {
                target_layer_id: None,
                depth_test: false,
                dst_stencil_ref: None,
                texture_index: 9,
                uniform_index: 0,
                scissor_rect: Some([0, 0, 50, 50]),
                index_start: 0,
                index_count: 3,
            }],
            steps: vec![UiPlanStep::PaintBatch { start: 0, end: 0 }],
            ..Default::default()
        };
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::StepReferenceOutOfBounds { step_index: 0 })
        );
        plan.steps[0] = UiPlanStep::PaintBatch { start: 0, end: 1 };
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::TextureSlotOutOfBounds {
                batch_index: 0,
                texture_index: 9,
                slot_count: 3
            })
        );
        plan.paint_draws[0].texture_index = 0;
        plan.paint_draws[0].scissor_rect = Some([0, 0, 0, 10]);
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::EmptyScissorRect {
                batch_index: 0,
                scissor: [0, 0, 0, 10]
            })
        );
        plan.paint_draws[0].scissor_rect = Some([0, 0, 20, 20]);
        plan.paint_draws[0].index_count = 6;
        assert_eq!(
            PassSplitValidator::validate(&plan),
            Err(PassSplitError::IndexRangeOutOfBounds {
                batch_index: 0,
                end: 6,
                indices_len: 3
            })
        );
    }
}
