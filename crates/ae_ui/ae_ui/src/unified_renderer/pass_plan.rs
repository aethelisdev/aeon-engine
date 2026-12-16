// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU vertex format, render-pass slices, draw batches, and pre-submission pass-split validator.
//!
//! Defines the retained GPU frame geometry buffers ([`UiPassPlan`]), per-slice metadata preserving
//! `LoadOp::Load` across canvas and `BackdropFilter` splits, telemetry counters, and invariants.

use std::ops::Range;

use super::backdrop_blur::UiBackdropCapturePlan;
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

/// Contiguous indexed draw call sharing texture binding and physical scissor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiDrawBatch {
    /// Index of the owning canvas packet inside [`super::frame_snapshot::UiFrameSnapshot`].
    pub canvas_index: usize,
    /// Dense slot index inside [`super::texture_registry::UiTextureRegistry`].
    pub texture_index: u32,
    /// Optional shared downsampled blur capture slot overriding `texture_index` when binding `@group(1)`.
    pub backdrop_capture_id: Option<usize>,
    /// Physical framebuffer scissor rectangle `[x, y, width, height]`, or `None` for 3D world canvases.
    pub scissor_rect: Option<[u32; 4]>,
    /// Starting offset in [`UiPassPlan::indices`].
    pub index_start: u32,
    /// Number of indices emitted by this batch.
    pub index_count: u32,
}

/// Single `wgpu::RenderPass` slice delimited by canvas boundaries or `BackdropFilter` splits.
#[derive(Debug, Clone, PartialEq)]
pub struct UiPassSlice {
    /// Owning canvas index whose view-projection matrix binds to `@group(0)`.
    pub canvas_index: usize,
    /// Column-major 4x4 projection/world matrix uploaded for this pass slice.
    pub view_proj_cols: [[f32; 4]; 4],
    /// Enables hardware depth comparison (`LessEqual`, write disabled) for occluded world-space UI.
    pub depth_test: bool,
    /// Whether the pass begins with `LoadOp::Clear`; subsequent slices strictly use `LoadOp::Load`.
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
    /// Number of items skipped cleanly due to degenerate/zero-area scissor intersections.
    pub culled_empty_clip_items: usize,
}

/// Reusable planned GPU frame containing vertices, indices, draw batches, and validated pass slices.
#[derive(Debug, Clone, Default)]
pub struct UiPassPlan {
    /// Unified interleaved vertex stream for all UI canvases in this frame.
    pub vertices: Vec<UiVertex>,
    /// Unified `u32` triangle list index buffer.
    pub indices: Vec<u32>,
    /// Merged draw batches ordered strictly in painter Z-order.
    pub batches: Vec<UiDrawBatch>,
    /// Ordered render pass slices preserving `LoadOp::Load` continuity across splits.
    pub slices: Vec<UiPassSlice>,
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
        self.batches.clear();
        self.slices.clear();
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
}

/// Contract verifier ensuring every planned pass slice and scissor batch is safe for GPU execution.
#[derive(Debug, Clone, Copy, Default)]
pub struct PassSplitValidator;

impl PassSplitValidator {
    /// Validates structural invariants of [`UiPassPlan`] before GPU encoding begins.
    ///
    /// Rejects invalid target extents, out-of-bounds slice/index spans, unregistered texture
    /// slots, degenerate or overflowing scissor rects, and non-`Load` post-split passes.
    pub fn validate(plan: &UiPassPlan) -> Result<(), PassSplitError> {
        let [tw, th] = plan.target_size;
        if tw == 0 || th == 0 {
            return Err(PassSplitError::NonPositiveTargetSize(plan.target_size));
        }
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
            if (slice_index > 0 || slice.after_backdrop_filter) && slice.clear_on_load {
                return Err(PassSplitError::SplitSliceRequestsClear { slice_index });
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
        for (batch_index, batch) in plan.batches.iter().enumerate() {
            validate_batch(batch_index, batch, plan, tw, th)?;
        }
        Ok(())
    }
}

fn validate_batch(
    batch_index: usize,
    batch: &UiDrawBatch,
    plan: &UiPassPlan,
    tw: u32,
    th: u32,
) -> Result<(), PassSplitError> {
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
            indices: vec![0, 1, 2],
            batches: vec![UiDrawBatch {
                canvas_index: 0,
                texture_index: 5,
                backdrop_capture_id: None,
                scissor_rect: Some([0, 0, 50, 50]),
                index_start: 0,
                index_count: 3,
            }],
            slices: vec![UiPassSlice {
                canvas_index: 0,
                view_proj_cols: [[0.0; 4]; 4],
                depth_test: false,
                clear_on_load: true,
                after_backdrop_filter: true,
                backdrop_rect: None,
                backdrop_blur_radius: 0.0,
                trigger_backdrop_capture: None,
                batch_range: 0..1,
            }],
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
}
