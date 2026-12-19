// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Analytical GPU renderer for `U4.2b` multi-stop gradients (`Linear`/`Radial`/`Conic`),
//! gradient-filled text runs (hinted bitmap + MTSDF), outer box shadows, glows, and inset shadows.

use std::collections::HashMap;
use std::num::NonZeroU64;

use ae_plugin_api::{MAX_GRADIENT_STOPS, UiGradient, UiGradientKind};
use bytemuck::{Pod, Zeroable, cast_slice};

use super::pipeline::{UiPassUniforms, align_up, create_gpu_buffer};

const INITIAL_VERTEX_BYTES: u64 = 16 * 1024;
const INITIAL_INDEX_BYTES: u64 = 8 * 1024;
const INITIAL_UNIFORM_BYTES: u64 = 8 * 1024;

/// Pipeline variant matched against the enclosing pass attachment configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaintPipelineVariant {
    /// Standard screen-space overlay without depth/stencil attachment.
    Overlay,
    /// `WorldSpace` overlay comparing against read-only `Depth32Float`.
    WorldDepth,
    /// Overlay comparing strictly against hardware `Depth24PlusStencil8` `stencil_ref`.
    OverlayStencilDraw,
}

/// Per-vertex attribute layout consumed by `paint_effects.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct PaintVertex {
    /// Canvas-space transformed position `[x, y]`.
    pub pos: [f32; 2],
    /// Atlas UV coordinates for gradient text runs (`[0, 0]` for quads/shadows).
    pub uv: [f32; 2],
    /// Position relative to the unrotated host element center for SDF evaluation.
    pub local_pos: [f32; 2],
    /// Normalized `[0..1]` coordinates across the gradient bounds.
    pub grad_uv: [f32; 2],
    /// `[glyph_mode, 0.0, glyph_alpha, 0.0]` (`-1.0` MTSDF fill, `-2.0` MTSDF shadow, `0.0` bitmap).
    pub glyph_meta: [f32; 4],
    /// Outline color (MTSDF fill) or shadow tint (MTSDF shadow pass).
    pub outline_color: [f32; 4],
    /// `[unit_range_x, unit_range_y, outline_or_dilate, softness]` for MTSDF text.
    pub sdf_params: [f32; 4],
}

const PAINT_VERTEX_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x2,
    3 => Float32x2,
    4 => Float32x4,
    5 => Float32x4,
    6 => Float32x4
];

impl PaintVertex {
    /// Vertex buffer layout matching `PaintVertexIn` inside `paint_effects.wgsl`.
    pub const BUFFER_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &PAINT_VERTEX_ATTRS,
    };
}

/// Dynamic-offset GPU uniform payload consumed by `paint_effects.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct UiPaintUniforms {
    /// Active projection/world matrix copied from the enclosing pass slice.
    pub view_proj: [[f32; 4]; 4],
    /// Active analytical SDF mask inverse row 0 entries.
    pub mask_inv_row0: [[f32; 4]; 4],
    /// Active analytical SDF mask inverse row 1 entries.
    pub mask_inv_row1: [[f32; 4]; 4],
    /// Active analytical SDF mask shapes.
    pub mask_shape: [[f32; 4]; 4],
    /// Active analytical SDF mask metadata `[count, alpha_thresh, inverted, 0]`.
    pub mask_meta: [f32; 4],
    /// `[paint_mode, corner_radius, border_width, stop_count]`.
    pub mode_params: [f32; 4],
    /// `[host_half_w, host_half_h, blur_radius, spread]`.
    pub box_params: [f32; 4],
    /// `[offset_x, offset_y, grad_kind, grad_angle_rad]`.
    pub grad_params: [f32; 4],
    /// `[center_u, center_v, radial_radius, aspect_w_over_h]`.
    pub grad_center: [f32; 4],
    /// Gradient stop offsets `0..4`.
    pub stop_offsets_0: [f32; 4],
    /// Gradient stop offsets `4..8`.
    pub stop_offsets_1: [f32; 4],
    /// Gradient linear RGBA colors for stops `0..8`.
    pub stop_colors: [[f32; 4]; MAX_GRADIENT_STOPS],
    /// Border stroke RGBA for `GradientQuad`.
    pub border_color: [f32; 4],
    /// Shadow/glow tint RGBA for `BoxShadow` and inset shadows.
    pub shadow_color: [f32; 4],
}

/// Packed draw command scheduled via `UiPlanStep::PaintBatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiPaintDraw {
    /// Target isolated layer slot (`None` = main framebuffer).
    pub target_layer_id: Option<usize>,
    /// True when targeting a `WorldSpace` depth-tested pass.
    pub depth_test: bool,
    /// Optional hardware `stencil_ref` depth clipping this paint draw.
    pub dst_stencil_ref: Option<u32>,
    /// Texture slot bound at `@group(1)` (`WHITE` for quads/shadows, atlas for gradient text).
    pub texture_index: u32,
    /// Index into `paint_uniforms`.
    pub uniform_index: u32,
    /// Optional physical scissor rectangle `[x, y, w, h]`.
    pub scissor_rect: Option<[u32; 4]>,
    /// First index in `paint_indices`.
    pub index_start: u32,
    /// Index count submitted by this draw call.
    pub index_count: u32,
}

/// Encodes a [`UiGradient`] into the uniform slots expected by `paint_effects.wgsl`.
pub(crate) fn pack_gradient_fields(
    gradient: &UiGradient,
    aspect_w_over_h: f32,
    uniform: &mut UiPaintUniforms,
) {
    let clean = gradient.sanitized();
    match clean.kind {
        UiGradientKind::Linear { angle_deg } => {
            uniform.grad_params = [0.0, 0.0, 0.0, angle_deg.to_radians()];
            uniform.grad_center = [0.5, 0.5, 1.0, aspect_w_over_h.max(1e-4)];
        }
        UiGradientKind::Radial { center, radius } => {
            uniform.grad_params = [0.0, 0.0, 1.0, 0.0];
            uniform.grad_center = [
                center[0],
                center[1],
                radius.max(1e-3),
                aspect_w_over_h.max(1e-4),
            ];
        }
        UiGradientKind::Conic {
            center,
            start_angle_deg,
        } => {
            uniform.grad_params = [0.0, 0.0, 2.0, start_angle_deg.to_radians()];
            uniform.grad_center = [center[0], center[1], 1.0, aspect_w_over_h.max(1e-4)];
        }
    }
    let count = clean.stops.len().min(MAX_GRADIENT_STOPS);
    uniform.mode_params[3] = count.max(1) as f32;
    uniform.stop_offsets_0 = [0.0; 4];
    uniform.stop_offsets_1 = [1.0; 4];
    uniform.stop_colors = [[1.0; 4]; MAX_GRADIENT_STOPS];
    for (idx, stop) in clean.stops.iter().take(MAX_GRADIENT_STOPS).enumerate() {
        if idx < 4 {
            uniform.stop_offsets_0[idx] = stop.offset;
        } else {
            uniform.stop_offsets_1[idx - 4] = stop.offset;
        }
        uniform.stop_colors[idx] = stop.color;
    }
}

/// Copies the active projection and analytical SDF mask stack from [`UiPassUniforms`].
pub(crate) const fn paint_uniform_from_pass(pass: &UiPassUniforms, mode: f32) -> UiPaintUniforms {
    UiPaintUniforms {
        view_proj: pass.view_proj,
        mask_inv_row0: pass.mask_inv_row0,
        mask_inv_row1: pass.mask_inv_row1,
        mask_shape: pass.mask_shape,
        mask_meta: [pass.mask_meta[0], pass.mask_meta[1], pass.mask_meta[2], 0.0],
        mode_params: [mode, 0.0, 0.0, 1.0],
        box_params: [0.0; 4],
        grad_params: [0.0; 4],
        grad_center: [0.5, 0.5, 1.0, 1.0],
        stop_offsets_0: [0.0; 4],
        stop_offsets_1: [1.0; 4],
        stop_colors: [[1.0; 4]; MAX_GRADIENT_STOPS],
        border_color: [0.0; 4],
        shadow_color: [0.0; 4],
    }
}

/// Frame geometry, uniforms, and draw commands forwarded to [`PaintEffectsHost::prepare`].
pub(crate) struct PaintPrepareSpec<'a> {
    pub color_format: wgpu::TextureFormat,
    pub vertices: &'a [PaintVertex],
    pub indices: &'a [u32],
    pub uniforms: &'a [UiPaintUniforms],
    pub draws: &'a [UiPaintDraw],
}

/// Execution context passed to [`PaintEffectsHost::execute_batch`].
pub(crate) struct PaintBatchExec<'a> {
    pub color_format: wgpu::TextureFormat,
    pub dst_view: &'a wgpu::TextureView,
    pub color_load: wgpu::LoadOp<wgpu::Color>,
    pub depth_view: Option<&'a wgpu::TextureView>,
    pub stencil_view: Option<&'a wgpu::TextureView>,
    pub full_extent: [u32; 2],
    pub draws: &'a [UiPaintDraw],
    pub resolve_texture_bg: &'a dyn Fn(u32) -> &'a wgpu::BindGroup,
}

/// Owns dynamic GPU buffers and compiled pipelines for analytical gradient, shadow, and glow passes.
pub struct PaintEffectsHost {
    uniform_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    pipelines: HashMap<(wgpu::TextureFormat, PaintPipelineVariant), wgpu::RenderPipeline>,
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

impl PaintEffectsHost {
    /// Allocates shader module, bind-group layouts, and reusable dynamic buffers.
    #[must_use]
    pub fn new(device: &wgpu::Device, ui_texture_bgl: &wgpu::BindGroupLayout) -> Self {
        let struct_size = std::mem::size_of::<UiPaintUniforms>() as u32;
        let align = device.limits().min_uniform_buffer_offset_alignment.max(64);
        let uniform_stride = align_up(struct_size, align);
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ae_ui_paint_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(struct_size as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_paint_pipeline_layout"),
            bind_group_layouts: &[Some(&uniform_bgl), Some(ui_texture_bgl)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_paint_effects_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("paint_effects.wgsl").into()),
        });
        let vertex_buffer = create_gpu_buffer(
            device,
            "ae_ui_paint_vertices",
            INITIAL_VERTEX_BYTES,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let index_buffer = create_gpu_buffer(
            device,
            "ae_ui_paint_indices",
            INITIAL_INDEX_BYTES,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_buffer = create_gpu_buffer(
            device,
            "ae_ui_paint_uniforms",
            INITIAL_UNIFORM_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_bind_group = create_paint_uniform_bg(device, &uniform_bgl, &uniform_buffer);

        Self {
            uniform_bgl,
            pipeline_layout,
            shader,
            pipelines: HashMap::with_capacity(4),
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

    /// Ensures required pipelines exist and uploads geometry + uniforms for the current frame.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        spec: PaintPrepareSpec<'_>,
    ) {
        if spec.draws.is_empty() {
            return;
        }
        for draw in spec.draws {
            let variant = if draw.dst_stencil_ref.is_some() {
                PaintPipelineVariant::OverlayStencilDraw
            } else if draw.depth_test {
                PaintPipelineVariant::WorldDepth
            } else {
                PaintPipelineVariant::Overlay
            };
            self.ensure_variant(device, spec.color_format, variant);
        }
        self.upload_buffers(device, queue, spec.vertices, spec.indices, spec.uniforms);
    }

    /// Records a contiguous batch of analytical paint draws inside a `LoadOp::Load` pass.
    pub(crate) fn execute_batch(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        exec: &PaintBatchExec<'_>,
    ) {
        let Some(first) = exec.draws.first() else {
            return;
        };
        let use_stencil = first.dst_stencil_ref.is_some() && exec.stencil_view.is_some();
        let use_depth = !use_stencil && first.depth_test && exec.depth_view.is_some();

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
            label: Some("ae_ui_paint_effects_pass"),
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

        let mut active_variant: Option<PaintPipelineVariant> = None;
        let mut active_stencil: u32 = u32::MAX;
        let mut active_uniform: u32 = u32::MAX;
        let mut active_tex: u32 = u32::MAX;
        let mut active_scissor = [u32::MAX; 4];

        for draw in exec.draws {
            let (variant, needed_ref) = if use_stencil {
                (
                    PaintPipelineVariant::OverlayStencilDraw,
                    draw.dst_stencil_ref,
                )
            } else if use_depth {
                (PaintPipelineVariant::WorldDepth, None)
            } else {
                (PaintPipelineVariant::Overlay, None)
            };
            if active_variant != Some(variant) {
                let Some(pipeline) = self.pipelines.get(&(exec.color_format, variant)) else {
                    continue;
                };
                pass.set_pipeline(pipeline);
                active_variant = Some(variant);
            }
            if let Some(ref_val) = needed_ref
                && active_stencil != ref_val
            {
                pass.set_stencil_reference(ref_val);
                active_stencil = ref_val;
            }
            if active_uniform != draw.uniform_index {
                let dyn_offset = draw.uniform_index.saturating_mul(self.uniform_stride);
                pass.set_bind_group(0, &self.uniform_bind_group, &[dyn_offset]);
                active_uniform = draw.uniform_index;
            }
            if active_tex != draw.texture_index {
                pass.set_bind_group(1, (exec.resolve_texture_bg)(draw.texture_index), &[]);
                active_tex = draw.texture_index;
            }
            let scissor =
                draw.scissor_rect
                    .unwrap_or([0, 0, exec.full_extent[0], exec.full_extent[1]]);
            if scissor != active_scissor {
                pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                active_scissor = scissor;
            }
            let end = draw.index_start.saturating_add(draw.index_count);
            pass.draw_indexed(draw.index_start..end, 0, 0..1);
        }
    }

    fn ensure_variant(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        variant: PaintPipelineVariant,
    ) {
        let key = (color_format, variant);
        if self.pipelines.contains_key(&key) {
            return;
        }
        let depth_stencil = match variant {
            PaintPipelineVariant::Overlay => None,
            PaintPipelineVariant::WorldDepth => Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            PaintPipelineVariant::OverlayStencilDraw => {
                let face = wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                };
                Some(wgpu::DepthStencilState {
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
                })
            }
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ae_ui_paint_effects_pipeline"),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(PaintVertex::BUFFER_LAYOUT)],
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
        self.pipelines.insert(key, pipeline);
    }

    fn upload_buffers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vertices: &[PaintVertex],
        indices: &[u32],
        uniforms: &[UiPaintUniforms],
    ) {
        if !vertices.is_empty() {
            let vbytes = cast_slice::<PaintVertex, u8>(vertices);
            let req = vbytes.len() as u64;
            if req > self.vertex_capacity_bytes {
                self.vertex_capacity_bytes = req.next_power_of_two();
                self.vertex_buffer = create_gpu_buffer(
                    device,
                    "ae_ui_paint_vertices",
                    self.vertex_capacity_bytes,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                );
            }
            queue.write_buffer(&self.vertex_buffer, 0, vbytes);
        }
        if !indices.is_empty() {
            let ibytes = cast_slice::<u32, u8>(indices);
            let req = ibytes.len() as u64;
            if req > self.index_capacity_bytes {
                self.index_capacity_bytes = req.next_power_of_two();
                self.index_buffer = create_gpu_buffer(
                    device,
                    "ae_ui_paint_indices",
                    self.index_capacity_bytes,
                    wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                );
            }
            queue.write_buffer(&self.index_buffer, 0, ibytes);
        }
        if !uniforms.is_empty() {
            let stride = self.uniform_stride as usize;
            let total_bytes = uniforms.len() * stride;
            self.uniform_staging.resize(total_bytes, 0);
            for (idx, u) in uniforms.iter().enumerate() {
                let src = bytemuck::bytes_of(u);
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
                    "ae_ui_paint_uniforms",
                    self.uniform_capacity_bytes,
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                self.uniform_bind_group =
                    create_paint_uniform_bg(device, &self.uniform_bgl, &self.uniform_buffer);
            }
            queue.write_buffer(&self.uniform_buffer, 0, &self.uniform_staging);
        }
    }
}

fn create_paint_uniform_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ae_ui_paint_uniform_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: NonZeroU64::new(std::mem::size_of::<UiPaintUniforms>() as u64),
            }),
        }],
    })
}
