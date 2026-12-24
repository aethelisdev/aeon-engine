// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU buffer, texture surface pool, and fullscreen pipeline builders for
//! [`crate::unified_renderer::layer_composite::LayerCompositeHost`].

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct LayerCompositeUniforms {
    pub mask_inv_row0: [f32; 4],
    pub mask_inv_row1: [f32; 4],
    pub mask_rect_info: [f32; 4],
    pub color_filter: [f32; 4],
    pub shadow_color: [f32; 4],
    pub uv_and_blur: [f32; 4],
    pub gamut_row0: [f32; 4],
    pub gamut_row1: [f32; 4],
    pub gamut_row2: [f32; 4],
    pub hdr_params: [f32; 4],
}

pub(crate) struct PooledSurface {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub bind_group: wgpu::BindGroup,
}

/// Hardware blend modes resolved from 4-byte ASCII layer tags (`UiLayerBlendMeta`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum UiLayerBlendMode {
    /// Standard premultiplied alpha source-over compositing (`b"norm"` or unrecognized tag).
    #[default]
    Normal,
    /// Multiplicative darkening blend (`b"mul "`).
    Multiply,
    /// Screen lightening blend (`b"scrn"`).
    Screen,
    /// Linear additive blend (`b"add "` or `b"lddg"`).
    Additive,
}

impl UiLayerBlendMode {
    #[must_use]
    pub(crate) const fn from_tag(tag: [u8; 4]) -> Self {
        match &tag {
            b"mul " => Self::Multiply,
            b"scrn" => Self::Screen,
            b"add " | b"lddg" => Self::Additive,
            _ => Self::Normal,
        }
    }

    #[must_use]
    pub(crate) const fn wgpu_blend_state(self) -> wgpu::BlendState {
        let alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        match self {
            Self::Normal => wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            Self::Multiply => wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Dst,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha,
            },
            Self::Screen => wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha,
            },
            Self::Additive => wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha,
            },
        }
    }
}

pub(crate) struct FullscreenPipelineSpec<'a> {
    pub layout: &'a wgpu::PipelineLayout,
    pub shader: &'a wgpu::ShaderModule,
    pub color_format: wgpu::TextureFormat,
    pub fs_entry: &'a str,
    pub blend_mode: Option<UiLayerBlendMode>,
    pub stencil_test: bool,
}

pub(crate) const fn blur_uniform(step_uv: [f32; 2]) -> LayerCompositeUniforms {
    LayerCompositeUniforms {
        mask_inv_row0: [0.0; 4],
        mask_inv_row1: [0.0; 4],
        mask_rect_info: [0.0; 4],
        color_filter: [1.0; 4],
        shadow_color: [0.0; 4],
        uv_and_blur: [step_uv[0], step_uv[1], 0.0, 0.0],
        gamut_row0: [1.0, 0.0, 0.0, 0.0],
        gamut_row1: [0.0, 1.0, 0.0, 0.0],
        gamut_row2: [0.0, 0.0, 1.0, 0.0],
        hdr_params: [1.0, 0.0, 0.0, 0.0],
    }
}

pub(crate) fn build_fs_pipeline(
    device: &wgpu::Device,
    spec: FullscreenPipelineSpec<'_>,
) -> wgpu::RenderPipeline {
    let label = if spec.stencil_test {
        "ae_ui_layer_composite_stencil"
    } else {
        spec.fs_entry
    };
    let depth_stencil = spec.stencil_test.then(|| {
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

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(spec.layout),
        vertex: wgpu::VertexState {
            module: spec.shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: spec.shader,
            entry_point: Some(spec.fs_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: spec.color_format,
                blend: Some(spec.blend_mode.map_or(
                    wgpu::BlendState::REPLACE,
                    UiLayerBlendMode::wgpu_blend_state,
                )),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn create_pooled_surface(
    device: &wgpu::Device,
    texture_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    extent: [u32; 2],
    label: &str,
) -> PooledSurface {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: extent[0].max(1),
            height: extent[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: texture_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    PooledSurface {
        texture,
        view,
        bind_group,
    }
}

pub(crate) fn create_uniform_buf(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ae_ui_layer_composite_uniforms"),
        size: capacity,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn create_uniform_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    crate::unified_renderer::gpu_helpers::create_sized_uniform_bind_group(
        device,
        layout,
        buffer,
        std::mem::size_of::<LayerCompositeUniforms>(),
        "ae_ui_layer_composite_uniform_bg",
    )
}
