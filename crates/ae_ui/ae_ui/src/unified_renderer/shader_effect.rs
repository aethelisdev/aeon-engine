// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parametric GPU UI post-process shader effect host (`U4.2b`) executing `Grayscale`, `Dissolve`,
//! `GlowPulse`, `WaveDistort`, `ChromaticAberration`, `OutlinePulse`, and `ColorRamp` passes
//! over isolated layer textures allocated by [`super::layer_composite::LayerCompositeHost`].

use std::collections::HashMap;
use std::num::NonZeroU64;

use ae_plugin_api::{UiRect, UiShaderEffect, UiShaderEffectKind};
use bytemuck::{Pod, Zeroable};

use super::pipeline::{align_up, create_gpu_buffer};

const INITIAL_EFFECT_UNIFORM_BYTES: u64 = 4096;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ShaderEffectUniforms {
    header: [f32; 4],
    metrics: [f32; 4],
    bounds_uv: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
}

/// Deferred parametric shader effect pass scheduled on `PopShaderEffect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiShaderEffectJob {
    /// Source pooled isolated layer rendered during the `PushShaderEffect` scope.
    pub source_layer_id: usize,
    /// Destination layer (`None` = main framebuffer).
    pub dst_layer_id: Option<usize>,
    /// Element bounds in logical coordinates for normalized effect UVs.
    pub bounds: UiRect,
    /// Group opacity applied when compositing effect output onto destination.
    pub composite_alpha: f32,
    /// Sanitized parametric shader effect descriptor.
    pub effect: UiShaderEffect,
    /// Optional enclosing physical scissor rectangle.
    pub dst_scissor: Option<[u32; 4]>,
    /// Optional enclosing hardware `stencil_ref` depth clipping effect output.
    pub dst_stencil_ref: Option<u32>,
}

/// Execution bindings passed to [`ShaderEffectHost::execute_job`].
pub(crate) struct ShaderEffectExec<'a> {
    pub color_format: wgpu::TextureFormat,
    pub job_index: usize,
    pub job: &'a UiShaderEffectJob,
    pub src_bg: &'a wgpu::BindGroup,
    pub dst_view: &'a wgpu::TextureView,
    pub dst_clear: Option<wgpu::Color>,
    pub stencil_view: Option<&'a wgpu::TextureView>,
}

/// Owns fullscreen shader effect pipelines and dynamic uniform storage.
pub struct ShaderEffectHost {
    uniform_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    stencil_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    uniform_buffer: wgpu::Buffer,
    uniform_capacity_bytes: u64,
    uniform_stride: u32,
    uniform_staging: Vec<u8>,
    uniform_bind_group: wgpu::BindGroup,
}

impl ShaderEffectHost {
    /// Creates layouts, shader module, and reusable dynamic uniform buffer.
    #[must_use]
    pub fn new(device: &wgpu::Device, ui_texture_bgl: &wgpu::BindGroupLayout) -> Self {
        let struct_size = std::mem::size_of::<ShaderEffectUniforms>() as u32;
        let align = device.limits().min_uniform_buffer_offset_alignment.max(64);
        let uniform_stride = align_up(struct_size, align);
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ae_ui_shader_effect_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(struct_size as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_shader_effect_pl"),
            bind_group_layouts: &[Some(&uniform_bgl), Some(ui_texture_bgl)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_shader_effect_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader_effect.wgsl").into()),
        });
        let uniform_buffer = create_gpu_buffer(
            device,
            "ae_ui_shader_effect_uniforms",
            INITIAL_EFFECT_UNIFORM_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_bind_group = create_effect_uniform_bg(device, &uniform_bgl, &uniform_buffer);

        Self {
            uniform_bgl,
            pipeline_layout,
            shader,
            pipelines: HashMap::with_capacity(2),
            stencil_pipelines: HashMap::with_capacity(2),
            uniform_buffer,
            uniform_capacity_bytes: INITIAL_EFFECT_UNIFORM_BYTES,
            uniform_stride,
            uniform_staging: Vec::with_capacity(INITIAL_EFFECT_UNIFORM_BYTES as usize),
            uniform_bind_group,
        }
    }

    /// Ensures pipelines and uploads packed uniforms for every scheduled shader effect job.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        color_format: wgpu::TextureFormat,
        target_size: [u32; 2],
        scale_factor: f32,
        jobs: &[UiShaderEffectJob],
    ) {
        if jobs.is_empty() {
            return;
        }
        self.ensure_pipeline(device, color_format, false);
        if jobs.iter().any(|j| j.dst_stencil_ref.is_some()) {
            self.ensure_pipeline(device, color_format, true);
        }

        let inv_w = (scale_factor / target_size[0].max(1) as f32).max(1e-6);
        let inv_h = (scale_factor / target_size[1].max(1) as f32).max(1e-6);
        let stride = self.uniform_stride as usize;
        let total_bytes = jobs.len() * stride;
        self.uniform_staging.resize(total_bytes, 0);

        for (idx, job) in jobs.iter().enumerate() {
            let fx = job.effect.sanitized();
            let uniform = ShaderEffectUniforms {
                header: [effect_kind_id(fx.kind), fx.amount, fx.speed, fx.time],
                metrics: [
                    fx.scale,
                    target_size[0].max(1) as f32,
                    target_size[1].max(1) as f32,
                    job.composite_alpha.clamp(0.0, 1.0),
                ],
                bounds_uv: [
                    job.bounds.min_x * inv_w,
                    job.bounds.min_y * inv_h,
                    job.bounds.max_x * inv_w,
                    job.bounds.max_y * inv_h,
                ],
                color: fx.color,
                params: fx.params,
            };
            let src = bytemuck::bytes_of(&uniform);
            let start = idx * stride;
            if let Some(slot) = self.uniform_staging.get_mut(start..start + src.len()) {
                slot.copy_from_slice(src);
            }
        }

        let req = total_bytes as u64;
        if req > self.uniform_capacity_bytes {
            self.uniform_capacity_bytes = req.next_power_of_two();
            self.uniform_buffer = create_gpu_buffer(
                device,
                "ae_ui_shader_effect_uniforms",
                self.uniform_capacity_bytes,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            self.uniform_bind_group =
                create_effect_uniform_bg(device, &self.uniform_bgl, &self.uniform_buffer);
        }
        queue.write_buffer(&self.uniform_buffer, 0, &self.uniform_staging);
    }

    /// Executes a single fullscreen shader effect composite pass.
    pub(crate) fn execute_job(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        exec: &ShaderEffectExec<'_>,
    ) {
        let use_stencil = exec.job.dst_stencil_ref.is_some() && exec.stencil_view.is_some();
        let pipeline = if use_stencil {
            self.stencil_pipelines.get(&exec.color_format)
        } else {
            self.pipelines.get(&exec.color_format)
        };
        let Some(pipeline) = pipeline else {
            return;
        };
        let depth_stencil_attachment = if use_stencil {
            exec.stencil_view
                .map(|view| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                })
        } else {
            None
        };
        let load = exec
            .dst_clear
            .map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ae_ui_shader_effect_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: exec.dst_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        if let Some(ref_val) = exec.job.dst_stencil_ref
            && use_stencil
        {
            pass.set_stencil_reference(ref_val);
        }
        let dyn_offset = (exec.job_index as u32).saturating_mul(self.uniform_stride);
        pass.set_bind_group(0, &self.uniform_bind_group, &[dyn_offset]);
        pass.set_bind_group(1, exec.src_bg, &[]);
        if let Some(sc) = exec.job.dst_scissor {
            pass.set_scissor_rect(sc[0], sc[1], sc[2], sc[3]);
        }
        pass.draw(0..3, 0..1);
    }

    fn ensure_pipeline(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        stencil_test: bool,
    ) {
        let map = if stencil_test {
            &mut self.stencil_pipelines
        } else {
            &mut self.pipelines
        };
        if map.contains_key(&color_format) {
            return;
        }
        let depth_stencil = stencil_test.then(|| {
            let face = wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Equal,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Keep,
            };
            wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState {
                    front: face,
                    back: face,
                    read_mask: 0xff,
                    write_mask: 0x00,
                },
                bias: wgpu::DepthBiasState::default(),
            }
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if stencil_test {
                "ae_ui_shader_effect_stencil_pipeline"
            } else {
                "ae_ui_shader_effect_pipeline"
            }),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        map.insert(color_format, pipeline);
    }
}

const fn effect_kind_id(kind: UiShaderEffectKind) -> f32 {
    match kind {
        UiShaderEffectKind::Grayscale => 0.0,
        UiShaderEffectKind::Dissolve => 1.0,
        UiShaderEffectKind::GlowPulse => 2.0,
        UiShaderEffectKind::WaveDistort => 3.0,
        UiShaderEffectKind::ChromaticAberration => 4.0,
        UiShaderEffectKind::OutlinePulse => 5.0,
        UiShaderEffectKind::ColorRamp => 6.0,
    }
}

fn create_effect_uniform_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ae_ui_shader_effect_uniform_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: NonZeroU64::new(std::mem::size_of::<ShaderEffectUniforms>() as u64),
            }),
        }],
    })
}
