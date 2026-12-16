// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Volumetric fog, auto-exposure, bloom/tonemapping, and post-tonemap editor overlay recording helpers.

use super::forward::ForwardShadingMode;
use crate::graphics_settings::GraphicsSettings;
use crate::render::engine::Render3DState;
use crate::render::engine::state::RenderState;
use ae_camera::Camera;

/// Disjoint-borrow inputs required to execute Stage 7 auto-exposure, bloom, and tonemapping
/// while `target_view` holds an active borrow on `RenderState::viewport_texture` or surface.
pub(crate) struct PostProcessStageContext<'a> {
    pub post_process: &'a mut ae_post_process::PostProcessSystem,
    pub queue: &'a wgpu::Queue,
    pub settings: &'a GraphicsSettings,
    pub target_view: &'a wgpu::TextureView,
    pub view_proj: [[f32; 4]; 4],
    pub shading_mode: ForwardShadingMode,
    pub delta_time: f32,
}

impl Render3DState {
    /// Records Stage 6 half-resolution CSM-shadowed volumetric fog & bilateral upsampling
    /// onto the resolved HDR scene texture immediately before bloom extraction.
    pub(crate) fn record_volumetric_composite(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        volumetric_config: ae_post_process::VolumetricConfig,
    ) -> u32 {
        if !volumetric_config.is_active() {
            return 0;
        }
        let vol_inputs = ae_post_process::VolumetricLightInputs {
            view_proj: self.uniforms.camera_uniform.view_proj,
            view_inv: self.uniforms.camera_uniform.view_inv,
            proj_inv: self.uniforms.camera_uniform.proj_inv,
            cascade_matrices: self.shadow.light_space_uniform.matrices,
            cascade_splits: self.shadow.light_space_uniform.cascade_splits,
            camera_pos: [camera.position.x, camera.position.y, camera.position.z],
            shadow_bias: self.shadow.light_space_uniform.shadow_bias,
            sun_direction: self.uniforms.light_uniform.direction,
            sun_color: self.uniforms.light_uniform.color,
            fog_color: [
                self.uniforms.light_uniform.fog_params[0],
                self.uniforms.light_uniform.fog_params[1],
                self.uniforms.light_uniform.fog_params[2],
            ],
            cascade_count: self.shadow.light_space_uniform.cascade_count,
            shadow_enabled: self.shadow.light_space_uniform.shadow_enabled != 0,
        };
        self.post_process.execute_volumetric_composite(
            encoder,
            queue,
            &vol_inputs,
            volumetric_config,
        )
    }
}

impl RenderState {
    /// Executes Stage 7 compute histogram auto-exposure (when enabled), bloom pyramid, and
    /// final filmic tonemapping composite onto `ctx.target_view`, returning compute dispatches.
    pub(crate) fn record_post_process_composite(
        encoder: &mut wgpu::CommandEncoder,
        ctx: PostProcessStageContext<'_>,
    ) -> u32 {
        let completed_vp = (ctx.shading_mode == ForwardShadingMode::Lit).then_some(ctx.view_proj);
        let auto_exposure = if ctx.shading_mode == ForwardShadingMode::Lit {
            ctx.settings.to_auto_exposure_config()
        } else {
            ae_post_process::AutoExposureConfig::disabled()
        };
        ctx.post_process.execute(
            encoder,
            ctx.queue,
            ae_post_process::PostProcessFrameParams {
                surface_view: ctx.target_view,
                delta_time: ctx.delta_time,
                bloom_enabled: ctx.settings.bloom_enabled,
                auto_exposure,
                completed_view_proj: completed_vp,
            },
        )
    }
}
