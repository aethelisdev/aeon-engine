// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU render pipeline builders for the prefilter, downsample, additive upsample, and composite passes.

fn build_fullscreen_bloom_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment_entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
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

/// Collection of WGPU pipelines executing physically-based HDR mip-chain bloom and tonemapping.
pub(crate) struct BloomPipelines {
    /// Prefilter + Karis-average initial downsample pipeline (`Scene TX -> Mip[0]`).
    pub prefilter: wgpu::RenderPipeline,
    /// Progressive 13-tap box downsample pipeline (`Mip[i-1] -> Mip[i]`).
    pub downsample: wgpu::RenderPipeline,
    /// Progressive 3x3 tent-filter additive upsample pipeline (`Mip[i] -> Mip[i-1]`).
    pub upsample: wgpu::RenderPipeline,
    /// Final composite + exposure tonemapping pipeline (`Scene TX + Mip[0] -> Surface`).
    pub composite: wgpu::RenderPipeline,
}

impl BloomPipelines {
    /// Builds all four fullscreen bloom pipelines splitting `hdr_format` intermediate passes
    /// from the final `surface_format` tonemapping composite pass.
    pub fn new(
        device: &wgpu::Device,
        hdr_format: wgpu::TextureFormat,
        surface_format: wgpu::TextureFormat,
        bloom_bind_group_layout: &wgpu::BindGroupLayout,
        bloom_params_bind_group_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let bloom_shader =
            device.create_shader_module(wgpu::include_wgsl!("../shaders/bloom.wgsl"));

        let single_tex_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Bloom Single-Texture Layout"),
            bind_group_layouts: &[Some(bloom_bind_group_layout)],
            immediate_size: 0,
        });

        let tex_with_params_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Bloom Tex+Params Layout"),
                bind_group_layouts: &[
                    Some(bloom_bind_group_layout),
                    Some(bloom_params_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Bloom Composite Layout"),
            bind_group_layouts: &[
                Some(bloom_bind_group_layout),
                Some(bloom_params_bind_group_layout),
                Some(bloom_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let additive_blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        });

        Self {
            prefilter: build_fullscreen_bloom_pipeline(
                device,
                "Bloom Prefilter Pipeline",
                &tex_with_params_layout,
                &bloom_shader,
                "fs_prefilter_downsample",
                hdr_format,
                None,
            ),
            downsample: build_fullscreen_bloom_pipeline(
                device,
                "Bloom Downsample Pipeline",
                &single_tex_layout,
                &bloom_shader,
                "fs_downsample",
                hdr_format,
                None,
            ),
            upsample: build_fullscreen_bloom_pipeline(
                device,
                "Bloom Upsample Pipeline",
                &tex_with_params_layout,
                &bloom_shader,
                "fs_upsample",
                hdr_format,
                additive_blend,
            ),
            composite: build_fullscreen_bloom_pipeline(
                device,
                "Bloom Composite Pipeline",
                &composite_layout,
                &bloom_shader,
                "fs_composite",
                surface_format,
                None,
            ),
        }
    }
}
