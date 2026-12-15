// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU precomputation orchestrator for Transmittance, Multi-Scattering, and Sky-View LUTs.

use super::types::{
    AtmosphereSignature, MULTI_SCATTER_SIZE, SKY_VIEW_HEIGHT, SKY_VIEW_WIDTH, TRANSMITTANCE_HEIGHT,
    TRANSMITTANCE_WIDTH,
};
use ae_light::SkyUniform;
use std::borrow::Cow;

const ATMOSPHERE_LUT_SHADER_SOURCE: &str = concat!(
    include_str!("../shaders/atmosphere_common.wgsl"),
    "\n",
    include_str!("../shaders/atmosphere_luts.wgsl"),
);

/// Owns the physical atmosphere LUT render pipelines, textures, and dirty-tracking state.
///
/// Bakes `transmittance_lut` (`256x64`), `multi_scatter_lut` (`32x32`), and `sky_view_lut`
/// (`192x108`) strictly when sun/atmosphere settings change (`0.0 ms` in steady state).
pub struct SkyAtmosphereSystem {
    /// View into the optical depth transmittance LUT (`256x64 Rgba16Float`).
    pub transmittance_view: wgpu::TextureView,
    /// View into the horizon-concentrated physical Sky-View LUT (`192x108 Rgba16Float`).
    pub sky_view: wgpu::TextureView,
    _multi_scatter_view: wgpu::TextureView,
    lut_sampler: wgpu::Sampler,
    lut_uniform_bgl: wgpu::BindGroupLayout,
    lut_uniform_bg: wgpu::BindGroup,
    lut_inputs_bg_trans_only: wgpu::BindGroup,
    lut_inputs_bg_ms_pass: wgpu::BindGroup,
    lut_inputs_bg_trans_and_ms: wgpu::BindGroup,
    transmittance_pipeline: wgpu::RenderPipeline,
    multi_scatter_pipeline: wgpu::RenderPipeline,
    sky_view_pipeline: wgpu::RenderPipeline,
    last_signature: Option<AtmosphereSignature>,
}

fn create_lut_texture_view(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_fullscreen_lut_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment_entry: &str,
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
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::REPLACE),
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

fn record_lut_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    group0: &wgpu::BindGroup,
    group1: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group0, &[]);
    pass.set_bind_group(1, group1, &[]);
    pass.draw(0..3, 0..1);
}

impl SkyAtmosphereSystem {
    /// Initializes physical atmosphere pipelines/textures and bakes initial LUTs for `initial_sky`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sky_buffer: &wgpu::Buffer,
        initial_sky: &SkyUniform,
    ) -> Self {
        let transmittance_view = create_lut_texture_view(
            device,
            "Atmosphere Transmittance LUT",
            TRANSMITTANCE_WIDTH,
            TRANSMITTANCE_HEIGHT,
        );
        let multi_scatter_view = create_lut_texture_view(
            device,
            "Atmosphere Multi-Scatter LUT",
            MULTI_SCATTER_SIZE,
            MULTI_SCATTER_SIZE,
        );
        let sky_view = create_lut_texture_view(
            device,
            "Atmosphere Sky-View LUT",
            SKY_VIEW_WIDTH,
            SKY_VIEW_HEIGHT,
        );

        let lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Atmosphere LUT Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let lut_uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Atmosphere LUT Uniform BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let lut_uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Atmosphere LUT Uniform BG"),
            layout: &lut_uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_buffer.as_entire_binding(),
            }],
        });

        let lut_tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: wgpu::TextureViewDimension::D2,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            count: None,
        };
        let lut_inputs_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Atmosphere LUT Inputs BGL"),
            entries: &[
                lut_tex_entry(0),
                lut_tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let dummy_lut_view = create_lut_texture_view(device, "Atmosphere Dummy LUT", 1, 1);
        let make_inputs_bg = |label: &str, v0: &wgpu::TextureView, v1: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &lut_inputs_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(v0),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(v1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&lut_sampler),
                    },
                ],
            })
        };
        let lut_inputs_bg_trans_only = make_inputs_bg(
            "Atmosphere LUT Inputs BG (Transmittance)",
            &dummy_lut_view,
            &dummy_lut_view,
        );
        let lut_inputs_bg_ms_pass = make_inputs_bg(
            "Atmosphere LUT Inputs BG (MultiScatter)",
            &transmittance_view,
            &dummy_lut_view,
        );
        let lut_inputs_bg_trans_and_ms = make_inputs_bg(
            "Atmosphere LUT Inputs BG (Transmittance + MultiScatter)",
            &transmittance_view,
            &multi_scatter_view,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Physical Sky-Atmosphere LUT Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(ATMOSPHERE_LUT_SHADER_SOURCE)),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Atmosphere LUT Pipeline Layout"),
            bind_group_layouts: &[Some(&lut_uniform_bgl), Some(&lut_inputs_bgl)],
            immediate_size: 0,
        });

        let transmittance_pipeline = create_fullscreen_lut_pipeline(
            device,
            "Atmosphere Transmittance LUT Pipeline",
            &pipeline_layout,
            &shader,
            "fs_transmittance",
        );
        let multi_scatter_pipeline = create_fullscreen_lut_pipeline(
            device,
            "Atmosphere Multi-Scatter LUT Pipeline",
            &pipeline_layout,
            &shader,
            "fs_multi_scatter",
        );
        let sky_view_pipeline = create_fullscreen_lut_pipeline(
            device,
            "Atmosphere Sky-View LUT Pipeline",
            &pipeline_layout,
            &shader,
            "fs_sky_view",
        );

        let mut system = Self {
            transmittance_view,
            sky_view,
            _multi_scatter_view: multi_scatter_view,
            lut_sampler,
            lut_uniform_bgl,
            lut_uniform_bg,
            lut_inputs_bg_trans_only,
            lut_inputs_bg_ms_pass,
            lut_inputs_bg_trans_and_ms,
            transmittance_pipeline,
            multi_scatter_pipeline,
            sky_view_pipeline,
            last_signature: None,
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Initial Sky-Atmosphere LUT Bake"),
        });
        system.sync_if_dirty(&mut encoder, initial_sky);
        queue.submit(std::iter::once(encoder.finish()));

        let _ = (&system.lut_sampler, &system.lut_uniform_bgl);
        system
    }

    /// Re-bakes Transmittance, Multi-Scattering, and Sky-View LUTs strictly on atmospheric changes.
    ///
    /// Returns `true` when GPU passes were encoded (`false` in steady state).
    pub fn sync_if_dirty(&mut self, encoder: &mut wgpu::CommandEncoder, sky: &SkyUniform) -> bool {
        let sig = AtmosphereSignature::from_sky(sky);
        if self.last_signature == Some(sig) {
            return false;
        }
        record_lut_pass(
            encoder,
            "Bake Atmosphere Transmittance LUT",
            &self.transmittance_view,
            &self.transmittance_pipeline,
            &self.lut_uniform_bg,
            &self.lut_inputs_bg_trans_only,
        );
        record_lut_pass(
            encoder,
            "Bake Atmosphere Multi-Scatter LUT",
            &self._multi_scatter_view,
            &self.multi_scatter_pipeline,
            &self.lut_uniform_bg,
            &self.lut_inputs_bg_ms_pass,
        );
        record_lut_pass(
            encoder,
            "Bake Atmosphere Sky-View LUT",
            &self.sky_view,
            &self.sky_view_pipeline,
            &self.lut_uniform_bg,
            &self.lut_inputs_bg_trans_and_ms,
        );
        self.last_signature = Some(sig);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::ATMOSPHERE_LUT_SHADER_SOURCE;

    #[test]
    fn test_atmosphere_lut_wgsl_headers_limits_and_entries() {
        for (name, src) in [
            (
                "atmosphere_common.wgsl",
                include_str!("../shaders/atmosphere_common.wgsl"),
            ),
            (
                "atmosphere_luts.wgsl",
                include_str!("../shaders/atmosphere_luts.wgsl"),
            ),
        ] {
            assert!(
                src.starts_with("// SPDX-License-Identifier: MPL-2.0"),
                "{name} must start with SPDX header"
            );
            assert!(
                src.lines().count() <= 800,
                "{name} must remain modular (< 800 lines)"
            );
        }
        for entry in [
            "fn vs_main(",
            "fn fs_transmittance(",
            "fn fs_multi_scatter(",
            "fn fs_sky_view(",
        ] {
            assert!(
                ATMOSPHERE_LUT_SHADER_SOURCE.contains(entry),
                "Atmosphere LUT shader missing {entry}"
            );
        }
    }
}
