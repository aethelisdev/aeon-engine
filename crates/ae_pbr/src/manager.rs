// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Forward scene WGPU pipeline registry coordinating PBR, wireframe, sprite, grid, and sky shaders.

use crate::{grid, morph_skin, pbr, prepass, sky, sprite};

/// Centralized pipeline registry holding forward 3D PBR, Z-prepass, wireframe, sprite, grid, and sky pipelines.
///
/// Supports full pipeline rebuild when MSAA sample count changes at runtime.
pub struct PipelineManager {
    pub render_pipeline: wgpu::RenderPipeline,
    /// Indirect CCW opaque PBR pipeline reading surviving slot indices from `@group(0) @binding(3..5)`.
    pub render_pipeline_indirect: wgpu::RenderPipeline,
    pub render_pipeline_cw: wgpu::RenderPipeline,
    pub render_pipeline_double_sided: wgpu::RenderPipeline,
    pub cutout_pipeline: wgpu::RenderPipeline,
    pub cutout_pipeline_cw: wgpu::RenderPipeline,
    pub cutout_pipeline_double_sided: wgpu::RenderPipeline,
    pub transparent_pipeline: wgpu::RenderPipeline,
    /// Optional line-polygon wireframe pipeline (available when `POLYGON_MODE_LINE` is supported).
    pub wireframe_pipeline: Option<wgpu::RenderPipeline>,
    /// Single-sample (`1x`) Depth + Octahedral Normal/Roughness pre-pass pipelines for GTAO and SSR.
    pub prepass: prepass::PrepassPipelines,
    /// GPU compute pipeline evaluating morph-target deltas and skeletal skinning in place.
    pub morph_skin: morph_skin::MorphSkinPipeline,
    pub sprite_pipeline: wgpu::RenderPipeline,
    pub grid_pipeline: wgpu::RenderPipeline,
    pub sky_pipeline: wgpu::RenderPipeline,
}

/// Bind group layouts and render-target parameters required to build [`PipelineManager`].
pub struct PipelineConfigParams<'a> {
    /// Camera view-projection and PBR config uniform bind group layout (`@group(0)`).
    pub camera_bgl: &'a wgpu::BindGroupLayout,
    /// Directional light, IBL, and screen-space uniform bind group layout (`@group(1)`).
    pub light_bgl: &'a wgpu::BindGroupLayout,
    /// Shadow depth array and CSM uniform bind group layout (`@group(2)`).
    pub shadow_bgl: &'a wgpu::BindGroupLayout,
    /// PBR surface material uniform and multi-map bind group layout (`@group(3)`).
    pub material_bgl: &'a wgpu::BindGroupLayout,
    /// Single diffuse texture/sampler bind group layout used by sprites.
    pub texture_bgl: &'a wgpu::BindGroupLayout,
    /// Procedural sky uniform bind group layout.
    pub sky_bgl: &'a wgpu::BindGroupLayout,
    /// Color format of the intermediate scene target.
    pub scene_format: wgpu::TextureFormat,
    /// Active MSAA sample count (`1`, `2`, or `4`).
    pub msaa_samples: u32,
}

impl PipelineManager {
    /// Builds all forward 3D PBR, sky, grid, and sprite pipelines from `params`.
    pub fn new(device: &wgpu::Device, params: &PipelineConfigParams<'_>) -> Self {
        let pbr_params = pbr::PbrPipelineParams {
            camera_bind_group_layout: params.camera_bgl,
            light_bind_group_layout: params.light_bgl,
            shadow_bind_group_layout: params.shadow_bgl,
            material_bind_group_layout: params.material_bgl,
            scene_format: params.scene_format,
            msaa_samples: params.msaa_samples,
        };
        let pbr_pipes = pbr::create_pbr_pipelines(device, &pbr_params);
        let grid_pipeline = grid::create_grid_pipeline(
            device,
            params.camera_bgl,
            params.light_bgl,
            params.shadow_bgl,
            params.scene_format,
            params.msaa_samples,
        );
        let sprite_pipeline = sprite::create_sprite_pipeline(
            device,
            params.camera_bgl,
            params.texture_bgl,
            params.light_bgl,
            params.scene_format,
            params.msaa_samples,
        );
        let sky_pipeline = sky::create_sky_pipeline(
            device,
            params.camera_bgl,
            params.sky_bgl,
            params.scene_format,
            params.msaa_samples,
        );

        let prepass_pipes =
            prepass::create_prepass_pipelines(device, params.camera_bgl, params.material_bgl);
        let morph_skin = morph_skin::MorphSkinPipeline::new(device);

        Self {
            render_pipeline: pbr_pipes.render_pipeline,
            render_pipeline_indirect: pbr_pipes.render_pipeline_indirect,
            render_pipeline_cw: pbr_pipes.render_pipeline_cw,
            render_pipeline_double_sided: pbr_pipes.render_pipeline_double_sided,
            cutout_pipeline: pbr_pipes.cutout_pipeline,
            cutout_pipeline_cw: pbr_pipes.cutout_pipeline_cw,
            cutout_pipeline_double_sided: pbr_pipes.cutout_pipeline_double_sided,
            transparent_pipeline: pbr_pipes.transparent_pipeline,
            wireframe_pipeline: pbr_pipes.wireframe_pipeline,
            prepass: prepass_pipes,
            morph_skin,
            sprite_pipeline,
            grid_pipeline,
            sky_pipeline,
        }
    }

    /// Destroys and rebuilds all pipelines when MSAA sample count changes.
    pub fn rebuild_for_msaa(&mut self, device: &wgpu::Device, params: &PipelineConfigParams<'_>) {
        *self = Self::new(device, params);
    }
}
