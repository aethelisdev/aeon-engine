// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use super::frame::forward::{PreparedModelBatch, TransparentSubmeshDraw};
use crate::render::viewport_texture::ViewportTexture;
use ae_camera::ViewportRect;

/// Physical pixel extent of the target swapchain surface without `winit` dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderSurfaceSize {
    /// Surface width in physical pixels.
    pub width: u32,
    /// Surface height in physical pixels.
    pub height: u32,
}

impl RenderSurfaceSize {
    /// Creates a physical surface extent from `(width, height)`.
    #[inline]
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// Persistent per-frame scratch buffers reused across renders to eliminate heap allocations in the hot path.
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
        self.model_index_counts.clear();
    }

    /// Sorts transparent model submesh draws back-to-front (descending distance) for correct alpha blending.
    ///
    /// Uses in-place pattern-defeating quicksort (pdqsort) with branchless IEEE-754 `f32::total_cmp`.
    /// Runs in $O(N)$ linear time on already-sorted or nearly-sorted frames with zero heap allocations.
    /// Handles NaN and infinity values consistently without panic or undefined sorting behavior.
    #[inline]
    pub fn sort_transparent_model_draws(&mut self) {
        if self.transparent_model_draws.len() > 1 {
            self.transparent_model_draws
                .sort_unstable_by(|a, b| b.distance_sq.total_cmp(&a.distance_sq));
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

/// Options containing viewport visualization flags and timing inputs.
#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    pub grid_enabled: bool,
    /// Cell spacing scale multiplier for the 3D viewport infinite ground grid (e.g., 0.1, 1.0, 5.0, 10.0).
    pub grid_scale: f32,
    pub wireframe_enabled: bool,
    pub scale_factor: f32,
    /// Frame delta time in seconds driving temporal post-process systems such as auto-exposure.
    pub delta_time: f32,
    /// Indicates whether the active viewport is running in 2D dimension mode.
    ///
    /// When `true`, completely bypasses all 3D shadow cascades, 3D PBR forward passes,
    /// and 3D silhouette outlines, delegating rendering to the isolated 2D pipeline.
    pub is_2d_mode: bool,
}

/// Central render state owning all WGPU resources: device, queue, surface,
/// pipeline manager, uniforms, geometry system, post-processing, and shadow cascades.
pub struct RenderState {
    pub instance: wgpu::Instance,
    pub surface: Option<wgpu::Surface<'static>>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: RenderSurfaceSize,
    pub viewport_texture: Option<ViewportTexture>,

    pub pipelines: ae_pbr::PipelineManager,
    pub uniforms: ae_pbr::SceneUniforms,
    pub geometry: crate::render::primitives::GeometrySystem,
    /// Retained GPU instance & metadata buffers paired with incremental delta slot allocation.
    pub gpu_scene: crate::render::gpu_scene::GpuSceneBuffer,
    /// GPU compute frustum + previous-frame `MAX` Hi-Z occlusion culling pipeline and indirect buffers.
    pub gpu_culling: crate::render::gpu_scene::GpuCullingSystem,
    pub default_white_texture: crate::render::TextureAsset,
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
    pub outline: ae_post_process::SelectionOutlinePass,
    /// Optional hardware-MSAA pass and premultiplied composite for post-tonemap editor overlays.
    pub editor_overlay: ae_post_process::MsaaOverlayPass,
    /// Maximum hardware MSAA sample count supported by `config.format` for `editor_overlay`.
    pub overlay_msaa_cap: u32,

    // Settings
    pub graphics_settings: crate::graphics_settings::GraphicsSettings,
    /// Cached 3D viewport rect from the last completed UI frame.
    /// Updated every frame after UI renders. Used for mouse-in-viewport detection.
    pub last_viewport_rect: ViewportRect,
    /// Cached list of present modes supported by the surface on this GPU adapter.
    pub supported_present_modes: Vec<wgpu::PresentMode>,
    /// Wall-clock seconds spent blocking inside `get_current_texture()` + `present()`.
    ///
    /// On Windows DX12 when DXGI ALLOW_TEARING is unavailable, these calls block at
    /// VSync rate (~16.7ms at 60Hz). This value is subtracted from `time.delta_time`
    /// when calculating the FPS counter so that Uncapped mode displays the engine's
    /// true compute throughput rather than the display refresh rate.
    pub last_present_wait_secs: f32,
    /// Live rendering and geometry metrics collected during the last frame.
    pub last_render_stats: crate::render::types::FrameRenderStats,
    /// Measured CPU command buffer recording and pass orchestration timings for the last completed frame.
    pub last_recording_timings: ae_diagnostic::RenderPassRecordingTimings,
    /// Measured CPU instance buffer staging, uniform upload, material, and probe prep duration (ms).
    pub last_gpu_upload_ms: f32,
    /// Non-blocking triple-buffered hardware GPU timestamp profiler (`None` if unsupported).
    pub gpu_profiler: Option<super::gpu_profiler::GpuPassProfiler>,
    /// Latest decoded hardware GPU pass execution durations from completed timestamp readbacks.
    pub last_gpu_timings: ae_diagnostic::GpuPassExecutionTimings,
    /// Physical GPU adapter information (name, backend, device type, driver).
    pub adapter_info: wgpu::AdapterInfo,
    /// Persistent frame scratch buffers for zero-allocation rendering in hot paths.
    pub frame_scratch: RenderFrameScratch,
    /// Last synced [`ae_post_process::ScreenSpacePass::generation`] revision for `@group(1)` bindings.
    pub last_screen_space_gen: u64,
    /// Previous frame eye world coordinates for detecting large camera jumps that invalidate SSR history.
    pub last_ss_camera_pos: Option<[f32; 3]>,
}

impl RenderState {
    /// Computes a granular breakdown of allocated Video RAM (VRAM) across graphics subsystems.
    ///
    /// Calculates texture memory, static/dynamic vertex and index buffer footprints,
    /// uniform buffers, instance buffers, and render target allocations in megabytes.
    pub fn get_vram_breakdown(
        &self,
        asset_manager: &crate::asset::AssetManager,
    ) -> ae_diagnostic::VramStats {
        // 1. Textures VRAM
        let mut texture_bytes: usize = 4; // default white texture
        for (_, tex) in asset_manager.textures.iter() {
            texture_bytes += (tex.width * tex.height * 4) as usize;
        }
        if let Some(vt) = &self.viewport_texture {
            texture_bytes += (vt.width * vt.height * 4) as usize;
        }

        // 2. Mesh & Index Buffers VRAM
        let vertex_size = std::mem::size_of::<ae_mesh::Vertex>();
        let index_size = std::mem::size_of::<u32>();

        let mut mesh_index_bytes: usize = 0;
        // Primitive static vertex buffers
        mesh_index_bytes += self.geometry.triangle_num_vertices as usize * vertex_size;
        mesh_index_bytes += 36 * vertex_size; // Cube
        mesh_index_bytes += 6 * vertex_size; // Grid
        mesh_index_bytes += 6 * vertex_size; // Quad
        mesh_index_bytes += self.geometry.sphere_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.cylinder_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.capsule_num_vertices as usize * vertex_size;
        mesh_index_bytes += self.geometry.torus_num_vertices as usize * vertex_size;

        // Model assets
        for (_, model) in asset_manager.models.iter() {
            mesh_index_bytes += model.raw_vertices.len() * vertex_size;
            mesh_index_bytes += model.raw_indices.len() * index_size;
        }

        // 3. Dynamic Instance & Scene Uniform Buffers
        let mut dynamic_uniform_bytes: usize = 0;
        dynamic_uniform_bytes += self.geometry.instance_buffer_capacity
            * (ae_pbr::INSTANCE_SIZE + ae_pbr::INSTANCE_MATERIAL_INDEX_SIZE);
        dynamic_uniform_bytes += self.uniforms.material_palette_capacity
            * std::mem::size_of::<ae_pbr::PbrMaterialUniform>();
        dynamic_uniform_bytes += self.gpu_scene.vram_bytes();
        dynamic_uniform_bytes += self.gpu_culling.vram_bytes();
        dynamic_uniform_bytes += 1024 + 512; // Scene + shadow cascade uniforms

        // 4. Shadow Map & Post-Process Render Targets / MSAA
        let mut render_target_bytes: usize = 2048 * 2048 * 4; // Cascade shadow depth atlas
        render_target_bytes += ae_post_process::estimate_post_process_vram_bytes(
            self.size.width,
            self.size.height,
            self.graphics_settings.msaa_samples,
            self.post_process.scene_format,
        );
        render_target_bytes += ae_post_process::estimate_auto_exposure_vram_bytes();
        if self.post_process.screen_space.has_targets() {
            let (ss_w, ss_h) = self
                .viewport_texture
                .as_ref()
                .map_or((self.size.width, self.size.height), |vt| {
                    (vt.width, vt.height)
                });
            render_target_bytes += ae_post_process::estimate_screen_space_vram_bytes(ss_w, ss_h);
            if self.post_process.volumetric.has_targets() {
                render_target_bytes += ae_post_process::estimate_volumetric_vram_bytes(ss_w, ss_h);
            }
        }

        let bytes_to_mb = 1.0 / (1024.0 * 1024.0);
        let texture_vram_mb = texture_bytes as f32 * bytes_to_mb;
        let mesh_index_vram_mb = mesh_index_bytes as f32 * bytes_to_mb;
        let dynamic_uniform_vram_mb = dynamic_uniform_bytes as f32 * bytes_to_mb;
        let render_targets_vram_mb = render_target_bytes as f32 * bytes_to_mb;
        let total_vram_mb =
            texture_vram_mb + mesh_index_vram_mb + dynamic_uniform_vram_mb + render_targets_vram_mb;

        ae_diagnostic::VramStats {
            texture_vram_mb,
            mesh_index_vram_mb,
            dynamic_uniform_vram_mb,
            render_targets_vram_mb,
            total_vram_mb,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::AssetHandle;
    use ae_pbr::Instance;

    #[test]
    fn test_render_frame_scratch_clear_retains_capacity() {
        let mut scratch = RenderFrameScratch::default();
        let mut sm = slotmap::SlotMap::<AssetHandle, ()>::with_key();
        let handles: Vec<AssetHandle> = (0..100).map(|_| sm.insert(())).collect();

        for (i, &handle) in handles.iter().enumerate() {
            scratch.all_instances.push(Instance::default());
            scratch.model_batches.push(PreparedModelBatch {
                handle,
                instance_start: i,
                instance_count: 1,
                buffer_offset: i,
            });
            scratch.model_starts.insert(handle, i);
            scratch
                .transparent_model_draws
                .push(TransparentSubmeshDraw {
                    distance_sq: (i as f32) * 2.0,
                    handle,
                    submesh_index: 0,
                    buffer_offset: i,
                    instance_index: 0,
                    override_tex: None,
                    material_id: 0,
                    probe_id: 0,
                });
        }

        assert_eq!(scratch.all_instances.len(), 100);
        assert_eq!(scratch.model_batches.len(), 100);
        assert_eq!(scratch.model_starts.len(), 100);
        assert_eq!(scratch.transparent_model_draws.len(), 100);

        let cap_instances = scratch.all_instances.capacity();
        let cap_batches = scratch.model_batches.capacity();
        let cap_starts = scratch.model_starts.capacity();
        let cap_draws = scratch.transparent_model_draws.capacity();

        assert!(cap_instances >= 100);
        assert!(cap_batches >= 100);
        assert!(cap_starts >= 100);
        assert!(cap_draws >= 100);

        scratch.clear();

        assert_eq!(scratch.all_instances.len(), 0);
        assert_eq!(scratch.model_batches.len(), 0);
        assert_eq!(scratch.model_starts.len(), 0);
        assert_eq!(scratch.transparent_model_draws.len(), 0);

        assert_eq!(scratch.all_instances.capacity(), cap_instances);
        assert_eq!(scratch.model_batches.capacity(), cap_batches);
        assert_eq!(scratch.model_starts.capacity(), cap_starts);
        assert_eq!(scratch.transparent_model_draws.capacity(), cap_draws);
    }
}
