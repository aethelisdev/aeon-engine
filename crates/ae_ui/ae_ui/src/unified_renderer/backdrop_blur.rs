// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared downsampled Dual-Kawase backdrop blur pyramid and pooled GPU capture targets (`U4.1c`).
//!
//! Copies the underlying scene/UI target once per shared capture epoch and executes a
//! configurable `1..=3` iteration Dual-Kawase downsample + upsample chain whose final half-res
//! texture is bound directly into [`super::renderer::UnifiedUiRenderer`] for all consecutive
//! unoccluded blur panels.

use std::collections::HashMap;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct KawaseUniforms {
    texel_size: [f32; 2],
    offset: f32,
    _pad: f32,
}

/// Planned shared backdrop blur capture entry consumed between pass slices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiBackdropCapturePlan {
    /// Capture slot index within the current frame (`0..K`).
    pub capture_index: usize,
    /// Clamped effective blur radius in logical pixels resolved via [`ae_ui_core::UiQualityProfile`].
    pub max_effective_radius: f32,
}

struct MipLevelSurface {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    src_bind_group: wgpu::BindGroup,
    extent: [u32; 2],
}

struct BlurCaptureSlot {
    format: wgpu::TextureFormat,
    extent: [u32; 2],
    full_copy_tex: wgpu::Texture,
    full_copy_bind_group: wgpu::BindGroup,
    down_levels: [MipLevelSurface; 3],
    up_mid: MipLevelSurface,
    up_final: MipLevelSurface,
    has_blur: bool,
    step_range: std::ops::Range<usize>,
}

struct CaptureStep {
    src_tex_bg_kind: SrcTexRef,
    dst_kind: DstTexRef,
    is_upsample: bool,
    src_extent: [u32; 2],
    offset: f32,
}

#[derive(Clone, Copy)]
enum SrcTexRef {
    FullCopy,
    Down(usize),
    UpMid,
}

#[derive(Clone, Copy)]
enum DstTexRef {
    Down(usize),
    UpMid,
    UpFinal,
}

/// Owns pooled Dual-Kawase blur pyramids, pipelines, and uniform ring buffers.
pub struct UiBackdropBlurHost {
    sampler: wgpu::Sampler,
    uniform_bgl: wgpu::BindGroupLayout,
    source_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    downsample_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    upsample_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    uniform_buffer: wgpu::Buffer,
    uniform_capacity_bytes: u64,
    uniform_stride: u32,
    uniform_bind_group: wgpu::BindGroup,
    uniform_staging: Vec<u8>,
    captures: Vec<BlurCaptureSlot>,
    step_plan: Vec<CaptureStep>,
}

impl UiBackdropBlurHost {
    /// Allocates reusable Dual-Kawase pipelines, layouts, and dynamic uniform buffer.
    #[must_use]
    pub fn new(device: &wgpu::Device, ui_texture_bgl: &wgpu::BindGroupLayout) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ae_ui_kawase_linear_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let uniform_size = NonZeroU64::new(std::mem::size_of::<KawaseUniforms>() as u64);
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ae_ui_kawase_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: uniform_size,
                },
                count: None,
            }],
        });

        let source_bgl = ui_texture_bgl.clone();
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_kawase_pipeline_layout"),
            bind_group_layouts: &[Some(&uniform_bgl), Some(&source_bgl)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_kawase_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("kawase_blur.wgsl").into()),
        });

        let align = device.limits().min_uniform_buffer_offset_alignment.max(32);
        let uniform_stride = align_up(std::mem::size_of::<KawaseUniforms>() as u32, align);
        let initial_bytes = u64::from(uniform_stride) * 32;
        let uniform_buffer = create_uniform_buffer(device, initial_bytes);
        let uniform_bind_group = create_uniform_bg(device, &uniform_bgl, &uniform_buffer);

        Self {
            sampler,
            uniform_bgl,
            source_bgl,
            pipeline_layout,
            shader,
            downsample_pipelines: HashMap::with_capacity(2),
            upsample_pipelines: HashMap::with_capacity(2),
            uniform_buffer,
            uniform_capacity_bytes: initial_bytes,
            uniform_stride,
            uniform_bind_group,
            uniform_staging: Vec::with_capacity(initial_bytes as usize),
            captures: Vec::with_capacity(2),
            step_plan: Vec::with_capacity(32),
        }
    }

    /// Returns the `@group(1)` bind group of the blurred (or unblurred copy when radius is 0) output.
    #[must_use]
    pub fn capture_bind_group(&self, capture_index: usize) -> Option<&wgpu::BindGroup> {
        self.captures.get(capture_index).map(|c| {
            if c.has_blur {
                &c.up_final.src_bind_group
            } else {
                &c.full_copy_bind_group
            }
        })
    }

    /// Ensures pipelines and pyramid textures exist for all planned captures matching `(format, extent)`.
    ///
    /// Returns the total Dual-Kawase GPU pass count prepared across all active captures.
    pub fn prepare_captures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        extent: [u32; 2],
        captures: &[UiBackdropCapturePlan],
        iterations: u32,
    ) -> usize {
        self.step_plan.clear();
        if captures.is_empty() {
            return 0;
        }
        let safe_extent = [extent[0].max(2), extent[1].max(2)];
        self.ensure_pipelines(device, format);

        while self.captures.len() < captures.len() {
            self.captures.push(create_capture_slot(
                device,
                &self.source_bgl,
                &self.sampler,
                format,
                safe_extent,
            ));
        }
        for slot in &mut self.captures[..captures.len()] {
            if slot.format != format || slot.extent != safe_extent {
                *slot = create_capture_slot(
                    device,
                    &self.source_bgl,
                    &self.sampler,
                    format,
                    safe_extent,
                );
            }
        }

        let clamped_iters = iterations.clamp(1, 3) as usize;
        for cap in captures {
            let slot = &mut self.captures[cap.capture_index];
            let step_start = self.step_plan.len();
            if cap.max_effective_radius > 0.0 && iterations > 0 {
                let radius_norm = (cap.max_effective_radius / 12.0).clamp(0.5, 4.0);
                append_capture_steps(slot, clamped_iters, radius_norm, &mut self.step_plan);
                slot.has_blur = true;
            } else {
                slot.has_blur = false;
            }
            slot.step_range = step_start..self.step_plan.len();
        }

        self.upload_uniform_steps(device, queue);
        self.step_plan.len()
    }

    /// Encodes the texture copy + Dual-Kawase downsample/upsample chain for `capture_index`.
    pub fn encode_capture_passes(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        src_texture: &wgpu::Texture,
        format: wgpu::TextureFormat,
        capture_index: usize,
        _iterations: u32,
    ) {
        let Some(slot) = self.captures.get(capture_index) else {
            return;
        };
        let (Some(down_pipe), Some(up_pipe)) = (
            self.downsample_pipelines.get(&format),
            self.upsample_pipelines.get(&format),
        ) else {
            return;
        };

        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: src_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &slot.full_copy_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: slot.extent[0],
                height: slot.extent[1],
                depth_or_array_layers: 1,
            },
        );

        let start = slot.step_range.start;
        let end = slot.step_range.end.min(self.step_plan.len());
        for (step_idx, step) in self.step_plan[start..end].iter().enumerate() {
            let global_step = start + step_idx;
            let dyn_offset = (global_step as u32).saturating_mul(self.uniform_stride);
            let src_bg = match step.src_tex_bg_kind {
                SrcTexRef::FullCopy => &slot.full_copy_bind_group,
                SrcTexRef::Down(i) => &slot.down_levels[i].src_bind_group,
                SrcTexRef::UpMid => &slot.up_mid.src_bind_group,
            };
            let dst_view = match step.dst_kind {
                DstTexRef::Down(i) => &slot.down_levels[i].view,
                DstTexRef::UpMid => &slot.up_mid.view,
                DstTexRef::UpFinal => &slot.up_final.view,
            };
            let pipeline = if step.is_upsample { up_pipe } else { down_pipe };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if step.is_upsample {
                    "ae_ui_kawase_upsample"
                } else {
                    "ae_ui_kawase_downsample"
                }),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[dyn_offset]);
            pass.set_bind_group(1, src_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn ensure_pipelines(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if !self.downsample_pipelines.contains_key(&format) {
            let p = create_kawase_pipeline(
                device,
                &self.pipeline_layout,
                &self.shader,
                format,
                "fs_downsample",
            );
            self.downsample_pipelines.insert(format, p);
        }
        if !self.upsample_pipelines.contains_key(&format) {
            let p = create_kawase_pipeline(
                device,
                &self.pipeline_layout,
                &self.shader,
                format,
                "fs_upsample",
            );
            self.upsample_pipelines.insert(format, p);
        }
    }

    fn upload_uniform_steps(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let stride = self.uniform_stride as usize;
        let total = self.step_plan.len() * stride;
        if total == 0 {
            return;
        }
        self.uniform_staging.resize(total, 0);
        for (idx, step) in self.step_plan.iter().enumerate() {
            let u = KawaseUniforms {
                texel_size: [
                    1.0 / (step.src_extent[0].max(1) as f32),
                    1.0 / (step.src_extent[1].max(1) as f32),
                ],
                offset: step.offset,
                _pad: 0.0,
            };
            let bytes = bytemuck::bytes_of(&u);
            let dst_off = idx * stride;
            if let Some(dst) = self.uniform_staging.get_mut(dst_off..dst_off + bytes.len()) {
                dst.copy_from_slice(bytes);
            }
        }
        let req = total as u64;
        if req > self.uniform_capacity_bytes {
            self.uniform_capacity_bytes = req.next_power_of_two();
            self.uniform_buffer = create_uniform_buffer(device, self.uniform_capacity_bytes);
            self.uniform_bind_group =
                create_uniform_bg(device, &self.uniform_bgl, &self.uniform_buffer);
        }
        queue.write_buffer(&self.uniform_buffer, 0, &self.uniform_staging);
    }
}

fn append_capture_steps(
    slot: &BlurCaptureSlot,
    iters: usize,
    radius_norm: f32,
    out: &mut Vec<CaptureStep>,
) {
    out.push(CaptureStep {
        src_tex_bg_kind: SrcTexRef::FullCopy,
        dst_kind: DstTexRef::Down(0),
        is_upsample: false,
        src_extent: slot.extent,
        offset: radius_norm,
    });
    if iters == 1 {
        out.push(CaptureStep {
            src_tex_bg_kind: SrcTexRef::Down(0),
            dst_kind: DstTexRef::UpFinal,
            is_upsample: true,
            src_extent: slot.down_levels[0].extent,
            offset: radius_norm,
        });
        return;
    }
    out.push(CaptureStep {
        src_tex_bg_kind: SrcTexRef::Down(0),
        dst_kind: DstTexRef::Down(1),
        is_upsample: false,
        src_extent: slot.down_levels[0].extent,
        offset: radius_norm * 1.25,
    });
    if iters == 2 {
        out.push(CaptureStep {
            src_tex_bg_kind: SrcTexRef::Down(1),
            dst_kind: DstTexRef::UpMid,
            is_upsample: true,
            src_extent: slot.down_levels[1].extent,
            offset: radius_norm * 1.25,
        });
        out.push(CaptureStep {
            src_tex_bg_kind: SrcTexRef::UpMid,
            dst_kind: DstTexRef::UpFinal,
            is_upsample: true,
            src_extent: slot.up_mid.extent,
            offset: radius_norm,
        });
        return;
    }
    out.push(CaptureStep {
        src_tex_bg_kind: SrcTexRef::Down(1),
        dst_kind: DstTexRef::Down(2),
        is_upsample: false,
        src_extent: slot.down_levels[1].extent,
        offset: radius_norm * 1.5,
    });
    out.push(CaptureStep {
        src_tex_bg_kind: SrcTexRef::Down(2),
        dst_kind: DstTexRef::UpMid,
        is_upsample: true,
        src_extent: slot.down_levels[2].extent,
        offset: radius_norm * 1.5,
    });
    out.push(CaptureStep {
        src_tex_bg_kind: SrcTexRef::UpMid,
        dst_kind: DstTexRef::UpFinal,
        is_upsample: true,
        src_extent: slot.up_mid.extent,
        offset: radius_norm,
    });
}

fn create_capture_slot(
    device: &wgpu::Device,
    source_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    extent: [u32; 2],
) -> BlurCaptureSlot {
    let full_copy_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ae_ui_backdrop_full_copy"),
        size: wgpu::Extent3d {
            width: extent[0],
            height: extent[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let full_view = full_copy_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let full_copy_bind_group = make_tex_bg(device, source_bgl, &full_view, sampler);

    let e1 = [(extent[0] / 2).max(1), (extent[1] / 2).max(1)];
    let e2 = [(e1[0] / 2).max(1), (e1[1] / 2).max(1)];
    let e3 = [(e2[0] / 2).max(1), (e2[1] / 2).max(1)];

    BlurCaptureSlot {
        format,
        extent,
        full_copy_tex,
        full_copy_bind_group,
        down_levels: [
            make_mip(device, source_bgl, sampler, format, e1, "ae_ui_blur_d0"),
            make_mip(device, source_bgl, sampler, format, e2, "ae_ui_blur_d1"),
            make_mip(device, source_bgl, sampler, format, e3, "ae_ui_blur_d2"),
        ],
        up_mid: make_mip(device, source_bgl, sampler, format, e2, "ae_ui_blur_u_mid"),
        up_final: make_mip(
            device,
            source_bgl,
            sampler,
            format,
            e1,
            "ae_ui_blur_u_final",
        ),
        has_blur: false,
        step_range: 0..0,
    }
}

fn make_mip(
    device: &wgpu::Device,
    source_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    extent: [u32; 2],
    label: &str,
) -> MipLevelSurface {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: extent[0],
            height: extent[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let src_bind_group = make_tex_bg(device, source_bgl, &view, sampler);
    MipLevelSurface {
        _texture: tex,
        view,
        src_bind_group,
        extent,
    }
}

fn make_tex_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ae_ui_kawase_tex_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn create_kawase_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    entry: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

const fn align_up(v: u32, a: u32) -> u32 {
    if a == 0 {
        return v;
    }
    let rem = v % a;
    if rem == 0 { v } else { v + (a - rem) }
}

fn create_uniform_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ae_ui_kawase_uniforms"),
        size: size.max(32),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_uniform_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let min_size = NonZeroU64::new(std::mem::size_of::<KawaseUniforms>() as u64);
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ae_ui_kawase_uniform_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: min_size,
            }),
        }],
    })
}
