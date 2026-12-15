// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single-sample Depth + Octahedral Normal + Roughness pre-pass pipelines for screen-space effects.
//!
//! Renders strictly `AlphaMode::Opaque` and `AlphaMode::Mask` cutout geometry at `1x` MSAA into
//! `Depth32Float` and [`PREPASS_NORMAL_FORMAT`] (`Rgba16Float`), intentionally excluding blended
//! transparent materials so background GTAO and SSR tracing never suffer transparency occlusion
//! artifacts.

use crate::vertex::{Instance, PBR_DEPTH_FORMAT, vertex_buffer_layout};
use std::borrow::Cow;

/// Single-sample G-buffer attachment format storing `(oct_normal.x, oct_normal.y, roughness, 1.0)`.
pub const PREPASS_NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Six `1x`-MSAA Z-Prepass pipelines covering CCW/CW/double-sided culling and opaque/cutout alpha modes.
pub struct PrepassPipelines {
    /// Solid opaque geometry with counter-clockwise front face.
    pub opaque_ccw: wgpu::RenderPipeline,
    /// Indirect CCW opaque pre-pass pipeline fetching slot indices from `@group(0) @binding(3..5)`.
    pub opaque_ccw_indirect: wgpu::RenderPipeline,
    /// Solid opaque geometry with clockwise mirrored winding.
    pub opaque_cw: wgpu::RenderPipeline,
    /// Double-sided solid opaque geometry without backface culling.
    pub opaque_double_sided: wgpu::RenderPipeline,
    /// Alpha-tested cutout geometry with counter-clockwise front face.
    pub cutout_ccw: wgpu::RenderPipeline,
    /// Alpha-tested cutout geometry with clockwise mirrored winding.
    pub cutout_cw: wgpu::RenderPipeline,
    /// Double-sided alpha-tested cutout geometry without backface culling.
    pub cutout_double_sided: wgpu::RenderPipeline,
}

struct PrepassVariantSpec<'a> {
    label: &'a str,
    vertex_entry: &'a str,
    indirect_vertex: bool,
    fragment_entry: &'a str,
    front_face: wgpu::FrontFace,
    cull_mode: Option<wgpu::Face>,
}

fn build_prepass_variant(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    spec: PrepassVariantSpec<'_>,
) -> wgpu::RenderPipeline {
    let direct_buffers = [
        Some(vertex_buffer_layout()),
        Some(Instance::desc()),
        Some(crate::vertex::InstanceMaterialIndex::desc()),
    ];
    let indirect_buffers = [Some(vertex_buffer_layout())];
    let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if spec.indirect_vertex {
        &indirect_buffers
    } else {
        &direct_buffers
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(spec.vertex_entry),
            buffers,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(spec.fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: PREPASS_NORMAL_FORMAT,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: spec.front_face,
            cull_mode: spec.cull_mode,
            polygon_mode: wgpu::PolygonMode::Fill,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: PBR_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: 1,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// Builds all six `1x`-MSAA Z-Prepass pipelines using `@group(0)` camera/config and `@group(1)`
/// unified PBR material bind groups.
#[must_use]
pub fn create_prepass_pipelines(
    device: &wgpu::Device,
    camera_bgl: &wgpu::BindGroupLayout,
    material_bgl: &wgpu::BindGroupLayout,
) -> PrepassPipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Z-Prepass Normal/Roughness Shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/prepass.wgsl"))),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Z-Prepass Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bgl), Some(material_bgl)],
        immediate_size: 0,
    });

    let mk = |spec| build_prepass_variant(device, &layout, &shader, spec);
    PrepassPipelines {
        opaque_ccw: mk(PrepassVariantSpec {
            label: "Z-Prepass Opaque (CCW)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_opaque",
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
        }),
        opaque_ccw_indirect: mk(PrepassVariantSpec {
            label: "Z-Prepass Opaque Indirect (CCW)",
            vertex_entry: "vs_prepass_indirect",
            indirect_vertex: true,
            fragment_entry: "fs_prepass_opaque",
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
        }),
        opaque_cw: mk(PrepassVariantSpec {
            label: "Z-Prepass Opaque (CW)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_opaque",
            front_face: wgpu::FrontFace::Cw,
            cull_mode: Some(wgpu::Face::Back),
        }),
        opaque_double_sided: mk(PrepassVariantSpec {
            label: "Z-Prepass Opaque (Double-Sided)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_opaque",
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
        }),
        cutout_ccw: mk(PrepassVariantSpec {
            label: "Z-Prepass Cutout (CCW)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_cutout",
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
        }),
        cutout_cw: mk(PrepassVariantSpec {
            label: "Z-Prepass Cutout (CW)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_cutout",
            front_face: wgpu::FrontFace::Cw,
            cull_mode: Some(wgpu::Face::Back),
        }),
        cutout_double_sided: mk(PrepassVariantSpec {
            label: "Z-Prepass Cutout (Double-Sided)",
            vertex_entry: "vs_prepass",
            indirect_vertex: false,
            fragment_entry: "fs_prepass_cutout",
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
        }),
    }
}
