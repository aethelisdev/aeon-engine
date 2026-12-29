// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dedicated `Texture2D` shelf-atlas pipeline for crisp pixel-snapped UI icons.
//!
//! Operates strictly in physical framebuffer coordinates with `FilterMode::Nearest` and
//! `BlendState::PREMULTIPLIED_ALPHA_BLENDING`. Supports both primary linear premultiplied
//! `Rgba16Float` textures (Path B) and straight-alpha `Rgba8UnormSrgb` fallback textures (Path A).

use bytemuck::{Pod, Zeroable};
use irisui_core::{Color, Rect};
use wgpu::util::DeviceExt;

use crate::color_space::snap_icon_rect_physical;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct IconGlobals {
    physical_screen_size: [f32; 2],
    _padding: [f32; 2],
}

/// GPU texture format contract selected for the `Texture2D` UI icon shelf atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconAtlasFormat {
    /// Primary Path B: CPU converts premultiplied sRGB to linear premultiplied `Rgba16Float`.
    LinearPremulF16,
    /// Fallback Path A: CPU stores unpremultiplied straight sRGB in `Rgba8UnormSrgb`;
    /// WGSL premultiplies after hardware sRGB-to-linear decoding.
    StraightSrgbFallback,
}

impl IconAtlasFormat {
    /// Selects the highest-quality filterable icon atlas format supported by `adapter`.
    #[must_use]
    pub fn select_for_adapter(adapter: &wgpu::Adapter) -> Self {
        let features = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
        if features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        {
            Self::LinearPremulF16
        } else {
            Self::StraightSrgbFallback
        }
    }

    /// Returns the underlying `wgpu::TextureFormat` matching this contract.
    #[inline]
    #[must_use]
    pub const fn wgpu_format(self) -> wgpu::TextureFormat {
        match self {
            Self::LinearPremulF16 => wgpu::TextureFormat::Rgba16Float,
            Self::StraightSrgbFallback => wgpu::TextureFormat::Rgba8UnormSrgb,
        }
    }

    /// Returns the WGSL fragment entry point matching this contract.
    #[inline]
    #[must_use]
    pub const fn fragment_entry(self) -> &'static str {
        match self {
            Self::LinearPremulF16 => "fs_main_premul",
            Self::StraightSrgbFallback => "fs_main_straight_srgb",
        }
    }
}

/// Instance payload for a single pixel-snapped UI icon quad sampled from a `Texture2D` atlas.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct IconQuadInstance {
    /// Physical pixel rectangle `[x, y, width, height]` with integer-rounded origin.
    pub rect: [f32; 4],
    /// Normalized sub-rectangle UV coordinates `[u0, v0, u1, v1]`.
    pub uv_rect: [f32; 4],
    /// Tint color `[r, g, b, a]` evaluated with premultiplied-alpha multiplication in WGSL.
    pub tint: [f32; 4],
    /// Physical scissor rectangle `[min_x, min_y, max_x, max_y]`; zero disables clipping.
    pub clip_rect: [f32; 4],
}

impl IconQuadInstance {
    /// Constructs a physical-pixel-snapped [`IconQuadInstance`] from logical layout coordinates.
    #[inline]
    #[must_use]
    pub fn from_logical_snapped(
        logical_rect: Rect,
        dpi_scale: f32,
        uv_rect: [f32; 4],
        tint: Color,
        logical_clip: Option<Rect>,
    ) -> Self {
        let clip_rect = match logical_clip {
            Some(c) => {
                let s = if dpi_scale.is_finite() && dpi_scale > 0.0 {
                    dpi_scale
                } else {
                    1.0
                };
                [
                    (c.x * s).round(),
                    (c.y * s).round(),
                    ((c.x + c.width) * s).round(),
                    ((c.y + c.height) * s).round(),
                ]
            }
            None => [0.0; 4],
        };
        Self {
            rect: snap_icon_rect_physical(logical_rect, dpi_scale),
            uv_rect,
            tint: [tint.r, tint.g, tint.b, tint.a],
            clip_rect,
        }
    }
}

/// WGPU render pipeline for `Texture2D` crisp UI icons using `FilterMode::Nearest` and
/// `BlendState::PREMULTIPLIED_ALPHA_BLENDING`.
pub struct IconQuadPipeline {
    pipeline: wgpu::RenderPipeline,
    atlas_format: IconAtlasFormat,
    bind_group_globals: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    sampler_nearest: wgpu::Sampler,
    bind_group_layout_tex: wgpu::BindGroupLayout,
    physical_screen_size: [f32; 2],
    uniforms_dirty: bool,
}

impl IconQuadPipeline {
    /// Creates an [`IconQuadPipeline`] targeting `target_format` with the chosen `atlas_format`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        atlas_format: IconAtlasFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Iris UI Crisp Icon Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/icon_quad.wgsl").into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Iris UI Icon Globals Buffer"),
            size: std::mem::size_of::<IconGlobals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl_globals = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Iris UI Icon Globals Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group_globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Iris UI Icon Globals Bind Group"),
            layout: &bgl_globals,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let bind_group_layout_tex =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Iris UI Icon Atlas Texture2D Layout"),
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

        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Iris UI Icon Nearest Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Iris UI Icon Pipeline Layout"),
            bind_group_layouts: &[Some(&bgl_globals), Some(&bind_group_layout_tex)],
            immediate_size: 0,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            }],
        };

        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<IconQuadInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 48,
                    shader_location: 4,
                },
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Iris UI Crisp Icon Render Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout), Some(instance_layout)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(atlas_format.fragment_entry()),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let unit_verts: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let unit_indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Iris UI Icon Unit Vertex Buffer"),
            contents: bytemuck::cast_slice(&unit_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Iris UI Icon Unit Index Buffer"),
            contents: bytemuck::cast_slice(&unit_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        Self {
            pipeline,
            atlas_format,
            bind_group_globals,
            uniform_buffer,
            vertex_buffer,
            index_buffer,
            sampler_nearest,
            bind_group_layout_tex,
            physical_screen_size: [0.0, 0.0],
            uniforms_dirty: true,
        }
    }

    /// Creates a `Texture2D` bind group paired with the nearest-neighbor icon sampler.
    #[must_use]
    pub fn create_atlas_bind_group(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Iris UI Icon Atlas Bind Group"),
            layout: &self.bind_group_layout_tex,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler_nearest),
                },
            ],
        })
    }

    /// Uploads physical framebuffer dimensions (`surface_config.width`, `surface_config.height`)
    /// only when changed or marked dirty.
    pub fn update_globals(&mut self, queue: &wgpu::Queue, physical_screen_size: [f32; 2]) {
        let clamped = [
            physical_screen_size[0].max(1.0),
            physical_screen_size[1].max(1.0),
        ];
        let changed = (self.physical_screen_size[0] - clamped[0]).abs() > f32::EPSILON
            || (self.physical_screen_size[1] - clamped[1]).abs() > f32::EPSILON;
        if !changed && !self.uniforms_dirty {
            return;
        }
        let globals = IconGlobals {
            physical_screen_size: clamped,
            _padding: [0.0, 0.0],
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&globals));
        self.physical_screen_size = clamped;
        self.uniforms_dirty = false;
    }

    /// Returns the active [`IconAtlasFormat`] backing this pipeline.
    #[inline]
    #[must_use]
    pub const fn atlas_format(&self) -> IconAtlasFormat {
        self.atlas_format
    }

    /// Returns the underlying WGPU render pipeline.
    #[inline]
    #[must_use]
    pub const fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }

    /// Returns the physical framebuffer globals bind group.
    #[inline]
    #[must_use]
    pub const fn bind_group_globals(&self) -> &wgpu::BindGroup {
        &self.bind_group_globals
    }

    /// Returns the unit quad vertex buffer.
    #[inline]
    #[must_use]
    pub const fn vertex_buffer(&self) -> &wgpu::Buffer {
        &self.vertex_buffer
    }

    /// Returns the unit quad index buffer.
    #[inline]
    #[must_use]
    pub const fn index_buffer(&self) -> &wgpu::Buffer {
        &self.index_buffer
    }
}
