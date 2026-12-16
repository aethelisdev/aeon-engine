// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU render pipeline cache and bind-group layouts for [`super::renderer::UnifiedUiRenderer`].
//!
//! Compiles the unified premultiplied-alpha SDF and textured/glyph WGSL shader once and caches
//! target-format / depth-test pipeline variants cleanly without runtime lock contention.

use std::collections::HashMap;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};

use super::pass_plan::UiVertex;

/// Uniform payload bound at `@group(0) @binding(0)` for each render pass slice.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct UiPassUniforms {
    /// Column-major 4x4 projection/world matrix transforming UI vertices to clip space.
    pub view_proj: [[f32; 4]; 4],
}

/// Caches compiled `wgpu::RenderPipeline` variants per `(TextureFormat, depth_test)` pair.
///
/// Owns both bind-group layouts (dynamic-offset slice uniforms at group 0 and sampled texture
/// slots at group 1) so texture registries and renderers share matching layout contracts.
pub struct UiShaderPipelines {
    uniform_bind_group_layout: wgpu::BindGroupLayout,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader_module: wgpu::ShaderModule,
    pipelines: HashMap<(wgpu::TextureFormat, bool), wgpu::RenderPipeline>,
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
                    visibility: wgpu::ShaderStages::VERTEX,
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
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        Self {
            uniform_bind_group_layout,
            texture_bind_group_layout,
            pipeline_layout,
            shader_module,
            pipelines: HashMap::with_capacity(4),
        }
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

    /// Ensures a pipeline exists for `(color_format, depth_test)` prior to opening render passes.
    pub fn ensure_pipeline(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_test: bool,
    ) {
        let key = (color_format, depth_test);
        if self.pipelines.contains_key(&key) {
            return;
        }
        let pipeline = build_pipeline(
            device,
            &self.pipeline_layout,
            &self.shader_module,
            color_format,
            depth_test,
        );
        self.pipelines.insert(key, pipeline);
    }

    /// Retrieves a previously compiled pipeline matching `(color_format, depth_test)`.
    #[must_use]
    pub fn get(
        &self,
        color_format: wgpu::TextureFormat,
        depth_test: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&(color_format, depth_test))
    }
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    color_format: wgpu::TextureFormat,
    depth_test: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if depth_test {
            "ae_ui_unified_world_pipeline"
        } else {
            "ae_ui_unified_overlay_pipeline"
        }),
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
                write_mask: wgpu::ColorWrites::ALL,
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
        depth_stencil: depth_test.then_some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}
