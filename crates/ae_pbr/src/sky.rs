// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Procedural full-screen sky atmosphere and cloud rendering pipeline (`shaders/sky.wgsl`).

use crate::vertex::PBR_DEPTH_FORMAT;
use std::borrow::Cow;

const SKY_SHADER_SOURCE: &str = concat!(
    include_str!("shaders/atmosphere_common.wgsl"),
    "\n",
    include_str!("shaders/sky.wgsl"),
);

/// Creates the full-screen vertex-less procedural sky pipeline.
pub(crate) fn create_sky_pipeline(
    device: &wgpu::Device,
    camera_bgl: &wgpu::BindGroupLayout,
    sky_bgl: &wgpu::BindGroupLayout,
    scene_format: wgpu::TextureFormat,
    msaa_samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Physical Sky Shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SKY_SHADER_SOURCE)),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Sky Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bgl), Some(sky_bgl)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Sky Pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: scene_format,
                blend: Some(wgpu::BlendState::REPLACE),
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
        depth_stencil: Some(wgpu::DepthStencilState {
            format: PBR_DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::SKY_SHADER_SOURCE;

    #[test]
    fn test_sky_shader_concatenates_common_atmosphere_and_entries() {
        assert!(SKY_SHADER_SOURCE.contains("fn sky_view_dir_to_lut_uv("));
        assert!(SKY_SHADER_SOURCE.contains("fn vs_main("));
        assert!(SKY_SHADER_SOURCE.contains("fn fs_main("));
        assert!(
            include_str!("shaders/sky.wgsl").starts_with("// SPDX-License-Identifier: MPL-2.0")
        );
        assert!(
            include_str!("shaders/ibl_sky_capture.wgsl")
                .starts_with("// SPDX-License-Identifier: MPL-2.0")
        );
    }
}
