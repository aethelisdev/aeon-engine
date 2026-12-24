// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU render pipeline cache and bind-group layouts for [`crate::unified_renderer::renderer::UnifiedUiRenderer`].
//!
//! Compiles the unified premultiplied-alpha SDF and textured/glyph WGSL shader once and caches
//! target-format / depth-test / stencil-role pipeline variants cleanly without runtime lock contention.

use std::collections::HashMap;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};

use crate::unified_renderer::pass_plan::UiVertex;

/// Pipeline rasterizer and depth/stencil attachment configuration variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPipelineVariant {
    /// Standard screen-space overlay without hardware depth/stencil attachment.
    Overlay,
    /// 3D `WorldSpace` pass using read-only `Depth32Float` depth testing.
    WorldDepth,
    /// Stencil-backed overlay color draw comparing `stencil == stencil_ref` (`Keep`).
    OverlayStencilDraw,
    /// Stencil-backed overlay color draw passing everywhere (`Always`, used when `stencil_ref == 0`).
    OverlayStencilDrawUnmasked,
    /// Stencil mask push pass (`ColorWrites::empty()`, `CompareFunction::Equal`, `IncrementClamp`).
    OverlayStencilPush,
    /// Stencil mask pop pass (`ColorWrites::empty()`, `CompareFunction::Equal`, `DecrementClamp`).
    OverlayStencilPop,
}

/// Uniform payload bound at `@group(0) @binding(0)` via dynamic offsets for each draw batch.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct UiPassUniforms {
    /// Column-major 4x4 projection/world matrix transforming UI vertices to clip space.
    pub view_proj: [[f32; 4]; 4],
    /// Inverse 2D affine rows `(a, b, tx, 0)` mapping logical positions into mask-local coords.
    pub mask_inv_row0: [[f32; 4]; 4],
    /// Inverse 2D affine rows `(c, d, ty, 0)` mapping logical positions into mask-local coords.
    pub mask_inv_row1: [[f32; 4]; 4],
    /// Per-mask `[half_w, half_h, corner_radius, kind]` (`0` Rect, `1` RoundedRect, `2` Circle).
    pub mask_shape: [[f32; 4]; 4],
    /// `[active_sdf_count, alpha_threshold, inverted_flag, mode_flag]` (`0` Color, `1` StencilSdf, `2` StencilAlphaTex).
    pub mask_meta: [f32; 4],
    /// Row 0 of sRGB-to-target gamut conversion matrix (padded to `vec4`).
    pub gamut_row0: [f32; 4],
    /// Row 1 of sRGB-to-target gamut conversion matrix (padded to `vec4`).
    pub gamut_row1: [f32; 4],
    /// Row 2 of sRGB-to-target gamut conversion matrix (padded to `vec4`).
    pub gamut_row2: [f32; 4],
    /// `[paper_white_scale, hdr_mode_flag, 0.0, 0.0]` (`0` SDR, `1` Linear/scRGB, `2` PQ).
    pub hdr_params: [f32; 4],
}

/// Caches compiled `wgpu::RenderPipeline` variants per `(TextureFormat, UiPipelineVariant)` pair.
///
/// Owns both bind-group layouts (dynamic-offset batch uniforms at group 0 and sampled texture
/// slots at group 1) so texture registries and renderers share matching layout contracts.
pub struct UiShaderPipelines {
    uniform_bind_group_layout: wgpu::BindGroupLayout,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader_module: wgpu::ShaderModule,
    pipelines: HashMap<(wgpu::TextureFormat, UiPipelineVariant), wgpu::RenderPipeline>,
    bindless_pipeline_layout: Option<wgpu::PipelineLayout>,
    bindless_shader_module: Option<wgpu::ShaderModule>,
    bindless_pipelines: HashMap<(wgpu::TextureFormat, UiPipelineVariant), wgpu::RenderPipeline>,
}

impl UiShaderPipelines {
    /// Creates the shader module and bind-group layouts for unified UI rendering.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let uniform_size = NonZeroU64::new(std::mem::size_of::<UiPassUniforms>() as u64);
        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ae_ui_pass_uniform_bgl"),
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

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ae_ui_texture_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_unified_pipeline_layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_unified_shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/common_sdf.wgsl"),
                    include_str!("../shaders/bindings_single.wgsl"),
                    include_str!("../shaders/shader.wgsl")
                )
                .into(),
            ),
        });

        Self {
            uniform_bind_group_layout,
            texture_bind_group_layout,
            pipeline_layout,
            shader_module,
            pipelines: HashMap::with_capacity(8),
            bindless_pipeline_layout: None,
            bindless_shader_module: None,
            bindless_pipelines: HashMap::new(),
        }
    }

    /// Enables the optional `TEXTURE_BINDING_ARRAY` bindless WGSL shader variant sharing
    /// `common_sdf.wgsl` and `shader.wgsl` with the standard single-texture path.
    pub fn enable_bindless(
        &mut self,
        device: &wgpu::Device,
        bindless_layout: &wgpu::BindGroupLayout,
    ) {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ae_ui_unified_bindless_pipeline_layout"),
            bind_group_layouts: &[Some(&self.uniform_bind_group_layout), Some(bindless_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ae_ui_unified_bindless_shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/common_sdf.wgsl"),
                    include_str!("../shaders/bindings_bindless.wgsl"),
                    include_str!("../shaders/shader.wgsl")
                )
                .into(),
            ),
        });
        self.bindless_pipeline_layout = Some(layout);
        self.bindless_shader_module = Some(shader);
    }

    /// Returns the `@group(0)` dynamic-offset uniform bind-group layout.
    #[must_use]
    pub const fn uniform_bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.uniform_bind_group_layout
    }

    /// Returns the `@group(1)` texture + sampler bind-group layout.
    #[must_use]
    pub const fn texture_bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.texture_bind_group_layout
    }

    /// Ensures a specific [`UiPipelineVariant`] exists for `color_format` prior to encoding.
    pub fn ensure_variant(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        variant: UiPipelineVariant,
    ) {
        let key = (color_format, variant);
        if !self.pipelines.contains_key(&key) {
            let pipeline = build_pipeline(
                device,
                &self.pipeline_layout,
                &self.shader_module,
                color_format,
                variant,
            );
            self.pipelines.insert(key, pipeline);
        }
        if let (Some(bl_layout), Some(bl_shader)) = (
            self.bindless_pipeline_layout.as_ref(),
            self.bindless_shader_module.as_ref(),
        ) && !self.bindless_pipelines.contains_key(&key)
        {
            let pipeline = build_pipeline(device, bl_layout, bl_shader, color_format, variant);
            self.bindless_pipelines.insert(key, pipeline);
        }
    }

    /// Retrieves a compiled bindless pipeline matching `(color_format, variant)` when enabled.
    #[must_use]
    pub fn get_bindless_variant(
        &self,
        color_format: wgpu::TextureFormat,
        variant: UiPipelineVariant,
    ) -> Option<&wgpu::RenderPipeline> {
        self.bindless_pipelines.get(&(color_format, variant))
    }

    /// Ensures overlay or world-depth pipeline compatibility (delegates to [`Self::ensure_variant`]).
    pub fn ensure_pipeline(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_test: bool,
    ) {
        self.ensure_variant(
            device,
            color_format,
            if depth_test {
                UiPipelineVariant::WorldDepth
            } else {
                UiPipelineVariant::Overlay
            },
        );
    }

    /// Retrieves a compiled pipeline matching `(color_format, variant)`.
    #[must_use]
    pub fn get_variant(
        &self,
        color_format: wgpu::TextureFormat,
        variant: UiPipelineVariant,
    ) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&(color_format, variant))
    }

    /// Retrieves overlay or world-depth pipeline for legacy callers.
    #[must_use]
    pub fn get(
        &self,
        color_format: wgpu::TextureFormat,
        depth_test: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        self.get_variant(
            color_format,
            if depth_test {
                UiPipelineVariant::WorldDepth
            } else {
                UiPipelineVariant::Overlay
            },
        )
    }
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    color_format: wgpu::TextureFormat,
    variant: UiPipelineVariant,
) -> wgpu::RenderPipeline {
    let write_mask = match variant {
        UiPipelineVariant::OverlayStencilPush | UiPipelineVariant::OverlayStencilPop => {
            wgpu::ColorWrites::empty()
        }
        _ => wgpu::ColorWrites::ALL,
    };
    let label = match variant {
        UiPipelineVariant::Overlay => "ae_ui_unified_overlay_pipeline",
        UiPipelineVariant::WorldDepth => "ae_ui_unified_world_pipeline",
        UiPipelineVariant::OverlayStencilDraw => "ae_ui_unified_stencil_draw_pipeline",
        UiPipelineVariant::OverlayStencilDrawUnmasked => "ae_ui_unified_stencil_always_pipeline",
        UiPipelineVariant::OverlayStencilPush => "ae_ui_unified_stencil_push_pipeline",
        UiPipelineVariant::OverlayStencilPop => "ae_ui_unified_stencil_pop_pipeline",
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(UiVertex::BUFFER_LAYOUT)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: depth_stencil_state(variant),
        multisample: wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn depth_stencil_state(variant: UiPipelineVariant) -> Option<wgpu::DepthStencilState> {
    match variant {
        UiPipelineVariant::Overlay => None,
        UiPipelineVariant::WorldDepth => Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        UiPipelineVariant::OverlayStencilDraw
        | UiPipelineVariant::OverlayStencilDrawUnmasked
        | UiPipelineVariant::OverlayStencilPush
        | UiPipelineVariant::OverlayStencilPop => {
            let (compare, pass_op) = match variant {
                UiPipelineVariant::OverlayStencilDraw => {
                    (wgpu::CompareFunction::Equal, wgpu::StencilOperation::Keep)
                }
                UiPipelineVariant::OverlayStencilDrawUnmasked => {
                    (wgpu::CompareFunction::Always, wgpu::StencilOperation::Keep)
                }
                UiPipelineVariant::OverlayStencilPush => (
                    wgpu::CompareFunction::Equal,
                    wgpu::StencilOperation::IncrementClamp,
                ),
                UiPipelineVariant::OverlayStencilPop => (
                    wgpu::CompareFunction::Equal,
                    wgpu::StencilOperation::DecrementClamp,
                ),
                _ => (wgpu::CompareFunction::Always, wgpu::StencilOperation::Keep),
            };
            let face = wgpu::StencilFaceState {
                compare,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op,
            };
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState {
                    front: face,
                    back: face,
                    read_mask: 0xff,
                    write_mask: 0xff,
                },
                bias: wgpu::DepthBiasState::default(),
            })
        }
    }
}

pub(crate) struct StencilSurface {
    pub _texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

pub(crate) fn create_stencil_surface(device: &wgpu::Device, extent: [u32; 2]) -> StencilSurface {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ae_ui_depth24_stencil8"),
        size: wgpu::Extent3d {
            width: extent[0].max(1),
            height: extent[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24PlusStencil8,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    StencilSurface {
        _texture: texture,
        view,
    }
}

pub(crate) const fn align_up(value: u32, align: u32) -> u32 {
    if align == 0 {
        return value;
    }
    let rem = value % align;
    if rem == 0 {
        value
    } else {
        value.saturating_add(align - rem)
    }
}

pub(crate) fn create_gpu_buffer(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(64),
        usage,
        mapped_at_creation: false,
    })
}

pub(crate) fn create_uniform_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    crate::unified_renderer::gpu_helpers::create_sized_uniform_bind_group(
        device,
        layout,
        buffer,
        std::mem::size_of::<UiPassUniforms>(),
        "ae_ui_pass_uniform_bg",
    )
}

/// Reports whether the active `wgpu::Device` exposes hardware bindless texture arrays
/// (`wgpu::Features::TEXTURE_BINDING_ARRAY`).
///
/// Adapters returning `false` transparently fall back to the CPU-side
/// `coalesce_draw_batches_into` state-sorted dynamic-offset batching path.
#[must_use]
pub fn supports_bindless_textures(device: &wgpu::Device) -> bool {
    device
        .features()
        .contains(wgpu::Features::TEXTURE_BINDING_ARRAY)
}
