// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use super::RenderState;
use crate::graphics_settings::{FpsLimit, GraphicsSettings};
use ae_camera::{Camera, ProjectionMode, ViewportRect};
use cgmath::InnerSpace;

/// Helper function to choose the optimal WGPU `PresentMode` based on the requested `FpsLimit` and GPU capabilities.
///
/// Prioritizes `Mailbox` as first priority because it provides the highest frame-queue swap throughput
/// without causing DX12 driver teardown stalls. Falls back to `AutoNoVsync`, `Immediate`, and `Fifo`.
pub(crate) fn choose_present_mode(
    limit: FpsLimit,
    supported: &[wgpu::PresentMode],
) -> wgpu::PresentMode {
    match limit {
        FpsLimit::Uncapped | FpsLimit::Limit120 => {
            if supported.contains(&wgpu::PresentMode::Mailbox) {
                wgpu::PresentMode::Mailbox
            } else if supported.contains(&wgpu::PresentMode::AutoNoVsync) {
                wgpu::PresentMode::AutoNoVsync
            } else if supported.contains(&wgpu::PresentMode::Immediate) {
                wgpu::PresentMode::Immediate
            } else {
                wgpu::PresentMode::Fifo
            }
        }
        FpsLimit::Limit60 => {
            if supported.contains(&wgpu::PresentMode::AutoVsync) {
                wgpu::PresentMode::AutoVsync
            } else {
                wgpu::PresentMode::Fifo
            }
        }
    }
}

/// Default swap-chain frame latency (number of frames queued ahead on GPU).
///
/// Uses `2` to enable double-buffered CPU-GPU pipelining. CPU prepares frame N
/// while GPU renders frame N-1, maximizing throughput without input lag.
pub(crate) const DEFAULT_FRAME_LATENCY: u32 = 2;

/// Determines the swap-chain frame latency (number of frames buffered ahead of display).
///
/// Returns `DEFAULT_FRAME_LATENCY` (`2`) to allow double-buffered CPU-GPU pipelining.
#[inline]
pub(crate) fn choose_frame_latency(_limit: FpsLimit) -> u32 {
    DEFAULT_FRAME_LATENCY
}

impl RenderState {
    /// Initializes the full WGPU backend: adapter, device, surface, pipelines,
    /// shadow system, post-processing, and camera from any `wgpu::SurfaceTarget<'static>`.
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<(Self, Camera), String> {
        let size = super::engine::RenderSurfaceSize::new(width, height);

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::from_build_config(),
            backend_options: wgpu::BackendOptions::default(),
            display: Default::default(),
            memory_budget_thresholds: Default::default(),
        });

        let surface = instance
            .create_surface(target)
            .map_err(|e| format!("Failed to create WGPU surface: {e}"))?;

        let adapter_opt = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await;

        let adapter = match adapter_opt {
            Ok(a) => a,
            Err(e) => {
                core::hint::cold_path();
                return Err(format!(
                    "No compatible graphics card found! Aeon Engine requires Vulkan, DX12, or Metal support.\nError: {:?}",
                    e
                ));
            }
        };

        let optional_features = wgpu::Features::POLYGON_MODE_LINE
            | wgpu::Features::INDIRECT_FIRST_INSTANCE
            | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            | wgpu::Features::TIMESTAMP_QUERY
            | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        let supported_features = adapter.features() & optional_features;

        let device_result = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: supported_features,
                required_limits: adapter.limits(),
                label: None,
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
                experimental_features: Default::default(),
            })
            .await;

        let (device, queue) = match device_result {
            Ok(res) => res,
            Err(e) => {
                core::hint::cold_path();
                return Err(format!(
                    "Failed to establish graphics card connection:\n\n{}",
                    e
                ));
            }
        };

        let initial_msaa = 4;
        let graphics_settings = GraphicsSettings {
            msaa_samples: initial_msaa,
            ..Default::default()
        };

        let surface_caps = surface.get_capabilities(&adapter);
        let fallback_format = *surface_caps
            .formats
            .first()
            .ok_or_else(|| "Swapchain surface reported no supported texture formats".to_string())?;
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(fallback_format);
        let alpha_mode = *surface_caps
            .alpha_modes
            .first()
            .ok_or_else(|| "Swapchain surface reported no supported alpha modes".to_string())?;
        let supported_present_modes = surface_caps.present_modes;
        let present_mode =
            choose_present_mode(graphics_settings.fps_limit, &supported_present_modes);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            // Frame latency: 2 for all modes — enables double-buffered CPU-GPU pipelining.
            // CPU prepares frame N while GPU renders frame N-1, maximizing throughput.
            desired_maximum_frame_latency: choose_frame_latency(graphics_settings.fps_limit),
            color_space: wgpu::SurfaceColorSpace::Srgb,
        };
        surface.configure(&device, &config);

        // --- CAMERA SETUP ---
        let pos = cgmath::Point3::<f32>::new(0.0, 5.0, -10.0);
        let target = cgmath::Point3::<f32>::new(0.0, 0.0, 0.0);
        let dir = (target - pos).normalize();
        let pitch = dir.y.asin();
        let yaw = dir.z.atan2(dir.x);

        let camera = Camera {
            position: pos,
            yaw: cgmath::Rad(yaw),
            pitch: cgmath::Rad(pitch),
            aspect: config.width as f32 / config.height as f32,
            fovy: 45.0,
            znear: 0.1,
            zfar: 2000.0,
            mode: ProjectionMode::Perspective,
            ortho_scale: 15.0,
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
        };

        let mut uniforms = ae_pbr::SceneUniforms::new(&device, &queue, &camera);
        uniforms.update_pbr_config(&queue, graphics_settings.to_pbr_global_uniform());
        uniforms.update_environment(
            &queue,
            &graphics_settings.to_environment_light_config(),
            &ae_light::LightUniform::default(),
        );
        let sky_atmosphere = ae_pbr::SkyAtmosphereSystem::new(
            &device,
            &queue,
            &uniforms.sky_buffer,
            &uniforms.sky_uniform,
        );
        uniforms.set_sky_luts(
            &device,
            &sky_atmosphere.transmittance_view,
            &sky_atmosphere.sky_view,
        );
        let ibl_system = ae_pbr::IblEnvironmentSystem::new(
            &device,
            &queue,
            &uniforms.sky_bind_group_layout,
            &uniforms.sky_bind_group,
            &uniforms.sky_uniform,
            graphics_settings.pbr.ibl_resolution,
        );
        uniforms.set_global_ibl(
            &device,
            ibl_system.irradiance_view(),
            ibl_system.prefiltered_view(),
            &ibl_system.brdf_lut_view,
        );
        let geometry = crate::render::primitives::GeometrySystem::new(&device);
        let gpu_scene = super::gpu_scene::GpuSceneBuffer::new(&device);
        let gpu_culling = super::gpu_scene::GpuCullingSystem::new(&device, &queue);

        let shadow = ae_pbr::ShadowSystem::new(
            &device,
            &graphics_settings.to_cascade_config(),
            &uniforms.material_bind_group_layout,
        );

        let scene_format = ae_post_process::select_scene_hdr_format(&adapter, config.format);
        let post_process = ae_post_process::PostProcessSystem::new(
            &device,
            &queue,
            &config,
            scene_format,
            initial_msaa,
            graphics_settings.to_bloom_params(),
        );

        let pipelines = ae_pbr::PipelineManager::new(
            &device,
            &ae_pbr::PipelineConfigParams {
                camera_bgl: &uniforms.camera_bind_group_layout,
                light_bgl: &uniforms.light_bind_group_layout,
                shadow_bgl: &shadow.shadow_bind_group_layout,
                material_bgl: &uniforms.material_bind_group_layout,
                texture_bgl: &uniforms.texture_bind_group_layout,
                sky_bgl: &uniforms.sky_bind_group_layout,
                scene_format: post_process.scene_format,
                msaa_samples: initial_msaa,
            },
        );

        let outline = ae_post_process::SelectionOutlinePass::new(
            &device,
            config.format,
            &uniforms.camera_bind_group_layout,
            ae_pbr::vertex_buffer_layout(),
            ae_pbr::Instance::desc(),
        );
        let overlay_msaa_cap =
            ae_post_process::select_overlay_msaa_samples(&adapter, config.format, 4);
        let initial_overlay_msaa =
            ae_post_process::clamp_msaa_samples(initial_msaa, overlay_msaa_cap);
        let editor_overlay =
            ae_post_process::MsaaOverlayPass::new(&device, config.format, initial_overlay_msaa);

        let default_white_cpu = ae_texture::FallbackTextureGenerator::white_1x1();
        let default_white_texture = crate::render::resources::upload_raw_texture(
            &device,
            &queue,
            &uniforms.texture_bind_group_layout,
            &default_white_cpu,
        );
        let material_cache = crate::render::resources::PbrMaterialCache::new(
            &device,
            &queue,
            &uniforms.material_bind_group_layout,
        );
        let probe_cache = crate::render::resources::ReflectionProbeCache::new();

        let adapter_info = adapter.get_info();
        let gpu_profiler = super::engine::GpuPassProfiler::try_new(&device, &queue);
        let initial_gpu_timings = ae_diagnostic::GpuPassExecutionTimings {
            supported: gpu_profiler.is_some(),
            ..Default::default()
        };

        let state = Self {
            instance,
            surface: Some(surface),
            device,
            queue,
            config,
            size,
            viewport_texture: None,
            pipelines,
            uniforms,
            geometry,
            gpu_scene,
            gpu_culling,
            default_white_texture,
            material_cache,
            sky_atmosphere,
            ibl_system,
            probe_cache,
            post_process,
            shadow,
            outline,
            editor_overlay,
            overlay_msaa_cap,
            graphics_settings,
            last_viewport_rect: ViewportRect::default(),
            supported_present_modes,
            last_present_wait_secs: 0.0,
            last_render_stats: super::types::FrameRenderStats::default(),
            last_recording_timings: ae_diagnostic::RenderPassRecordingTimings::default(),
            last_gpu_upload_ms: 0.0,
            gpu_profiler,
            last_gpu_timings: initial_gpu_timings,
            adapter_info,
            frame_scratch: super::engine::RenderFrameScratch::default(),
            last_screen_space_gen: 0,
            last_ss_camera_pos: None,
        };
        Ok((state, camera))
    }

    /// Drops the active swapchain surface when the mobile/window surface is suspended
    /// (such as Android `Suspended` lifecycle) so no dangling native window handle remains bound.
    pub fn suspend_surface(&mut self) {
        self.surface = None;
    }

    /// Recreates and configures the swapchain surface from a fresh native window target
    /// (used after Android `Resumed` restores the native activity window).
    ///
    /// # Errors
    /// Returns an error string if the underlying backend fails to construct the new surface.
    pub fn recreate_surface(
        &mut self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let surface = self
            .instance
            .create_surface(target)
            .map_err(|e| format!("Failed to recreate WGPU surface on resume: {e}"))?;
        let clamped_w = width.max(1);
        let clamped_h = height.max(1);
        self.size = super::engine::RenderSurfaceSize::new(clamped_w, clamped_h);
        self.config.width = clamped_w;
        self.config.height = clamped_h;
        surface.configure(&self.device, &self.config);
        self.post_process
            .resize(&self.device, &self.config, self.post_process.msaa_samples);
        self.surface = Some(surface);
        Ok(())
    }

    /// Returns `true` when an active swapchain surface is currently bound.
    #[must_use]
    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Returns the effective hardware MSAA sample count used by the Pass 3 post-tonemap editor overlay target.
    ///
    /// Clamped between the active user `graphics_settings.msaa_samples` and adapter support for `config.format`.
    #[must_use]
    pub const fn editor_overlay_msaa_samples(&self) -> u32 {
        ae_post_process::clamp_msaa_samples(
            self.graphics_settings.msaa_samples,
            self.overlay_msaa_cap,
        )
    }

    /// Reconfigures the surface and resizes all render targets (MSAA, depth, bloom)
    /// from raw `(width, height)` dimensions without requiring `winit` types in callers.
    pub fn resize_dimensions(&mut self, width: u32, height: u32) {
        self.resize(width, height);
    }

    /// Reconfigures the surface and resizes all render targets (MSAA, depth, bloom).
    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = super::engine::RenderSurfaceSize::new(width, height);
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            if let Some(ref surface) = self.surface {
                surface.configure(&self.device, &self.config);
            }
            self.post_process
                .resize(&self.device, &self.config, self.post_process.msaa_samples);
            self.gpu_culling.hiz.invalidate_history();
        }
    }

    /// Checks if graphics settings changed and rebuilds GPU resources as needed.
    ///
    /// Returns `Some(new_msaa_count)` when MSAA sample count changed, so the caller
    /// (engine) can rebuild external systems (e.g. overlay renderers) that depend on MSAA.
    pub fn apply_settings_changes(&mut self) -> Option<u32> {
        let gs = &self.graphics_settings;
        let mut msaa_changed: Option<u32> = None;

        // --- MSAA Change ---
        if gs.msaa_samples != self.post_process.msaa_samples {
            let new_msaa = gs.msaa_samples.max(1);

            // 1. Resize post-process targets to update MSAA samples and textures
            self.post_process
                .resize(&self.device, &self.config, new_msaa);

            self.pipelines.rebuild_for_msaa(
                &self.device,
                &ae_pbr::PipelineConfigParams {
                    camera_bgl: &self.uniforms.camera_bind_group_layout,
                    light_bgl: &self.uniforms.light_bind_group_layout,
                    shadow_bgl: &self.shadow.shadow_bind_group_layout,
                    material_bgl: &self.uniforms.material_bind_group_layout,
                    texture_bgl: &self.uniforms.texture_bind_group_layout,
                    sky_bgl: &self.uniforms.sky_bind_group_layout,
                    scene_format: self.post_process.scene_format,
                    msaa_samples: new_msaa,
                },
            );

            msaa_changed = Some(new_msaa);
        }

        // --- Shadow Resolution Change ---
        let new_shadow_res = gs.shadow_resolution.as_u32();
        if self.shadow.shadow_depth_texture.size().width != new_shadow_res {
            self.shadow.resize_targets(&self.device, new_shadow_res);
            self.post_process.volumetric.invalidate_bindings();
        }

        // --- FPS Limit / Present Mode Change ---
        let new_present_mode = choose_present_mode(gs.fps_limit, &self.supported_present_modes);
        let new_latency = choose_frame_latency(gs.fps_limit);
        if self.config.present_mode != new_present_mode
            || self.config.desired_maximum_frame_latency != new_latency
        {
            self.config.present_mode = new_present_mode;
            self.config.desired_maximum_frame_latency = new_latency;
            if let Some(ref surface) = self.surface {
                surface.configure(&self.device, &self.config);
            }
            log::info!(
                "Present mode changed to {:?} (available: {:?}), frame latency={}",
                new_present_mode,
                self.supported_present_modes,
                new_latency
            );
        }

        msaa_changed
    }
}
