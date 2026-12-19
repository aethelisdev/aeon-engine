// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Main GPU execution host for the unified per-canvas, pass-splitting UI renderer.
//!
//! Coordinates [`UiShaderPipelines`], [`UiTextureRegistry`], [`UiGlyphAtlasCache`],
//! [`build_pass_plan`], and dynamic-capacity GPU buffers so multi-canvas and
//! `BackdropFilter` UI streams execute in validated `LoadOp::Load` passes.

use ae_ui_core::{UiQualityFallbackTable, UiQualityProfile, UiQualityTier};
use bytemuck::cast_slice;

use super::backdrop_blur::UiBackdropBlurHost;
use super::frame_snapshot::UiFrameSnapshot;
use super::glyph_cache::{UiGlyphAtlasCache, UiGlyphCacheConfig, UiGlyphCacheStats};
use super::layer_composite::{LayerCompositeExec, LayerCompositeHost, LayerCompositePrepareSpec};
use super::mask_stack::UiStencilBatchOp;
use super::pass_plan::{
    PassSplitError, PassSplitValidator, UiPassPlan, UiPassSlice, UiPlanStep, UiRenderReport,
    UiVertex,
};
use super::pass_splitter::{PassPlanConfig, UiPlanScratch, build_pass_plan};
use super::pipeline::{
    StencilSurface, UiPassUniforms, UiPipelineVariant, UiShaderPipelines, align_up,
    create_gpu_buffer, create_stencil_surface, create_uniform_bind_group,
};
use super::texture_registry::{UiTextureFrameSnapshot, UiTextureRegistry};

const INITIAL_VERTEX_BYTES: u64 = 64 * 1024;
const INITIAL_INDEX_BYTES: u64 = 16 * 1024;
const INITIAL_UNIFORM_BYTES: u64 = 4096;

/// Target framebuffer attachments and projection scaling parameters for a UI render submission.
pub struct UiRenderTargetSpec<'a> {
    /// Color attachment view receiving UI output (screen target or offscreen golden buffer).
    pub color_view: &'a wgpu::TextureView,
    /// Optional underlying color texture (`COPY_SRC`) required when active blur panels snapshot the backdrop.
    pub color_texture: Option<&'a wgpu::Texture>,
    /// Texture format of `color_view`.
    pub color_format: wgpu::TextureFormat,
    /// Optional `Depth32Float` buffer enabling `WorldSpace` depth culling when present.
    pub depth_view: Option<&'a wgpu::TextureView>,
    /// Physical framebuffer extent `[width, height]` in pixels.
    pub target_size: [u32; 2],
    /// DPI scale factor mapping logical UI units to physical pixels.
    pub scale_factor: f32,
    /// Optional clear color for slice `0` (`None` preserves underlying 3D/2D scene pixels).
    pub clear_color: Option<wgpu::Color>,
    /// Runtime fidelity tier governing backdrop blur, shadows, and effect fallbacks.
    pub quality_tier: UiQualityTier,
}

/// Persistent GPU resources and CPU plan scratch buffers driving unified in-game UI rendering.
pub struct UnifiedUiRenderer {
    pipelines: UiShaderPipelines,
    textures: UiTextureRegistry,
    glyph_cache: UiGlyphAtlasCache,
    backdrop_blur: UiBackdropBlurHost,
    layer_composite: LayerCompositeHost,
    quality_table: UiQualityFallbackTable,
    scratch: UiPlanScratch,
    plan: UiPassPlan,
    layer_cleared: Vec<bool>,
    stencil_surface: Option<StencilSurface>,
    stencil_extent: [u32; 2],
    vertex_buffer: wgpu::Buffer,
    vertex_capacity_bytes: u64,
    index_buffer: wgpu::Buffer,
    index_capacity_bytes: u64,
    uniform_buffer: wgpu::Buffer,
    uniform_capacity_bytes: u64,
    uniform_stride: u32,
    uniform_staging: Vec<u8>,
    uniform_bind_group: wgpu::BindGroup,
}

impl UnifiedUiRenderer {
    /// Allocates shader pipelines, deterministic dual glyph atlases, texture slots, and buffers.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::with_glyph_config(device, queue, UiGlyphCacheConfig::default())
    }

    /// Allocates unified renderer state with explicit glyph atlas and layout cache bounds.
    #[must_use]
    pub fn with_glyph_config(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        glyph_config: UiGlyphCacheConfig,
    ) -> Self {
        let pipelines = UiShaderPipelines::new(device);
        let glyph_cache = UiGlyphAtlasCache::with_config(device, queue, glyph_config);
        let mut textures =
            UiTextureRegistry::new(device, queue, pipelines.texture_bind_group_layout().clone());
        textures.set_glyph_atlas_view(
            device,
            glyph_cache.texture_view(),
            glyph_cache.atlas_extent(),
        );
        textures.set_msdf_atlas_view(
            device,
            glyph_cache.msdf_texture_view(),
            glyph_cache.msdf_atlas_extent(),
        );

        let align = device.limits().min_uniform_buffer_offset_alignment.max(64);
        let uniform_size = std::mem::size_of::<UiPassUniforms>() as u32;
        let uniform_stride = align_up(uniform_size, align);

        let vertex_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_vertices",
            INITIAL_VERTEX_BYTES,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let index_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_indices",
            INITIAL_INDEX_BYTES,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_uniforms",
            INITIAL_UNIFORM_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_bind_group = create_uniform_bind_group(
            device,
            pipelines.uniform_bind_group_layout(),
            &uniform_buffer,
        );

        let backdrop_blur = UiBackdropBlurHost::new(device, pipelines.texture_bind_group_layout());
        let layer_composite =
            LayerCompositeHost::new(device, pipelines.texture_bind_group_layout());

        Self {
            pipelines,
            textures,
            glyph_cache,
            backdrop_blur,
            layer_composite,
            quality_table: UiQualityFallbackTable::default(),
            scratch: UiPlanScratch::default(),
            plan: UiPassPlan::default(),
            layer_cleared: Vec::with_capacity(8),
            stencil_surface: None,
            stencil_extent: [0, 0],
            vertex_buffer,
            vertex_capacity_bytes: INITIAL_VERTEX_BYTES,
            index_buffer,
            index_capacity_bytes: INITIAL_INDEX_BYTES,
            uniform_buffer,
            uniform_capacity_bytes: INITIAL_UNIFORM_BYTES,
            uniform_stride,
            uniform_staging: Vec::with_capacity(INITIAL_UNIFORM_BYTES as usize),
            uniform_bind_group,
        }
    }

    /// Registers or replaces an RGBA8 texture uploaded directly from raw pixels.
    ///
    /// Returns the assigned dense slot index (`>= 2`), or `None` if pixel length mismatches.
    pub fn register_rgba8_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        external_id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<u32> {
        self.textures
            .register_rgba8_pixels(device, queue, external_id, width, height, rgba)
    }

    /// Registers or replaces an existing external GPU texture view under `external_id`.
    pub fn register_texture_view(
        &mut self,
        device: &wgpu::Device,
        external_id: u64,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.textures
            .register_texture_view(device, external_id, view, extent)
    }

    /// Loads additional TrueType/OpenType font bytes into the embedded text shaper.
    pub fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.glyph_cache.load_font_bytes(bytes);
    }

    /// Captures an immutable snapshot of all registered texture slots for pass planning.
    #[must_use]
    pub fn texture_snapshot(&self) -> UiTextureFrameSnapshot {
        self.textures.snapshot()
    }

    /// Returns the most recently compiled and validated [`UiPassPlan`].
    #[must_use]
    pub const fn last_plan(&self) -> &UiPassPlan {
        &self.plan
    }

    /// Returns telemetry for bitmap/MSDF dynamic atlases and the shaped text layout cache.
    #[must_use]
    pub fn glyph_cache_stats(&self) -> UiGlyphCacheStats {
        self.glyph_cache.stats()
    }

    /// Overrides the four-tier fallback matrix used during UI quality evaluation.
    pub fn set_quality_fallback_table(&mut self, table: UiQualityFallbackTable) {
        self.quality_table = table;
    }

    /// Resolves active capability profile for `tier` from the configured fallback matrix.
    #[must_use]
    pub const fn quality_profile_for(&self, tier: UiQualityTier) -> UiQualityProfile {
        self.quality_table.profile_for(tier)
    }

    /// Compiles `snapshot`, validates pass splits and scissors, uploads GPU data, and records passes.
    pub fn prepare_and_render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        snapshot: &UiFrameSnapshot,
        target: UiRenderTargetSpec<'_>,
    ) -> Result<UiRenderReport, PassSplitError> {
        self.glyph_cache.begin_frame();
        self.pipelines
            .ensure_pipeline(device, target.color_format, false);
        if target.depth_view.is_some() {
            self.pipelines
                .ensure_pipeline(device, target.color_format, true);
        }

        let quality_profile = self.quality_table.profile_for(target.quality_tier);
        let tex_snapshot = self.textures.snapshot();
        build_pass_plan(
            snapshot,
            &tex_snapshot,
            Some(&mut self.glyph_cache),
            &mut self.scratch,
            PassPlanConfig {
                target_size: target.target_size,
                scale_factor: target.scale_factor,
                clear_first_pass: target.clear_color.is_some(),
                quality_profile,
            },
            &mut self.plan,
        );
        self.glyph_cache.flush_atlas_if_dirty(queue);
        let any_stencil = self.plan.slices.iter().any(|s| s.uses_stencil)
            || self
                .plan
                .composite_jobs
                .iter()
                .any(|j| j.dst_stencil_ref.is_some());
        if any_stencil {
            self.ensure_stencil_pipelines_and_surface(device, target.color_format);
        }
        self.layer_composite.prepare(
            device,
            queue,
            LayerCompositePrepareSpec {
                color_format: target.color_format,
                target_size: self.plan.target_size,
                scale_factor: self.plan.scale_factor,
                layer_count: self.plan.isolated_layer_count,
                jobs: &self.plan.composite_jobs,
            },
        );
        let kawase_passes = if target.color_texture.is_some() || self.plan.isolated_layer_count > 0
        {
            self.backdrop_blur.prepare_captures(
                device,
                queue,
                target.color_format,
                target.target_size,
                &self.plan.backdrop_captures,
                quality_profile.backdrop_downsample_iterations,
            )
        } else {
            0
        };
        self.plan.report.backdrop_kawase_passes = kawase_passes;
        PassSplitValidator::validate(&self.plan)?;
        self.upload_buffers(device, queue);
        self.layer_cleared.clear();
        self.layer_cleared
            .resize(self.plan.isolated_layer_count, false);
        self.encode_render_passes(encoder, &target, quality_profile);
        Ok(self.plan.report)
    }

    fn ensure_stencil_pipelines_and_surface(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
    ) {
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilDraw);
        self.pipelines.ensure_variant(
            device,
            color_format,
            UiPipelineVariant::OverlayStencilDrawUnmasked,
        );
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilPush);
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilPop);

        let extent = self.plan.target_size;
        if self.stencil_surface.is_none() || self.stencil_extent != extent {
            self.stencil_surface = Some(create_stencil_surface(device, extent));
            self.stencil_extent = extent;
        }
    }

    fn upload_buffers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.plan.vertices.is_empty() {
            let vbytes: &[u8] = cast_slice::<UiVertex, u8>(&self.plan.vertices);
            let required = vbytes.len() as u64;
            if required > self.vertex_capacity_bytes {
                self.vertex_capacity_bytes = required.next_power_of_two();
                self.vertex_buffer = create_gpu_buffer(
                    device,
                    "ae_ui_unified_vertices",
                    self.vertex_capacity_bytes,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                );
            }
            queue.write_buffer(&self.vertex_buffer, 0, vbytes);
        }

        if !self.plan.indices.is_empty() {
            let ibytes: &[u8] = cast_slice::<u32, u8>(&self.plan.indices);
            let required = ibytes.len() as u64;
            if required > self.index_capacity_bytes {
                self.index_capacity_bytes = required.next_power_of_two();
                self.index_buffer = create_gpu_buffer(
                    device,
                    "ae_ui_unified_indices",
                    self.index_capacity_bytes,
                    wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                );
            }
            queue.write_buffer(&self.index_buffer, 0, ibytes);
        }

        if !self.plan.uniforms.is_empty() {
            let stride = self.uniform_stride as usize;
            let total_bytes = self.plan.uniforms.len() * stride;
            self.uniform_staging.resize(total_bytes, 0);
            for (idx, uniform) in self.plan.uniforms.iter().enumerate() {
                let src = bytemuck::bytes_of(uniform);
                let dst_start = idx * stride;
                if let Some(slot) = self
                    .uniform_staging
                    .get_mut(dst_start..dst_start + src.len())
                {
                    slot.copy_from_slice(src);
                }
            }
            let required = total_bytes as u64;
            if required > self.uniform_capacity_bytes {
                self.uniform_capacity_bytes = required.next_power_of_two();
                self.uniform_buffer = create_gpu_buffer(
                    device,
                    "ae_ui_unified_uniforms",
                    self.uniform_capacity_bytes,
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                self.uniform_bind_group = create_uniform_bind_group(
                    device,
                    self.pipelines.uniform_bind_group_layout(),
                    &self.uniform_buffer,
                );
            }
            queue.write_buffer(&self.uniform_buffer, 0, &self.uniform_staging);
        }
    }

    fn encode_render_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
    ) {
        if self.plan.steps.is_empty() {
            if let Some(clear) = target.clear_color {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ae_ui_unified_empty_clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target.color_view,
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
            return;
        }

        let full_extent = self.plan.target_size;
        let mut main_cleared = false;
        let mut stencil_cleared = false;

        for step_idx in 0..self.plan.steps.len() {
            match self.plan.steps[step_idx] {
                UiPlanStep::DrawSlice(slice_idx) => {
                    let slice = self.plan.slices[slice_idx].clone();
                    if let Some(cap_id) = slice.trigger_backdrop_capture
                        && quality_profile.backdrop_blur_enabled
                    {
                        let src_tex = slice
                            .target_layer_id
                            .and_then(|id| self.layer_composite.layer_texture(id))
                            .or(target.color_texture);
                        if let Some(src_tex) = src_tex {
                            self.backdrop_blur.encode_capture_passes(
                                encoder,
                                src_tex,
                                target.color_format,
                                cap_id,
                                quality_profile.backdrop_downsample_iterations,
                            );
                        }
                    }

                    let (dst_view, color_load) = match slice.target_layer_id {
                        Some(id) => {
                            let Some(view) = self.layer_composite.layer_view(id) else {
                                continue;
                            };
                            let first = !self.layer_cleared.get(id).copied().unwrap_or(true);
                            if let Some(flag) = self.layer_cleared.get_mut(id) {
                                *flag = true;
                            }
                            let load = if first {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            } else {
                                wgpu::LoadOp::Load
                            };
                            (view, load)
                        }
                        None => {
                            let load = if !main_cleared {
                                main_cleared = true;
                                target
                                    .clear_color
                                    .map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear)
                            } else {
                                wgpu::LoadOp::Load
                            };
                            (target.color_view, load)
                        }
                    };

                    let clear_stencil = if slice.uses_stencil && !stencil_cleared {
                        stencil_cleared = true;
                        true
                    } else {
                        false
                    };

                    self.encode_single_slice(
                        encoder,
                        SliceExecTarget {
                            dst_view,
                            color_load,
                            color_format: target.color_format,
                            depth_view: target.depth_view,
                            clear_stencil,
                            full_extent,
                        },
                        &slice,
                    );
                }
                UiPlanStep::CompositeLayer(job_idx) => {
                    let job = self.plan.composite_jobs[job_idx];
                    if let crate::unified_renderer::UiCompositeSource::BackdropCapture(cap_id) =
                        job.source
                        && job.trigger_backdrop_capture
                    {
                        if job.dst_layer_id.is_none()
                            && !main_cleared
                            && let Some(clear) = target.clear_color
                        {
                            main_cleared = true;
                            let _clear_pass =
                                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("ae_ui_pre_backdrop_clear"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: target.color_view,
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
                        let src_tex = job
                            .dst_layer_id
                            .and_then(|id| self.layer_composite.layer_texture(id))
                            .or(target.color_texture);
                        if let Some(src_tex) = src_tex {
                            self.backdrop_blur.encode_capture_passes(
                                encoder,
                                src_tex,
                                target.color_format,
                                cap_id,
                                quality_profile.backdrop_downsample_iterations,
                            );
                        }
                    }
                    let (dst_view, dst_clear) = match job.dst_layer_id {
                        Some(id) => {
                            let Some(view) = self.layer_composite.layer_view(id) else {
                                continue;
                            };
                            let first = !self.layer_cleared.get(id).copied().unwrap_or(true);
                            if let Some(flag) = self.layer_cleared.get_mut(id) {
                                *flag = true;
                            }
                            (view, first.then_some(wgpu::Color::TRANSPARENT))
                        }
                        None => {
                            let clear = if !main_cleared {
                                main_cleared = true;
                                target.clear_color
                            } else {
                                None
                            };
                            (target.color_view, clear)
                        }
                    };
                    self.layer_composite.execute_job(
                        encoder,
                        job_idx,
                        &LayerCompositeExec {
                            color_format: target.color_format,
                            job: &job,
                            dst_view,
                            dst_clear,
                            backdrop_blur: &self.backdrop_blur,
                            mask_bg: self.textures.bind_group(job.mask_texture_slot),
                            stencil_view: self.stencil_surface.as_ref().map(|s| &s.view),
                        },
                    );
                }
            }
        }
    }

    fn encode_single_slice(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        exec: SliceExecTarget<'_>,
        slice: &UiPassSlice,
    ) {
        let use_stencil = slice.uses_stencil && self.stencil_surface.is_some();
        let use_depth = !use_stencil && slice.depth_test && exec.depth_view.is_some();

        let depth_stencil_attachment = if use_stencil {
            self.stencil_surface
                .as_ref()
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

        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

        let mut active_variant: Option<UiPipelineVariant> = None;
        let mut active_stencil_ref: u32 = u32::MAX;
        let mut active_uniform: u32 = u32::MAX;
        let mut active_scissor = [u32::MAX; 4];
        let mut active_binding: (Option<usize>, u32) = (None, u32::MAX);

        for batch in &self.plan.batches[slice.batch_range.clone()] {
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
                let Some(pipeline) = self.pipelines.get_variant(exec.color_format, variant) else {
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
                let dyn_offset = batch.uniform_index.saturating_mul(self.uniform_stride);
                pass.set_bind_group(0, &self.uniform_bind_group, &[dyn_offset]);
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
                    Some(cap_id) => self
                        .backdrop_blur
                        .capture_bind_group(cap_id)
                        .unwrap_or_else(|| self.textures.bind_group(batch.texture_index)),
                    None => self.textures.bind_group(batch.texture_index),
                };
                pass.set_bind_group(1, bg, &[]);
                active_binding = bind_key;
            }
            let end = batch.index_start.saturating_add(batch.index_count);
            pass.draw_indexed(batch.index_start..end, 0, 0..1);
        }
    }
}

struct SliceExecTarget<'a> {
    dst_view: &'a wgpu::TextureView,
    color_load: wgpu::LoadOp<wgpu::Color>,
    color_format: wgpu::TextureFormat,
    depth_view: Option<&'a wgpu::TextureView>,
    clear_stencil: bool,
    full_extent: [u32; 2],
}
