// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated 3D GPU render pipelines, sky/IBL LUTs, cascaded shadows, GPU culling, and post-processing.
//!
//! Separated from [`super::state::RenderState`] so pure 2D sessions avoid compiling 3D PBR/shadow/
//! compute shaders and allocating 3D LUT, shadow atlas, MSAA HDR, and Hi-Z VRAM targets.

use super::frame::forward::{PreparedModelBatch, TransparentSubmeshDraw};
use super::state::RenderSurfaceSize;
use crate::graphics_settings::GraphicsSettings;
use crate::render::viewport_texture::ViewportTexture;
use ae_camera::Camera;

/// Persistent per-frame 3D scratch buffers reused across renders to eliminate hot-path heap allocations.
#[derive(Default)]
pub struct RenderFrameScratch {
    /// Combined flat instance data uploaded to GPU instance buffer.
    pub all_instances: Vec<ae_pbr::Instance>,
    /// Per-instance GPU `material_palette` indices (`@location(12)`) aligned 1:1 with `all_instances`.
    pub all_instance_materials: Vec<ae_pbr::InstanceMaterialIndex>,
    /// Compacted frame palette (`slot 0 = default`, `1..=N = scene.material_overrides`) uploaded to
    /// `@group(0) @binding(2) material_palette`.
    pub material_palette: Vec<ae_pbr::PbrMaterialUniform>,
    /// Flattened fallback primitive buckets populated only when GPU-indirect mode runs with mixed
    /// mirrored/double-sided/textured/probe-local primitives.
    pub fallback_primitives: [Vec<ae_pbr::RenderInstanceItem>; 6],
    /// Flattened model instance items referencing textures and reflection states.
    pub model_instances: Vec<ae_pbr::RenderInstanceItem>,
    /// Active 3D model batches prepared for the current frame.
    pub model_batches: Vec<PreparedModelBatch>,
    /// Instance buffer start offsets mapped by model asset handle.
    pub model_starts: std::collections::HashMap<crate::asset::AssetHandle, usize>,
    /// Sorted transparent model submesh draw operations.
    pub transparent_model_draws: Vec<TransparentSubmeshDraw>,
    /// Reusable unified back-to-front transparent queue mixing models, sprites, and ribbons.
    pub unified_transparent_queue: Vec<super::frame::forward_types::UnifiedTransparentItem>,
    /// Reusable model index counts scratch passed to [`crate::render::gpu_scene::GpuCullingSystem`].
    pub model_index_counts: Vec<u32>,
}

impl RenderFrameScratch {
    /// Clears all scratch buffers while retaining allocated heap capacities.
    pub fn clear(&mut self) {
        self.all_instances.clear();
        self.all_instance_materials.clear();
        self.material_palette.clear();
        for fallback in &mut self.fallback_primitives {
            fallback.clear();
        }
        self.model_instances.clear();
        self.model_batches.clear();
        self.model_starts.clear();
        self.transparent_model_draws.clear();
        self.unified_transparent_queue.clear();
        self.model_index_counts.clear();
    }

    /// Sorts transparent model submesh draws back-to-front (descending distance) for correct alpha blending.
    #[inline]
    pub fn sort_transparent_model_draws(&mut self) {
        if self.transparent_model_draws.len() > 1 {
            self.transparent_model_draws
                .sort_unstable_by(|a, b| b.sort_key.total_cmp(&a.sort_key));
        }
    }

    /// Appends primitive `items` into `all_instances` and `all_instance_materials`, returning the
    /// starting element offset inside the flat instance buffer.
    #[inline]
    pub fn push_primitives(
        &mut self,
        items: &[ae_pbr::RenderInstanceItem],
        material_overrides: &[ae_plugin_api::PbrMaterial],
    ) -> usize {
        let start = self.all_instances.len();
        self.all_instances
            .extend(items.iter().map(|item| item.instance));
        self.all_instance_materials.extend(items.iter().map(|item| {
            super::frame::forward_types::primitive_instance_material_index(
                material_overrides,
                item.material_id,
                item.texture,
            )
        }));
        start
    }

    /// Appends primitive `items` while remapping `@location(12)` palette indices through `remap_id`
    /// so direct fallback draws match a canonical GPU material palette table.
    #[inline]
    pub fn push_primitives_mapped<F>(
        &mut self,
        items: &[ae_pbr::RenderInstanceItem],
        material_overrides: &[ae_plugin_api::PbrMaterial],
        mut remap_id: F,
    ) -> usize
    where
        F: FnMut(u32, &ae_plugin_api::PbrMaterial) -> u32,
    {
        let start = self.all_instances.len();
        self.all_instances
            .extend(items.iter().map(|item| item.instance));
        self.all_instance_materials.extend(items.iter().map(|item| {
            super::frame::forward_types::primitive_instance_material_index_mapped(
                material_overrides,
                item.material_id,
                item.texture,
                &mut remap_id,
            )
        }));
        start
    }

    /// Rebuilds the compacted GPU material palette (`slot 0 = default`, `1..=N = material_overrides`).
    pub fn populate_material_palette(&mut self, material_overrides: &[ae_plugin_api::PbrMaterial]) {
        self.material_palette.clear();
        self.material_palette.reserve(1 + material_overrides.len());
        self.material_palette
            .push(ae_pbr::PbrMaterialUniform::default());
        self.material_palette.extend(
            material_overrides
                .iter()
                .map(|mat| ae_pbr::PbrMaterialUniform::from_component(mat, 0)),
        );
    }
}

/// Complete 3D PBR, sky atmosphere, global/local IBL, cascaded shadow, GPU-indirect culling,
/// and HDR post-processing subsystem allocated exclusively when 3D rendering is active.
pub struct Render3DState {
    pub pipelines: ae_pbr::PipelineManager,
    pub uniforms: ae_pbr::SceneUniforms,
    pub geometry: crate::render::primitives::GeometrySystem,
    /// Retained GPU instance & metadata buffers paired with incremental delta slot allocation.
    pub gpu_scene: crate::render::gpu_scene::GpuSceneBuffer,
    /// GPU compute frustum + previous-frame `MAX` Hi-Z occlusion culling pipeline and indirect buffers.
    pub gpu_culling: crate::render::gpu_scene::GpuCullingSystem,
    /// Deduplicated GPU cache of `@group(3)` PBR material buffers and 7-slot bind groups.
    pub material_cache: crate::render::resources::PbrMaterialCache,
    /// Precomputed physical Hillaire Sky-Atmosphere LUT orchestrator (`Transmittance`, `MultiScatter`, `SkyView`).
    pub sky_atmosphere: ae_pbr::SkyAtmosphereSystem,
    /// Precomputed global Split-Sum IBL (`BRDF LUT`, `Irradiance`, 5-mip `Prefilter`) orchestrator.
    pub ibl_system: ae_pbr::IblEnvironmentSystem,
    /// Cached localized `@group(1)` cubemaps and bindings for active `ReflectionProbe` entities.
    pub probe_cache: crate::render::resources::ReflectionProbeCache,
    pub post_process: ae_post_process::PostProcessSystem,
    pub shadow: ae_pbr::ShadowSystem,
    /// Cached WGSL shader bank, dual samplers, and color/`ShadowDepth` pipelines for `LineRenderer`.
    pub line_pipelines: crate::render::line::LinePipelineCache,
    /// Static dirty-flag and per-view dynamic GPU mesh cache for `LineRenderer` ribbons.
    pub line_cache: crate::render::line::LineMeshCache,
    /// Reusable per-cascade shadow draw lists and cutout bind groups for `LineRenderer`.
    pub line_shadow_scratch: crate::render::line::LineShadowPrepScratch,
    /// Reusable opaque/transparent color draw lists and `@group(3)` bind groups for `LineRenderer`.
    pub line_color_scratch: crate::render::line::LineColorPrepScratch,
    /// Accumulated elapsed time in seconds driving GPU-side `LineRenderer` UV scrolling.
    pub line_elapsed_time: f32,
    pub outline: ae_post_process::SelectionOutlinePass,
    /// Persistent frame scratch buffers for zero-allocation 3D rendering in hot paths.
    pub frame_scratch: RenderFrameScratch,
    /// Last synced [`ae_post_process::ScreenSpacePass::generation`] revision for `@group(1)` bindings.
    pub last_screen_space_gen: u64,
    /// Previous frame eye world coordinates for detecting large camera jumps that invalidate SSR history.
    pub last_ss_camera_pos: Option<[f32; 3]>,
}

/// GPU byte totals contributed exclusively by [`Render3DState`].
pub(crate) struct Vram3DBreakdown {
    pub mesh_index_bytes: usize,
    pub dynamic_uniform_bytes: usize,
    pub render_target_bytes: usize,
}

/// Construction parameters required to initialize [`Render3DState`] on an active GPU device.
pub(crate) struct Render3DCreateParams<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub config: &'a wgpu::SurfaceConfiguration,
    pub scene_format: wgpu::TextureFormat,
    pub graphics_settings: &'a GraphicsSettings,
    pub camera: &'a Camera,
}

impl Render3DState {
    /// Initializes all 3D PBR pipelines, sky LUTs, IBL cubemaps, shadow maps, culling compute
    /// systems, and HDR post-processing targets on the shared GPU device.
    #[must_use]
    pub(crate) fn new(params: Render3DCreateParams<'_>) -> Self {
        let Render3DCreateParams {
            device,
            queue,
            config,
            scene_format,
            graphics_settings,
            camera,
        } = params;

        let mut uniforms = ae_pbr::SceneUniforms::new(device, queue, camera);
        uniforms.update_pbr_config(queue, graphics_settings.to_pbr_global_uniform());
        uniforms.update_environment(
            queue,
            &graphics_settings.to_environment_light_config(),
            &ae_light::LightUniform::default(),
        );
        let sky_atmosphere = ae_pbr::SkyAtmosphereSystem::new(
            device,
            queue,
            &uniforms.sky_buffer,
            &uniforms.sky_uniform,
        );
        uniforms.set_sky_luts(
            device,
            &sky_atmosphere.transmittance_view,
            &sky_atmosphere.sky_view,
        );
        let ibl_system = ae_pbr::IblEnvironmentSystem::new(
            device,
            queue,
            &uniforms.sky_bind_group_layout,
            &uniforms.sky_bind_group,
            &uniforms.sky_uniform,
            graphics_settings.pbr.ibl_resolution,
        );
        uniforms.set_global_ibl(
            device,
            ibl_system.irradiance_view(),
            ibl_system.prefiltered_view(),
            &ibl_system.brdf_lut_view,
        );

        let geometry = crate::render::primitives::GeometrySystem::new(device);
        let gpu_scene = crate::render::gpu_scene::GpuSceneBuffer::new(device);
        let gpu_culling = crate::render::gpu_scene::GpuCullingSystem::new(device, queue);
        let shadow = ae_pbr::ShadowSystem::new(
            device,
            &graphics_settings.to_cascade_config(),
            &uniforms.material_bind_group_layout,
        );
        let msaa_samples = graphics_settings.msaa_samples.max(1);
        let post_process = ae_post_process::PostProcessSystem::new(
            device,
            queue,
            config,
            scene_format,
            msaa_samples,
            graphics_settings.to_bloom_params(),
        );
        let pipelines = ae_pbr::PipelineManager::new(
            device,
            &ae_pbr::PipelineConfigParams {
                camera_bgl: &uniforms.camera_bind_group_layout,
                light_bgl: &uniforms.light_bind_group_layout,
                shadow_bgl: &shadow.shadow_bind_group_layout,
                material_bgl: &uniforms.material_bind_group_layout,
                texture_bgl: &uniforms.texture_bind_group_layout,
                sky_bgl: &uniforms.sky_bind_group_layout,
                scene_format: post_process.scene_format,
                msaa_samples,
            },
        );
        let outline = ae_post_process::SelectionOutlinePass::new(
            device,
            config.format,
            &uniforms.camera_bind_group_layout,
            ae_pbr::vertex_buffer_layout(),
            ae_pbr::Instance::desc(),
        );
        let material_cache = crate::render::resources::PbrMaterialCache::new(
            device,
            queue,
            &uniforms.material_bind_group_layout,
        );
        let line_pipelines = crate::render::line::LinePipelineCache::new(
            device,
            crate::render::line::LinePipelineLayouts {
                camera_bgl: &uniforms.camera_bind_group_layout,
                light_bgl: &uniforms.light_bind_group_layout,
                shadow_bgl: &shadow.shadow_bind_group_layout,
                light_space_vs_bgl: &shadow.light_space_bgl_vs,
            },
        );
        let probe_cache = crate::render::resources::ReflectionProbeCache::new();

        Self {
            pipelines,
            uniforms,
            geometry,
            gpu_scene,
            gpu_culling,
            material_cache,
            sky_atmosphere,
            ibl_system,
            probe_cache,
            post_process,
            shadow,
            line_pipelines,
            line_cache: crate::render::line::LineMeshCache::new(),
            line_shadow_scratch: crate::render::line::LineShadowPrepScratch::default(),
            line_color_scratch: crate::render::line::LineColorPrepScratch::default(),
            line_elapsed_time: 0.0,
            outline,
            frame_scratch: RenderFrameScratch::default(),
            last_screen_space_gen: 0,
            last_ss_camera_pos: None,
        }
    }

    /// Resizes 3D post-process targets and invalidates temporal Hi-Z history for swapchain changes.
    pub(crate) fn resize_surface_targets(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
    ) {
        self.post_process
            .resize(device, config, self.post_process.msaa_samples);
        self.gpu_culling.hiz.invalidate_history();
    }

    /// Updates 3D MSAA pipelines and cascade shadow resolution when `graphics_settings` change.
    pub(crate) fn apply_settings_changes(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        gs: &GraphicsSettings,
    ) -> Option<u32> {
        let mut msaa_changed = None;
        if gs.msaa_samples != self.post_process.msaa_samples {
            let new_msaa = gs.msaa_samples.max(1);
            self.post_process.resize(device, config, new_msaa);
            self.pipelines.rebuild_for_msaa(
                device,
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

        let new_shadow_res = gs.shadow_resolution.as_u32();
        if self.shadow.shadow_depth_texture.size().width != new_shadow_res {
            self.shadow.resize_targets(device, new_shadow_res);
            self.post_process.volumetric.invalidate_bindings();
        }
        msaa_changed
    }

    /// Computes VRAM allocations owned exclusively by 3D rendering subsystems.
    #[must_use]
    pub(crate) fn vram_bytes(
        &self,
        size: RenderSurfaceSize,
        viewport_texture: &Option<ViewportTexture>,
        graphics_settings: &GraphicsSettings,
    ) -> Vram3DBreakdown {
        let vertex_size = std::mem::size_of::<ae_mesh::Vertex>();
        let mut mesh_index_bytes: usize = 0;
        mesh_index_bytes += self.geometry.triangle_num_vertices as usize * vertex_size;
        mesh_index_bytes += 36 * vertex_size;
        mesh_index_bytes += 6 * vertex_size;
        mesh_index_bytes += 6 * vertex_size;
        mesh_index_bytes += self.geometry.sphere_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.cylinder_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.capsule_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.torus_num_vertices as usize * vertex_size;

        let mut dynamic_uniform_bytes: usize = 0;
        dynamic_uniform_bytes += self.geometry.instance_buffer_capacity
            * (ae_pbr::INSTANCE_SIZE + ae_pbr::INSTANCE_MATERIAL_INDEX_SIZE);
        dynamic_uniform_bytes += self.uniforms.material_palette_capacity
            * std::mem::size_of::<ae_pbr::PbrMaterialUniform>();
        dynamic_uniform_bytes += self.gpu_scene.vram_bytes();
        dynamic_uniform_bytes += self.gpu_culling.vram_bytes();
        dynamic_uniform_bytes += 1024 + 512;

        let mut render_target_bytes: usize = 2048 * 2048 * 4;
        render_target_bytes += ae_post_process::estimate_post_process_vram_bytes(
            size.width,
            size.height,
            graphics_settings.msaa_samples,
            self.post_process.scene_format,
        );
        render_target_bytes += ae_post_process::estimate_auto_exposure_vram_bytes();
        if self.post_process.screen_space.has_targets() {
            let (ss_w, ss_h) = viewport_texture
                .as_ref()
                .map_or((size.width, size.height), |vt| (vt.width, vt.height));
            render_target_bytes += ae_post_process::estimate_screen_space_vram_bytes(ss_w, ss_h);
            if self.post_process.volumetric.has_targets() {
                render_target_bytes += ae_post_process::estimate_volumetric_vram_bytes(ss_w, ss_h);
            }
        }

        Vram3DBreakdown {
            mesh_index_bytes,
            dynamic_uniform_bytes,
            render_target_bytes,
        }
    }
}
