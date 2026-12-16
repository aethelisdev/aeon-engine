// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Central GPU device, swapchain surface, shared texture layout, telemetry, and optional 3D backend.

use super::state_3d::Render3DState;
use crate::graphics_settings::GraphicsSettings;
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

/// Evaluates linear clear color from [`GraphicsSettings::environment_color`].
#[inline]
#[must_use]
pub(crate) fn linear_environment_clear_color(settings: &GraphicsSettings) -> wgpu::Color {
    let [r, g, b] = ae_light::linear_clear_rgb(settings.environment_color);
    wgpu::Color { r, g, b, a: 1.0 }
}

/// Central render state owning WGPU device, queue, surface, shared 2D/3D texture layout,
/// optional 3D subsystem state ([`Render3DState`]), and telemetry counters.
///
/// When initialized for 2D-only sessions, [`Self::r3d`] stays `None`, incurring zero 3D shader
/// compilation and zero 3D LUT / shadow / HDR MSAA / Hi-Z VRAM overhead.
pub struct RenderState {
    pub instance: wgpu::Instance,
    pub surface: Option<wgpu::Surface<'static>>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: RenderSurfaceSize,
    pub viewport_texture: Option<ViewportTexture>,
    /// Shared `@group` layout `(texture_2d<f32>, sampler)` used by 2D and 3D texture uploads.
    pub texture_bind_group_layout: wgpu::BindGroupLayout,
    pub default_white_texture: crate::render::TextureAsset,
    /// Optional hardware-MSAA pass and premultiplied composite for post-tonemap editor overlays.
    pub editor_overlay: ae_post_process::MsaaOverlayPass,
    /// Maximum hardware MSAA sample count supported by `config.format` for `editor_overlay`.
    pub overlay_msaa_cap: u32,
    /// Preferred HDR format for 3D scene targets when [`Render3DState`] is provisioned.
    pub hdr_scene_format: wgpu::TextureFormat,
    /// Isolated 3D PBR, sky, IBL, shadow, GPU culling, and HDR post-processing state (`None` in 2D).
    pub r3d: Option<Render3DState>,

    // Settings
    pub graphics_settings: GraphicsSettings,
    /// Cached viewport rect from the last completed UI frame.
    pub last_viewport_rect: ViewportRect,
    /// Cached list of present modes supported by the surface on this GPU adapter.
    pub supported_present_modes: Vec<wgpu::PresentMode>,
    /// Wall-clock seconds spent blocking inside `get_current_texture()` + `present()`.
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
}

impl RenderState {
    /// Returns the configured swapchain/viewport color texture format.
    #[must_use]
    pub const fn surface_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Computes a granular breakdown of allocated Video RAM (VRAM) across active subsystems.
    ///
    /// Excludes all 3D primitive, GPU scene/culling, shadow atlas, and HDR post-process VRAM
    /// when [`Self::r3d`] is `None` (pure 2D mode).
    #[must_use]
    pub fn get_vram_breakdown(
        &self,
        asset_manager: &crate::asset::AssetManager,
    ) -> ae_diagnostic::VramStats {
        let mut texture_bytes: usize = 4; // default white texture
        for (_, tex) in asset_manager.textures.iter() {
            texture_bytes += (tex.width * tex.height * 4) as usize;
        }
        if let Some(vt) = &self.viewport_texture {
            texture_bytes += (vt.width * vt.height * 4) as usize;
        }

        let vertex_size = std::mem::size_of::<ae_mesh::Vertex>();
        let index_size = std::mem::size_of::<u32>();
        let mut mesh_index_bytes: usize = 0;
        for (_, model) in asset_manager.models.iter() {
            mesh_index_bytes += model.raw_vertices.len() * vertex_size;
            mesh_index_bytes += model.raw_indices.len() * index_size;
        }

        let (dynamic_uniform_bytes, render_target_bytes) = if let Some(ref r3d) = self.r3d {
            let b3d = r3d.vram_bytes(self.size, &self.viewport_texture, &self.graphics_settings);
            mesh_index_bytes += b3d.mesh_index_bytes;
            (b3d.dynamic_uniform_bytes, b3d.render_target_bytes)
        } else {
            (0, 0)
        };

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
    use super::super::state_3d::RenderFrameScratch;
    use crate::asset::AssetHandle;
    use crate::render::engine::frame::forward::{PreparedModelBatch, TransparentSubmeshDraw};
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

        let cap_instances = scratch.all_instances.capacity();
        let cap_batches = scratch.model_batches.capacity();
        let cap_starts = scratch.model_starts.capacity();
        let cap_draws = scratch.transparent_model_draws.capacity();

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
