// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-driven compute frustum and previous-frame `MAX` Hi-Z occlusion culling integration for [`RenderState`].

use crate::asset::AssetManager;
use crate::render::engine::state::RenderState;
use crate::render::gpu_scene::{GpuCullingInputs, MAX_CULL_SHADOW_CASCADES};
use ae_camera::{Camera, Frustum};

impl RenderState {
    /// Updates GPU compute culling uniforms, mesh routing tables, and indirect buffer capacities
    /// for the active frame using the freshly built camera and directional shadow frustums.
    pub(super) fn prepare_gpu_culling(
        &mut self,
        camera: &Camera,
        asset_manager: &AssetManager,
        shadows_enabled: bool,
    ) {
        self.frame_scratch.model_index_counts.clear();
        self.frame_scratch.model_index_counts.extend(
            self.gpu_scene.tracker.model_handles().iter().map(|handle| {
                asset_manager
                    .models
                    .get(*handle)
                    .map_or(0, |m| m.num_indices)
            }),
        );

        let cam_frustum = Frustum::from_matrix(camera.build_view_projection_matrix()).to_array();
        let active_cascades = if shadows_enabled {
            self.shadow
                .light_space_uniform
                .cascade_count
                .min(MAX_CULL_SHADOW_CASCADES) as usize
        } else {
            0
        };

        let mut shadow_frustums = [[[0.0_f32; 4]; 6]; MAX_CULL_SHADOW_CASCADES as usize];
        for (dst, &mat) in shadow_frustums
            .iter_mut()
            .zip(self.shadow.light_space_uniform.matrices.iter())
            .take(active_cascades)
        {
            let m = cgmath::Matrix4::from(mat);
            *dst = Frustum::from_matrix(m).to_array();
        }

        let primitive_vertex_counts = [
            self.geometry.triangle_num_vertices,
            36,
            self.geometry.sphere_num_vertices,
            self.geometry.cylinder_num_vertices,
            self.geometry.capsule_num_vertices,
            self.geometry.torus_num_vertices,
        ];

        self.gpu_culling.prepare_frame(
            &self.device,
            &self.queue,
            &GpuCullingInputs {
                gpu_scene: &self.gpu_scene,
                camera_frustum: cam_frustum,
                shadow_frustums: &shadow_frustums[..active_cascades],
                primitive_vertex_counts,
                model_index_counts: &self.frame_scratch.model_index_counts,
            },
        );
    }
}

/// Rebuilds the conservative `MAX` occlusion Hi-Z pyramid from disjoint `RenderState` fields so
/// `ForwardPassContext` borrows across other subsystems remain conflict-free.
pub(super) fn record_occlusion_hiz_build(
    device: &wgpu::Device,
    hiz: &mut crate::render::gpu_scene::GpuOcclusionHiz,
    prepass_target: Option<(&wgpu::TextureView, u32, u32, u64)>,
    completed_view_proj: [[f32; 4]; 4],
    encoder: &mut wgpu::CommandEncoder,
) {
    hiz.record_build(device, encoder, prepass_target, completed_view_proj);
}