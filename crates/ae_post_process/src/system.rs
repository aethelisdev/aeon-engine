// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Full-screen post-processing orchestrator owning MSAA, HDR scene ping-pong targets,
//! depth, bloom pyramid, and Stage 5 screen-space Hi-Z / GTAO / SSR passes.

use crate::bloom::BloomParams;
use crate::bloom::mip_chain::{BloomMipChain, encode_fullscreen_pass};
use crate::bloom::pipelines::BloomPipelines;
use crate::exposure::{AutoExposureConfig, AutoExposurePass};
use crate::screen_space::{ScreenSpaceCameraData, ScreenSpaceConfig, ScreenSpacePass};
use crate::targets::{
    create_depth_texture, create_target_texture_and_view, create_target_view,
    sanitize_bloom_intensity, sanitize_msaa_samples,
};
use crate::volumetric::{
    VolumetricConfig, VolumetricFogPass, VolumetricLightInputs, VolumetricSyncParams,
};

struct HdrSceneSlot {
    view: wgpu::TextureView,
    bloom_bg: wgpu::BindGroup,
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

fn allocate_scene_slot(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    label: &str,
) -> (wgpu::TextureFormat, HdrSceneSlot) {
    let (texture, view) = create_target_texture_and_view(device, width, height, format, 1, label);
    let actual_format = texture.format();
    let bloom_bg = create_texture_sampler_bind_group(device, bgl, &view, sampler);
    (actual_format, HdrSceneSlot { view, bloom_bg })
}

/// Execution inputs for a single frame of [`PostProcessSystem::execute`].
pub struct PostProcessFrameParams<'a> {
    /// Final destination view receiving tonemapped display color output.
    pub surface_view: &'a wgpu::TextureView,
    /// Frame delta time in seconds driving temporal auto-exposure eye adaptation.
    pub delta_time: f32,
    /// Enables the 6-level HDR mip-chain bloom pyramid prior to tonemapping.
    pub bloom_enabled: bool,
    /// Stage 7 compute histogram auto-exposure settings for the current frame.
    pub auto_exposure: AutoExposureConfig,
    /// Completed view-projection matrix recorded for next frame's SSR temporal reprojection.
    pub completed_view_proj: Option<[[f32; 4]; 4]>,
}

/// Full-screen post-processing system managing HDR MSAA/ping-pong scene targets,
/// mip-chain bloom, Stage 5 screen-space Hi-Z / GTAO / SSR, Stage 6 volumetric fog,
/// and Stage 7 compute histogram auto-exposure.
pub struct PostProcessSystem {
    bloom_pipelines: BloomPipelines,
    pub bloom_bind_group_layout: wgpu::BindGroupLayout,
    pub bloom_params_bind_group_layout: wgpu::BindGroupLayout,
    pub bloom_params_buffer: wgpu::Buffer,
    pub bloom_params_bind_group: wgpu::BindGroup,

    scene_slot_0: HdrSceneSlot,
    scene_slot_1: Option<HdrSceneSlot>,
    active_scene_idx: usize,
    has_valid_prev_scene: bool,
    target_width: u32,
    target_height: u32,

    bloom_mips: BloomMipChain,
    pub auto_exposure: AutoExposurePass,
    pub screen_space: ScreenSpacePass,
    pub volumetric: VolumetricFogPass,

    pub msaa_samples: u32,
    pub multisampled_framebuffer: wgpu::TextureView,
    pub depth_texture_view: wgpu::TextureView,

    /// Driver-configured format of the intermediate HDR scene render target.
    pub scene_format: wgpu::TextureFormat,
    /// Surface output format targeted by the final tonemapping composite pass.
    pub surface_format: wgpu::TextureFormat,

    bloom_sampler: wgpu::Sampler,
    last_uploaded_params: BloomParams,
}

impl PostProcessSystem {
    /// Initializes bloom pipelines, MSAA framebuffer, depth texture, HDR scene slot, and screen-space passes.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: &wgpu::SurfaceConfiguration,
        requested_scene_format: wgpu::TextureFormat,
        initial_msaa: u32,
        initial_bloom_params: BloomParams,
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
                label: Some("Bloom Params & AutoExposure BGL"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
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

        let target_width = config.width.max(1);
        let target_height = config.height.max(1);
        let (scene_format, scene_slot_0) = allocate_scene_slot(
            device,
            target_width,
            target_height,
            requested_scene_format,
            &bloom_bind_group_layout,
            &bloom_sampler,
            "Scene TX 0",
        );

        let multisampled_framebuffer = create_target_view(
            device,
            target_width,
            target_height,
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
            target_width,
            target_height,
            scene_format,
            &bloom_bind_group_layout,
            &bloom_sampler,
        );

        let initial_params =
            initial_bloom_params.calibrated(bloom_mips.level_count(), config.format.is_srgb());

        use wgpu::util::DeviceExt;
        let bloom_params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Bloom Params Uniform Buffer"),
            contents: bytemuck::bytes_of(&initial_params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let mut auto_exposure = AutoExposurePass::new(device);
        auto_exposure.bind_scene_slot(device, 0, &scene_slot_0.view);

        let bloom_params_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bloom Params BG"),
            layout: &bloom_params_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bloom_params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: auto_exposure.exposure_buffer().as_entire_binding(),
                },
            ],
        });

        Self {
            bloom_pipelines,
            bloom_bind_group_layout,
            bloom_params_bind_group_layout,
            bloom_params_buffer,
            bloom_params_bind_group,
            scene_slot_0,
            scene_slot_1: None,
            active_scene_idx: 0,
            has_valid_prev_scene: false,
            target_width,
            target_height,
            bloom_mips,
            auto_exposure,
            screen_space: ScreenSpacePass::new(device, queue),
            volumetric: VolumetricFogPass::new(device, scene_format),
            msaa_samples,
            multisampled_framebuffer,
            depth_texture_view,
            scene_format,
            surface_format: config.format,
            bloom_sampler,
            last_uploaded_params: initial_params,
        }
    }

    /// Rebuilds intermediate render targets, mip pyramid, and bind groups after resize or MSAA change.
    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        msaa_samples: u32,
    ) {
        self.msaa_samples = sanitize_msaa_samples(msaa_samples);
        self.target_width = config.width.max(1);
        self.target_height = config.height.max(1);

        if self.msaa_samples > 1 {
            self.multisampled_framebuffer = create_target_view(
                device,
                self.target_width,
                self.target_height,
                self.scene_format,
                self.msaa_samples,
                "MSAA FB",
            );
        }
        self.depth_texture_view =
            create_depth_texture(device, config, self.msaa_samples, "depth_texture");
        let (actual_fmt, slot_0) = allocate_scene_slot(
            device,
            self.target_width,
            self.target_height,
            self.scene_format,
            &self.bloom_bind_group_layout,
            &self.bloom_sampler,
            "Scene TX 0",
        );
        self.scene_format = actual_fmt;
        self.scene_slot_0 = slot_0;
        self.scene_slot_1 = None;
        self.active_scene_idx = 0;
        self.has_valid_prev_scene = false;
        self.auto_exposure
            .bind_scene_slot(device, 0, &self.scene_slot_0.view);
        self.auto_exposure.clear_scene_slot(1);
        self.screen_space.invalidate_scene_bindings();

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
            self.target_width,
            self.target_height,
            self.scene_format,
            &self.bloom_bind_group_layout,
            &self.bloom_sampler,
        );
        self.volumetric
            .ensure_scene_format(device, self.scene_format);
        self.volumetric.invalidate_bindings();
    }

    /// Synchronizes Stage 5 screen-space targets and the SSR secondary HDR ping-pong buffer.
    ///
    /// Frees secondary buffers immediately when SSR or screen-space features are disabled (`0` extra VRAM).
    pub fn sync_screen_space(&mut self, device: &wgpu::Device, config: ScreenSpaceConfig) {
        let needs_ping_pong = config.is_ssr_active();
        let mut force_rebind = false;

        if needs_ping_pong && self.scene_slot_1.is_none() {
            let (_, slot_1) = allocate_scene_slot(
                device,
                self.target_width,
                self.target_height,
                self.scene_format,
                &self.bloom_bind_group_layout,
                &self.bloom_sampler,
                "Scene TX 1 (SSR Ping-Pong)",
            );
            self.scene_slot_1 = Some(slot_1);
            if let Some(ref s1) = self.scene_slot_1 {
                self.auto_exposure.bind_scene_slot(device, 1, &s1.view);
            }
            self.active_scene_idx = 0;
            self.has_valid_prev_scene = false;
            force_rebind = true;
        } else if !needs_ping_pong && self.scene_slot_1.is_some() {
            self.scene_slot_1 = None;
            self.auto_exposure.clear_scene_slot(1);
            self.active_scene_idx = 0;
            self.has_valid_prev_scene = false;
            force_rebind = true;
        }

        let slot1_view = self
            .scene_slot_1
            .as_ref()
            .map_or(&self.scene_slot_0.view, |s| &s.view);
        self.screen_space.sync_targets(
            device,
            self.target_width,
            self.target_height,
            config,
            [&self.scene_slot_0.view, slot1_view],
            force_rebind,
        );
    }

    /// Synchronizes Stage 6 volumetric fog half-res targets against the active Z-prepass depth & CSM views.
    pub fn sync_volumetric(
        &mut self,
        device: &wgpu::Device,
        config: VolumetricConfig,
        shadow_array_view: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
    ) {
        let prepass_gen = self.screen_space.generation();
        let prepass_depth = self.screen_space.prepass_targets().map(|(d, _)| d);
        self.volumetric.sync_targets(
            device,
            VolumetricSyncParams {
                full_width: self.target_width,
                full_height: self.target_height,
                config,
                prepass_gen,
                prepass_depth_view: prepass_depth,
                shadow_array_view,
                shadow_sampler,
            },
        );
    }

    /// Executes half-res CSM-shadowed volumetric raymarch and bilateral upsample composite onto
    /// the resolved single-sample HDR scene texture right before Bloom, returning the number of
    /// compute dispatches recorded onto `encoder`.
    pub fn execute_volumetric_composite(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        inputs: &VolumetricLightInputs,
        config: VolumetricConfig,
    ) -> u32 {
        let scene_view = if self.active_scene_idx == 1 {
            if let Some(ref slot_1) = self.scene_slot_1 {
                &slot_1.view
            } else {
                &self.scene_slot_0.view
            }
        } else {
            &self.scene_slot_0.view
        };
        self.volumetric
            .execute(encoder, queue, scene_view, inputs, config)
    }

    /// Runs Hi-Z `MIN` generation, GTAO, and Hi-Z SSR compute passes after Z-Prepass, returning
    /// the number of compute dispatches recorded onto `encoder`.
    pub fn execute_screen_space_compute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        camera: &ScreenSpaceCameraData,
        config: ScreenSpaceConfig,
    ) -> u32 {
        let prev_slot_idx = 1usize.saturating_sub(self.active_scene_idx);
        let has_prev = self.has_valid_prev_scene && self.scene_slot_1.is_some();
        self.screen_space.execute_compute_passes(
            encoder,
            queue,
            camera,
            config,
            prev_slot_idx,
            has_prev,
        )
    }

    /// Returns active Z-prepass depth metadata `(depth_view, width, height, generation)` when allocated.
    #[inline]
    #[must_use]
    pub fn prepass_depth_target(&self) -> Option<(&wgpu::TextureView, u32, u32, u64)> {
        self.screen_space.prepass_depth_target()
    }

    /// Invalidates SSR temporal reprojection history (call when bypassing 3D passes or switching cameras).
    #[inline]
    pub fn invalidate_screen_space_history(&mut self) {
        self.has_valid_prev_scene = false;
        self.active_scene_idx = 0;
        self.screen_space.invalidate_history();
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

    fn current_scene_slot(&self) -> &HdrSceneSlot {
        if self.active_scene_idx == 1
            && let Some(ref slot_1) = self.scene_slot_1
        {
            return slot_1;
        }
        &self.scene_slot_0
    }

    /// Returns the active `(width, height)` pixel dimensions of the HDR post-process targets.
    #[must_use]
    pub const fn target_size(&self) -> (u32, u32) {
        (self.target_width, self.target_height)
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
        let resolve_view = &self.current_scene_slot().view;
        if self.msaa_samples > 1 {
            (
                &self.multisampled_framebuffer,
                Some(resolve_view),
                &self.depth_texture_view,
            )
        } else {
            (resolve_view, None, &self.depth_texture_view)
        }
    }

    /// Executes compute histogram auto-exposure (when enabled), mip-chain bloom pyramid,
    /// and the final tonemapping composite pass, returning compute dispatches recorded onto `encoder`.
    ///
    /// When `bloom_enabled` is `false` or intensity is `0.0`, all downsample/upsample passes
    /// are bypassed cleanly and only the tonemapping composite executes onto `surface_view`.
    /// When `completed_view_proj` is `Some` and SSR ping-pong is active, swaps the HDR scene slot
    /// cleanly for next frame's reprojection.
    pub fn execute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        params: PostProcessFrameParams<'_>,
    ) -> u32 {
        if !params.bloom_enabled {
            self.set_bloom_intensity(queue, 0.0);
        } else {
            self.set_bloom_params(queue, self.last_uploaded_params);
        }

        let compute_dispatches = self.auto_exposure.execute(
            encoder,
            queue,
            self.active_scene_idx,
            (self.target_width, self.target_height),
            params.delta_time,
            params.auto_exposure,
        );

        let Some(top_bloom_bg) = self.bloom_mips.top_sample_bind_group() else {
            return compute_dispatches;
        };
        let scene_bg = &self.current_scene_slot().bloom_bg;

        if params.bloom_enabled && self.last_uploaded_params.intensity > 0.0 {
            self.bloom_mips.encode_pyramid(
                encoder,
                &self.bloom_pipelines,
                scene_bg,
                &self.bloom_params_bind_group,
            );
        }

        encode_fullscreen_pass(
            encoder,
            params.surface_view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &self.bloom_pipelines.composite,
            &[scene_bg, &self.bloom_params_bind_group, top_bloom_bg],
        );

        if let Some(vp) = params.completed_view_proj {
            self.screen_space.record_completed_camera(vp);
            if self.scene_slot_1.is_some() {
                self.active_scene_idx = 1usize.saturating_sub(self.active_scene_idx);
                self.has_valid_prev_scene = true;
            }
        }
        compute_dispatches
    }

    /// Returns a single-sample `Depth32Float` depth view matching `(width, height)` when available
    /// (from the active Z-prepass target or a `1x` non-MSAA forward target), or `None` otherwise.
    #[must_use]
    pub fn resolved_1x_depth_view(&self, width: u32, height: u32) -> Option<&wgpu::TextureView> {
        if let Some((view, dw, dh, _)) = self.screen_space.prepass_depth_target()
            && dw == width
            && dh == height
        {
            return Some(view);
        }
        (self.msaa_samples == 1 && self.target_width == width && self.target_height == height)
            .then_some(&self.depth_texture_view)
    }
}
