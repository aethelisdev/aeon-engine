// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pooled isolated-layer RGBA surfaces, soft `AlphaTexture` feather masking, separable
//! Gaussian blur, `DropShadow`, and CSS-style color filter compositing (`U4.2a`).

use std::collections::HashMap;
use std::num::NonZeroU64;

use crate::unified_renderer::backdrop_blur::UiBackdropBlurHost;
use crate::unified_renderer::layer_composite_gpu::{
    FullscreenPipelineSpec, LayerCompositeUniforms, PooledSurface, UiLayerBlendMode, blur_uniform,
    build_fs_pipeline, create_pooled_surface, create_uniform_bg, create_uniform_buf,
};
use crate::unified_renderer::mask_stack::{SoftAlphaMaskSpec, inv_affine_rows};

/// Ordered CSS-style color & shadow filter state resolved for an isolated UI layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiLayerFilterState {
    /// Post-render Gaussian blur radius in logical pixels (`0.0` = disabled).
    pub blur_radius: f32,
    /// Multiplicative luminance gain (`1.0` = identity).
    pub brightness: f32,
    /// Contrast factor centered around `0.5` (`1.0` = identity).
    pub contrast: f32,
    /// Saturation blend factor (`1.0` = identity, `0.0` = monochrome luminance).
    pub saturate: f32,
    /// Optional silhouette drop shadow `[offset_x, offset_y, blur_radius, color]`.
    pub drop_shadow: Option<UiLayerDropShadow>,
}

impl Default for UiLayerFilterState {
    fn default() -> Self {
        Self {
            blur_radius: 0.0,
            brightness: 1.0,
            contrast: 1.0,
            saturate: 1.0,
            drop_shadow: None,
        }
    }
}

/// Resolved drop-shadow parameters evaluated against an isolated subtree's alpha silhouette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiLayerDropShadow {
    /// Logical shadow offset `[dx, dy]`.
    pub offset: [f32; 2],
    /// Gaussian shadow softness radius in logical pixels.
    pub blur_radius: f32,
    /// RGBA tint color of the cast shadow.
    pub color: [f32; 4],
}

/// Source surface consumed by a [`UiLayerCompositeJob`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiCompositeSource {
    /// Pooled offscreen isolated layer surface `layer_surfaces[layer_id]`.
    IsolatedLayer(usize),
    /// Shared Dual-Kawase backdrop blur capture modulated by filter adjustments.
    BackdropCapture(usize),
}

/// Deferred compositing job flushed on `PopLayer` or `PopClip` of an isolated/soft-masked subtree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiLayerCompositeJob {
    /// Source offscreen surface index.
    pub source: UiCompositeSource,
    /// Destination surface (`None` = main framebuffer, `Some(id)` = parent isolated layer).
    pub dst_layer_id: Option<usize>,
    /// Group opacity applied ONCE across the composited offscreen layer.
    pub composite_alpha: f32,
    /// Resolved CSS-style color & blur filters.
    pub filter: UiLayerFilterState,
    /// Optional enclosing physical scissor rectangle clipping composite output on destination.
    pub dst_scissor: Option<[u32; 4]>,
    /// Optional outer hardware `stencil_ref` depth clipping composite output (e.g. `5+` masks).
    pub dst_stencil_ref: Option<u32>,
    /// Resolved texture slot (`WHITE_TEXTURE_INDEX` when unmasked).
    pub mask_texture_slot: u32,
    /// True when executing a [`UiCompositeSource::BackdropCapture`] job that also owns capture trigger timing.
    pub trigger_backdrop_capture: bool,
    /// 4-byte ASCII layer blend mode tag forwarded from [`ae_plugin_api::UiLayerBlendMeta`].
    pub blend_mode: [u8; 4],
    pub(crate) soft_mask: Option<SoftAlphaMaskSpec>,
}

struct BlurJobPasses {
    src_is_layer: bool,
    blur_uniform_idx: Option<(u32, u32)>,
    shadow_blur_uniform_idx: Option<(u32, u32)>,
    shadow_draw_uniform_idx: Option<u32>,
    fg_uniform_idx: u32,
}

/// Frame extent and job inputs supplied to [`LayerCompositeHost::prepare`].
pub struct LayerCompositePrepareSpec<'a> {
    /// Target color texture format matching the enclosing pass.
    pub color_format: wgpu::TextureFormat,
    /// Physical framebuffer extent `[width, height]`.
    pub target_size: [u32; 2],
    /// Framebuffer DPI scale factor.
    pub scale_factor: f32,
    /// Number of pooled isolated intermediate surfaces needed for this frame.
    pub layer_count: usize,
    /// Deferred layer/backdrop composite jobs staged for this frame.
    pub jobs: &'a [UiLayerCompositeJob],
    /// Wide-gamut/color-blindness conversion matrix rows packed via `pack_hdr_uniforms`.
    pub gamut_rows: [[f32; 4]; 3],
    /// HDR transfer scale and mode packed via `pack_hdr_uniforms`.
    pub hdr_params: [f32; 4],
}

/// Shared host bindings passed to [`LayerCompositeHost::execute_job`].
pub struct LayerCompositeExec<'a> {
    /// Target color texture format matching the enclosing pass.
    pub color_format: wgpu::TextureFormat,
    /// Planned composite job descriptor for this step.
    pub job: &'a UiLayerCompositeJob,
    /// Destination texture view receiving the composited output.
    pub dst_view: &'a wgpu::TextureView,
    /// Optional clear color when `dst_view` has not yet been initialized this frame.
    pub dst_clear: Option<wgpu::Color>,
    /// Backdrop blur host providing captured background bind groups when `job.source` is `BackdropCapture`.
    pub backdrop_blur: &'a UiBackdropBlurHost,
    /// Pre-resolved `@group(2)` mask texture + sampler bind group (`WHITE` slot when unmasked).
    pub mask_bg: &'a wgpu::BindGroup,
    /// Optional `Depth24PlusStencil8` view used when `job.dst_stencil_ref` is `Some(_)`.
    pub stencil_view: Option<&'a wgpu::TextureView>,
    /// Optional cached `UiRetainedLayer` bind group overriding `layer_surfaces[id]`.
    pub override_src_bg: Option<&'a wgpu::BindGroup>,
}

struct CompositePassSpec<'a> {
    pipeline: &'a wgpu::RenderPipeline,
    dst_view: &'a wgpu::TextureView,
    load_op: wgpu::LoadOp<wgpu::Color>,
    uniform_idx: u32,
    src_bg: &'a wgpu::BindGroup,
    mask_bg: &'a wgpu::BindGroup,
    scissor: Option<[u32; 4]>,
    stencil: Option<(&'a wgpu::TextureView, u32)>,
}

/// Owns pooled full-resolution intermediate RGBA surfaces, Gaussian blur ping-pong targets,
/// and GPU pipelines for compositing isolated UI layers cleanly with filters and soft masks.
pub struct LayerCompositeHost {
    sampler: wgpu::Sampler,
    uniform_bgl: wgpu::BindGroupLayout,
    texture_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    blur_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    composite_pipelines: HashMap<(wgpu::TextureFormat, UiLayerBlendMode), wgpu::RenderPipeline>,
    composite_stencil_pipelines:
        HashMap<(wgpu::TextureFormat, UiLayerBlendMode), wgpu::RenderPipeline>,
    uniform_buffer: wgpu::Buffer,
    uniform_capacity_bytes: u64,
    uniform_stride: u32,
    uniform_bind_group: wgpu::BindGroup,
    uniform_staging: Vec<u8>,
    pool_format: Option<wgpu::TextureFormat>,
    pool_extent: [u32; 2],
    layer_surfaces: Vec<PooledSurface>,
    ping_surface: Option<PooledSurface>,
    pong_surface: Option<PooledSurface>,
    job_plans: Vec<BlurJobPasses>,
}

impl LayerCompositeHost {
    /// Creates GPU pipelines, layouts, and dynamic uniform buffers for isolated layer composition.
    #[must_use]
    pub fn new(device: &wgpu::Device, ui_texture_bgl: &wgpu::BindGroupLayout) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ae_ui_layer_composite_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let min_align = device.limits().min_uniform_buffer_offset_alignment.max(32);
        let struct_size = std::mem::size_of::<LayerCompositeUniforms>() as u32;
        let uniform_stride = struct_size.div_ceil(min_align) * min_align;
        let uniform_size = NonZeroU64::new(struct_size as u64);
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ae_ui_layer_composite_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: uniform_size,
                },
                count: None,
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_layer_composite_pl"),
            bind_group_layouts: &[
                Some(&uniform_bgl),
                Some(ui_texture_bgl),
                Some(ui_texture_bgl),
            ],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_layer_composite_shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/common_fullscreen.wgsl"),
                    include_str!("../shaders/common_sdf.wgsl"),
                    include_str!("../shaders/layer_composite.wgsl")
                )
                .into(),
            ),
        });

        let uniform_capacity_bytes = 4096;
        let uniform_buffer = create_uniform_buf(device, uniform_capacity_bytes);
        let uniform_bind_group = create_uniform_bg(device, &uniform_bgl, &uniform_buffer);

        Self {
            sampler,
            uniform_bgl,
            texture_bgl: ui_texture_bgl.clone(),
            pipeline_layout,
            shader,
            blur_pipelines: HashMap::with_capacity(2),
            composite_pipelines: HashMap::with_capacity(2),
            composite_stencil_pipelines: HashMap::with_capacity(2),
            uniform_buffer,
            uniform_capacity_bytes,
            uniform_stride,
            uniform_bind_group,
            uniform_staging: Vec::with_capacity(2048),
            pool_format: None,
            pool_extent: [0, 0],
            layer_surfaces: Vec::new(),
            ping_surface: None,
            pong_surface: None,
            job_plans: Vec::new(),
        }
    }

    /// Allocates/reuses pooled offscreen targets and stages composite + blur uniform descriptors.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        spec: LayerCompositePrepareSpec<'_>,
    ) {
        let color_format = spec.color_format;
        let target_size = spec.target_size;
        let layer_count = spec.layer_count;
        let jobs = spec.jobs;
        self.job_plans.clear();
        if layer_count == 0 && jobs.is_empty() {
            return;
        }
        self.ensure_pipelines(device, color_format, UiLayerBlendMode::Normal);
        for job in jobs {
            let mode = UiLayerBlendMode::from_tag(job.blend_mode);
            if mode != UiLayerBlendMode::Normal {
                self.ensure_pipelines(device, color_format, mode);
            }
        }
        let extent = [target_size[0].max(1), target_size[1].max(1)];
        let need_rebuild = self.pool_format != Some(color_format) || self.pool_extent != extent;
        if need_rebuild {
            self.layer_surfaces.clear();
            self.ping_surface = None;
            self.pong_surface = None;
            self.pool_format = Some(color_format);
            self.pool_extent = extent;
        }

        while self.layer_surfaces.len() < layer_count {
            self.layer_surfaces.push(create_pooled_surface(
                device,
                &self.texture_bgl,
                &self.sampler,
                color_format,
                extent,
                "ae_ui_isolated_layer",
            ));
        }

        let needs_blur = jobs.iter().any(|j| {
            j.filter.blur_radius > 0.0
                || j.filter
                    .drop_shadow
                    .is_some_and(|s| s.blur_radius > 0.0 && s.color[3] > 0.0)
        });
        if needs_blur {
            if self.ping_surface.is_none() {
                self.ping_surface = Some(create_pooled_surface(
                    device,
                    &self.texture_bgl,
                    &self.sampler,
                    color_format,
                    extent,
                    "ae_ui_layer_blur_ping",
                ));
            }
            if self.pong_surface.is_none() {
                self.pong_surface = Some(create_pooled_surface(
                    device,
                    &self.texture_bgl,
                    &self.sampler,
                    color_format,
                    extent,
                    "ae_ui_layer_blur_pong",
                ));
            }
        }

        self.stage_job_uniforms(device, queue, extent, &spec);
    }

    /// Returns the view and optional clear color flag for `layer_id`.
    #[must_use]
    pub fn layer_view(&self, layer_id: usize) -> Option<&wgpu::TextureView> {
        self.layer_surfaces.get(layer_id).map(|s| &s.view)
    }

    /// Returns the underlying pooled texture for `layer_id` (for nested backdrop captures).
    #[must_use]
    pub fn layer_texture(&self, layer_id: usize) -> Option<&wgpu::Texture> {
        self.layer_surfaces.get(layer_id).map(|s| &s.texture)
    }

    /// Returns the sampled texture bind group for `layer_id` (for shader effect post-processing).
    #[must_use]
    pub fn layer_bind_group(&self, layer_id: usize) -> Option<&wgpu::BindGroup> {
        self.layer_surfaces.get(layer_id).map(|s| &s.bind_group)
    }

    /// Executes Gaussian blur / DropShadow pre-passes and composites the layer onto `exec.dst_view`.
    pub fn execute_job(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        job_index: usize,
        exec: &LayerCompositeExec<'_>,
    ) {
        let Some(plan) = self.job_plans.get(job_index) else {
            return;
        };
        let stencil_binding = exec
            .job
            .dst_stencil_ref
            .zip(exec.stencil_view)
            .map(|(r, view)| (view, r));
        let blend_mode = UiLayerBlendMode::from_tag(exec.job.blend_mode);
        let shadow_pipe = if stencil_binding.is_some() {
            self.composite_stencil_pipelines
                .get(&(exec.color_format, UiLayerBlendMode::Normal))
        } else {
            self.composite_pipelines
                .get(&(exec.color_format, UiLayerBlendMode::Normal))
        };
        let comp_pipe = if stencil_binding.is_some() {
            self.composite_stencil_pipelines
                .get(&(exec.color_format, blend_mode))
        } else {
            self.composite_pipelines
                .get(&(exec.color_format, blend_mode))
        };
        let Some(comp_pipe) = comp_pipe else {
            return;
        };
        let mask_bg = exec.mask_bg;
        let src_bg = match exec.job.source {
            UiCompositeSource::IsolatedLayer(id) => {
                if let Some(ov) = exec.override_src_bg {
                    ov
                } else {
                    let Some(surface) = self.layer_surfaces.get(id) else {
                        return;
                    };
                    &surface.bind_group
                }
            }
            UiCompositeSource::BackdropCapture(cap_id) => {
                let Some(bg) = exec.backdrop_blur.capture_bind_group(cap_id) else {
                    return;
                };
                bg
            }
        };

        let mut cleared = false;
        let next_load = |already_cleared: &mut bool| -> wgpu::LoadOp<wgpu::Color> {
            if !*already_cleared {
                *already_cleared = true;
                exec.dst_clear
                    .map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear)
            } else {
                wgpu::LoadOp::Load
            }
        };

        if let Some(shadow_u) = plan.shadow_draw_uniform_idx {
            let shadow_src_bg = if let Some((h_u, v_u)) = plan.shadow_blur_uniform_idx {
                self.run_blur_pair(encoder, exec.color_format, src_bg, mask_bg, h_u, v_u);
                self.pong_surface
                    .as_ref()
                    .map_or(src_bg, |pong| &pong.bind_group)
            } else {
                src_bg
            };
            self.run_composite_pass(
                encoder,
                CompositePassSpec {
                    pipeline: shadow_pipe.unwrap_or(comp_pipe),
                    dst_view: exec.dst_view,
                    load_op: next_load(&mut cleared),
                    uniform_idx: shadow_u,
                    src_bg: shadow_src_bg,
                    mask_bg,
                    scissor: exec.job.dst_scissor,
                    stencil: stencil_binding,
                },
            );
        }

        let fg_src_bg = if plan.src_is_layer
            && let Some((h_u, v_u)) = plan.blur_uniform_idx
        {
            self.run_blur_pair(encoder, exec.color_format, src_bg, mask_bg, h_u, v_u);
            self.pong_surface
                .as_ref()
                .map_or(src_bg, |pong| &pong.bind_group)
        } else {
            src_bg
        };

        self.run_composite_pass(
            encoder,
            CompositePassSpec {
                pipeline: comp_pipe,
                dst_view: exec.dst_view,
                load_op: next_load(&mut cleared),
                uniform_idx: plan.fg_uniform_idx,
                src_bg: fg_src_bg,
                mask_bg,
                scissor: exec.job.dst_scissor,
                stencil: stencil_binding,
            },
        );
    }

    fn run_blur_pair(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        color_format: wgpu::TextureFormat,
        src_bg: &wgpu::BindGroup,
        dummy_mask_bg: &wgpu::BindGroup,
        h_uniform_idx: u32,
        v_uniform_idx: u32,
    ) {
        let Some(blur_pipe) = self.blur_pipelines.get(&color_format) else {
            return;
        };
        let (Some(ping), Some(pong)) = (self.ping_surface.as_ref(), self.pong_surface.as_ref())
        else {
            return;
        };
        self.run_composite_pass(
            encoder,
            CompositePassSpec {
                pipeline: blur_pipe,
                dst_view: &ping.view,
                load_op: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                uniform_idx: h_uniform_idx,
                src_bg,
                mask_bg: dummy_mask_bg,
                scissor: None,
                stencil: None,
            },
        );
        self.run_composite_pass(
            encoder,
            CompositePassSpec {
                pipeline: blur_pipe,
                dst_view: &pong.view,
                load_op: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                uniform_idx: v_uniform_idx,
                src_bg: &ping.bind_group,
                mask_bg: dummy_mask_bg,
                scissor: None,
                stencil: None,
            },
        );
    }

    fn run_composite_pass(&self, encoder: &mut wgpu::CommandEncoder, spec: CompositePassSpec<'_>) {
        let depth_stencil_attachment =
            spec.stencil
                .map(|(view, _)| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ae_ui_layer_composite_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: spec.dst_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: spec.load_op,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(spec.pipeline);
        if let Some((_, ref_val)) = spec.stencil {
            pass.set_stencil_reference(ref_val);
        }
        if let Some([x, y, w, h]) = spec.scissor {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.set_bind_group(
            0,
            &self.uniform_bind_group,
            &[spec.uniform_idx * self.uniform_stride],
        );
        pass.set_bind_group(1, spec.src_bg, &[]);
        pass.set_bind_group(2, spec.mask_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    fn stage_job_uniforms(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        extent: [u32; 2],
        spec: &LayerCompositePrepareSpec<'_>,
    ) {
        let scale_factor = spec.scale_factor;
        let jobs = spec.jobs;
        let gamut_rows = spec.gamut_rows;
        let hdr_params = spec.hdr_params;
        self.uniform_staging.clear();
        let stride = self.uniform_stride as usize;
        let logical_w = extent[0] as f32 / scale_factor.max(0.01);
        let logical_h = extent[1] as f32 / scale_factor.max(0.01);
        let phys_texel = [1.0 / extent[0] as f32, 1.0 / extent[1] as f32];
        let mut next_idx: u32 = 0;

        for job in jobs {
            let mut push_u = |u: LayerCompositeUniforms| -> u32 {
                let id = next_idx;
                next_idx += 1;
                let offset = id as usize * stride;
                if self.uniform_staging.len() < offset + stride {
                    self.uniform_staging.resize(offset + stride, 0);
                }
                let bytes = bytemuck::bytes_of(&u);
                self.uniform_staging[offset..offset + bytes.len()].copy_from_slice(bytes);
                id
            };

            let (mask_r0, mask_r1, mask_info) = mask_uniform_fields(job.soft_mask);
            let mut shadow_blur_uniform_idx = None;
            let mut shadow_draw_uniform_idx = None;
            if let Some(shadow) = job.filter.drop_shadow
                && shadow.color[3] > 0.0
            {
                if shadow.blur_radius > 0.0 {
                    let step_px = (shadow.blur_radius * scale_factor / 3.0).max(0.5);
                    let h = push_u(blur_uniform([phys_texel[0] * step_px, 0.0]));
                    let v = push_u(blur_uniform([0.0, phys_texel[1] * step_px]));
                    shadow_blur_uniform_idx = Some((h, v));
                }
                shadow_draw_uniform_idx = Some(push_u(LayerCompositeUniforms {
                    mask_inv_row0: mask_r0,
                    mask_inv_row1: mask_r1,
                    mask_rect_info: mask_info,
                    color_filter: [job.composite_alpha, 1.0, 1.0, 1.0],
                    shadow_color: shadow.color,
                    uv_and_blur: [
                        shadow.offset[0] / logical_w.max(1.0),
                        shadow.offset[1] / logical_h.max(1.0),
                        logical_w,
                        logical_h,
                    ],
                    gamut_row0: gamut_rows[0],
                    gamut_row1: gamut_rows[1],
                    gamut_row2: gamut_rows[2],
                    hdr_params,
                }));
            }

            let src_is_layer = matches!(job.source, UiCompositeSource::IsolatedLayer(_));
            let blur_uniform_idx = if src_is_layer && job.filter.blur_radius > 0.0 {
                let step_px = (job.filter.blur_radius * scale_factor / 3.0).max(0.5);
                let h = push_u(blur_uniform([phys_texel[0] * step_px, 0.0]));
                let v = push_u(blur_uniform([0.0, phys_texel[1] * step_px]));
                Some((h, v))
            } else {
                None
            };

            let fg_uniform_idx = push_u(LayerCompositeUniforms {
                mask_inv_row0: mask_r0,
                mask_inv_row1: mask_r1,
                mask_rect_info: mask_info,
                color_filter: [
                    job.composite_alpha,
                    job.filter.brightness,
                    job.filter.contrast,
                    job.filter.saturate,
                ],
                shadow_color: [0.0; 4],
                uv_and_blur: [0.0, 0.0, logical_w, logical_h],
                gamut_row0: gamut_rows[0],
                gamut_row1: gamut_rows[1],
                gamut_row2: gamut_rows[2],
                hdr_params,
            });

            self.job_plans.push(BlurJobPasses {
                src_is_layer,
                blur_uniform_idx,
                shadow_blur_uniform_idx,
                shadow_draw_uniform_idx,
                fg_uniform_idx,
            });
        }

        if !self.uniform_staging.is_empty() {
            let req = self.uniform_staging.len() as u64;
            if req > self.uniform_capacity_bytes {
                self.uniform_capacity_bytes = req.next_power_of_two();
                self.uniform_buffer = create_uniform_buf(device, self.uniform_capacity_bytes);
                self.uniform_bind_group =
                    create_uniform_bg(device, &self.uniform_bgl, &self.uniform_buffer);
            }
            queue.write_buffer(&self.uniform_buffer, 0, &self.uniform_staging);
        }
    }

    fn ensure_pipelines(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        blend_mode: UiLayerBlendMode,
    ) {
        if !self.blur_pipelines.contains_key(&color_format) {
            self.blur_pipelines.insert(
                color_format,
                build_fs_pipeline(
                    device,
                    FullscreenPipelineSpec {
                        layout: &self.pipeline_layout,
                        shader: &self.shader,
                        color_format,
                        fs_entry: "fs_blur_separable",
                        blend_mode: None,
                        stencil_test: false,
                    },
                ),
            );
        }
        let key = (color_format, blend_mode);
        if !self.composite_pipelines.contains_key(&key) {
            self.composite_pipelines.insert(
                key,
                build_fs_pipeline(
                    device,
                    FullscreenPipelineSpec {
                        layout: &self.pipeline_layout,
                        shader: &self.shader,
                        color_format,
                        fs_entry: "fs_composite",
                        blend_mode: Some(blend_mode),
                        stencil_test: false,
                    },
                ),
            );
        }
        if !self.composite_stencil_pipelines.contains_key(&key) {
            self.composite_stencil_pipelines.insert(
                key,
                build_fs_pipeline(
                    device,
                    FullscreenPipelineSpec {
                        layout: &self.pipeline_layout,
                        shader: &self.shader,
                        color_format,
                        fs_entry: "fs_composite",
                        blend_mode: Some(blend_mode),
                        stencil_test: true,
                    },
                ),
            );
        }
    }
}

fn mask_uniform_fields(spec: Option<SoftAlphaMaskSpec>) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let Some(mask) = spec else {
        return ([0.0; 4], [0.0; 4], [0.0; 4]);
    };
    let (r0, r1) = inv_affine_rows(mask.inv_xform);
    (
        r0,
        r1,
        [
            mask.width_px,
            mask.height_px,
            mask.feather_px,
            if mask.inverted { 1.0 } else { 0.0 },
        ],
    )
}
