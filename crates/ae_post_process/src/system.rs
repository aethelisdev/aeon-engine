// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Full-screen post-processing orchestrator owning MSAA, HDR scene, depth, and bloom pyramid targets.

use crate::bloom::BloomParams;
use crate::bloom::mip_chain::{BloomMipChain, encode_fullscreen_pass};
use crate::bloom::pipelines::BloomPipelines;
use crate::targets::{
    create_depth_texture, create_target_texture_and_view, create_target_view,
    sanitize_bloom_intensity, sanitize_msaa_samples,
};

/// Full-screen post-processing system managing HDR MSAA/scene targets and mip-chain bloom.
pub struct PostProcessSystem {
    bloom_pipelines: BloomPipelines,
    pub bloom_bind_group_layout: wgpu::BindGroupLayout,
    pub bloom_params_bind_group_layout: wgpu::BindGroupLayout,
    pub bloom_params_buffer: wgpu::Buffer,
    pub bloom_params_bind_group: wgpu::BindGroup,

    pub scene_texture_view: wgpu::TextureView,
    bloom_mips: BloomMipChain,

    pub msaa_samples: u32,
    pub multisampled_framebuffer: wgpu::TextureView,
    pub depth_texture_view: wgpu::TextureView,

    /// Driver-configured format of the intermediate HDR scene render target.
    pub scene_format: wgpu::TextureFormat,
    /// Surface output format targeted by the final tonemapping composite pass.
    pub surface_format: wgpu::TextureFormat,

    bloom_sampler: wgpu::Sampler,
    scene_bg: Option<wgpu::BindGroup>,
    last_uploaded_params: BloomParams,
}

fn create_texture_sampler_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PostProcess Texture Bind Group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

impl PostProcessSystem {
    /// Initializes bloom pipelines, MSAA framebuffer, depth texture, and intermediate HDR mip chain.
    pub fn new(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        requested_scene_format: wgpu::TextureFormat,
        initial_msaa: u32,
        initial_bloom_intensity: f32,
    ) -> Self {
        let msaa_samples = sanitize_msaa_samples(initial_msaa);

        let bloom_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Bloom Texture BGL"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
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

        let bloom_params_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Bloom Params BGL"),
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

        let bloom_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Bloom Linear ClampToEdge Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let (scene_texture, scene_texture_view) = create_target_texture_and_view(
            device,
            config.width,
            config.height,
            requested_scene_format,
            1,
            "Scene TX",
        );
        let scene_format = scene_texture.format();
        let multisampled_framebuffer = create_target_view(
            device,
            config.width,
            config.height,
            scene_format,
            msaa_samples.max(2),
            "MSAA FB",
        );
        let depth_texture_view =
            create_depth_texture(device, config, msaa_samples, "depth_texture");

        let bloom_pipelines = BloomPipelines::new(
            device,
            scene_format,
            config.format,
            &bloom_bind_group_layout,
            &bloom_params_bind_group_layout,
        );
        let bloom_mips = BloomMipChain::new(
            device,
            config.width,
            config.height,
            scene_format,
            &bloom_bind_group_layout,
            &bloom_sampler,
        );

        let initial_params = BloomParams::new(initial_bloom_intensity)
            .calibrated(bloom_mips.level_count(), config.format.is_srgb());

        use wgpu::util::DeviceExt;
        let bloom_params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Bloom Params Uniform Buffer"),
            contents: bytemuck::bytes_of(&initial_params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bloom_params_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bloom Params BG"),
            layout: &bloom_params_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: bloom_params_buffer.as_entire_binding(),
            }],
        });

        let mut sys = Self {
            bloom_pipelines,
            bloom_bind_group_layout,
            bloom_params_bind_group_layout,
            bloom_params_buffer,
            bloom_params_bind_group,
            scene_texture_view,
            bloom_mips,
            msaa_samples,
            multisampled_framebuffer,
            depth_texture_view,
            scene_format,
            surface_format: config.format,
            bloom_sampler,
            scene_bg: None,
            last_uploaded_params: initial_params,
        };
        sys.update_scene_bind_group(device);
        sys
    }

    /// Rebuilds intermediate render targets, mip pyramid, and bind groups after resize or MSAA change.
    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        msaa_samples: u32,
    ) {
        self.msaa_samples = sanitize_msaa_samples(msaa_samples);
        if self.msaa_samples > 1 {
            self.multisampled_framebuffer = create_target_view(
                device,
                config.width,
                config.height,
                self.scene_format,
                self.msaa_samples,
                "MSAA FB",
            );
        }
        self.depth_texture_view =
            create_depth_texture(device, config, self.msaa_samples, "depth_texture");
        let (scene_texture, scene_texture_view) = create_target_texture_and_view(
            device,
            config.width,
            config.height,
            self.scene_format,
            1,
            "Scene TX",
        );
        self.scene_texture_view = scene_texture_view;
        self.scene_format = scene_texture.format();
        if config.format != self.surface_format {
            self.bloom_pipelines = BloomPipelines::new(
                device,
                self.scene_format,
                config.format,
                &self.bloom_bind_group_layout,
                &self.bloom_params_bind_group_layout,
            );
            self.surface_format = config.format;
        }
        self.bloom_mips.rebuild(
            device,
            config.width,
            config.height,
            self.scene_format,
            &self.bloom_bind_group_layout,
            &self.bloom_sampler,
        );
        self.update_scene_bind_group(device);
    }

    /// Uploads full sanitized & pyramid-calibrated [`BloomParams`] to GPU memory only when changed.
    pub fn set_bloom_params(&mut self, queue: &wgpu::Queue, params: BloomParams) {
        let calibrated =
            params.calibrated(self.bloom_mips.level_count(), self.surface_format.is_srgb());
        if calibrated == self.last_uploaded_params {
            return;
        }
        queue.write_buffer(
            &self.bloom_params_buffer,
            0,
            bytemuck::bytes_of(&calibrated),
        );
        self.last_uploaded_params = calibrated;
    }

    /// Uploads the sanitized bloom intensity scalar while preserving active threshold/knee settings.
    pub fn set_bloom_intensity(&mut self, queue: &wgpu::Queue, intensity: f32) {
        let mut next = self.last_uploaded_params;
        next.intensity = sanitize_bloom_intensity(intensity);
        self.set_bloom_params(queue, next);
    }

    /// Returns `(color_view, resolve_target, depth_view)` for the main 3D forward pass.
    #[must_use]
    pub fn forward_targets(
        &self,
    ) -> (
        &wgpu::TextureView,
        Option<&wgpu::TextureView>,
        &wgpu::TextureView,
    ) {
        if self.msaa_samples > 1 {
            (
                &self.multisampled_framebuffer,
                Some(&self.scene_texture_view),
                &self.depth_texture_view,
            )
        } else {
            (&self.scene_texture_view, None, &self.depth_texture_view)
        }
    }

    fn update_scene_bind_group(&mut self, device: &wgpu::Device) {
        self.scene_bg = Some(create_texture_sampler_bind_group(
            device,
            &self.bloom_bind_group_layout,
            &self.scene_texture_view,
            &self.bloom_sampler,
        ));
    }

    /// Executes the mip-chain bloom pyramid (when active) and final tonemapping composite pass.
    ///
    /// When `bloom_enabled` is `false` or intensity is `0.0`, all downsample/upsample passes
    /// are bypassed cleanly and only the tonemapping composite executes onto `surface_view`.
    pub fn execute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        surface_view: &wgpu::TextureView,
        queue: &wgpu::Queue,
        bloom_enabled: bool,
    ) {
        if !bloom_enabled {
            self.set_bloom_intensity(queue, 0.0);
        } else {
            self.set_bloom_params(queue, self.last_uploaded_params);
        }

        let (Some(scene_bg), Some(top_bloom_bg)) = (
            self.scene_bg.as_ref(),
            self.bloom_mips.top_sample_bind_group(),
        ) else {
            return;
        };

        if bloom_enabled && self.last_uploaded_params.intensity > 0.0 {
            self.bloom_mips.encode_pyramid(
                encoder,
                &self.bloom_pipelines,
                scene_bg,
                &self.bloom_params_bind_group,
            );
        }

        encode_fullscreen_pass(
            encoder,
            surface_view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &self.bloom_pipelines.composite,
            &[scene_bg, &self.bloom_params_bind_group, top_bloom_bg],
        );
    }
}