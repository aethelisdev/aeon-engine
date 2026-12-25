// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render pass encoding routines extracted from [`super::renderer::UnifiedUiRenderer`].

use super::renderer::{UiRenderTargetSpec, UnifiedUiRenderer};
use crate::unified_renderer::pass_plan::UiPlanStep;
use crate::unified_renderer::slice_encoder::{
    BackdropCaptureArgs, SliceEncodeContext, SliceExecTarget, StepEncodeEnv, clear_target_only,
    encode_backdrop_capture_helper, encode_paint_batch_on_env, encode_shader_effect_on_env,
    encode_single_slice, resolve_step_target,
};
use ae_ui_core::UiQualityProfile;

macro_rules! make_encode_env {
    ($self:ident, $target:ident, $main_cleared:ident) => {
        StepEncodeEnv {
            color_format: $target.color_format,
            target_size: $self.plan.target_size,
            main_view: $target.color_view,
            main_clear: $target.clear_color,
            depth_view: $target.depth_view,
            stencil_view: $self.stencil_surface.as_ref().map(|s| &s.view),
            layer_composite: &$self.layer_composite,
            retained_cache: &$self.retained_cache,
            textures: &$self.textures,
            paint_effects: &$self.paint_effects,
            shader_effect: &$self.shader_effect,
            layer_cleared: &mut $self.layer_cleared,
            main_cleared: $main_cleared,
        }
    };
}

impl UnifiedUiRenderer {
    /// Encodes all planned draw slices, isolated layer composites, paint batches, and shader
    /// effect passes onto `encoder`.
    pub(super) fn encode_render_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
    ) {
        if self.plan.steps.is_empty() {
            if let Some(clear) = target.clear_color {
                clear_target_only(
                    encoder,
                    target.color_view,
                    clear,
                    "ae_ui_unified_empty_clear",
                );
            }
            return;
        }
        let mut main_cleared = false;
        let mut stencil_cleared = false;
        for step_idx in 0..self.plan.steps.len() {
            if self.skip_steps.get(step_idx).copied().unwrap_or(false) {
                continue;
            }
            match self.plan.steps[step_idx] {
                UiPlanStep::DrawSlice(slice_idx) => self.encode_slice_step(
                    encoder,
                    target,
                    quality_profile,
                    slice_idx,
                    &mut main_cleared,
                    &mut stencil_cleared,
                ),
                UiPlanStep::CompositeLayer(job_idx) => self.encode_composite_step(
                    encoder,
                    target,
                    quality_profile,
                    job_idx,
                    &mut main_cleared,
                ),
                UiPlanStep::PaintBatch { start, end } => {
                    let (mut env, draws, _) = self.make_step_env(target, &mut main_cleared);
                    encode_paint_batch_on_env(encoder, &draws[start..end], &mut env);
                }
                UiPlanStep::ShaderEffect(job_idx) => {
                    let (mut env, _, jobs) = self.make_step_env(target, &mut main_cleared);
                    encode_shader_effect_on_env(encoder, job_idx, &jobs[job_idx], &mut env);
                }
            }
        }
    }

    fn encode_slice_step(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
        slice_idx: usize,
        main_cleared: &mut bool,
        stencil_cleared: &mut bool,
    ) {
        let slice = self.plan.slices[slice_idx].clone();
        if let Some(cap_id) = slice.trigger_backdrop_capture
            && quality_profile.backdrop_blur_enabled
        {
            let args = BackdropCaptureArgs {
                color_texture: target.color_texture,
                color_format: target.color_format,
                layer_id: slice.target_layer_id,
                cap_id,
                downsample_iters: quality_profile.backdrop_downsample_iterations,
            };
            encode_backdrop_capture_helper(
                encoder,
                &self.backdrop_blur,
                &self.layer_composite,
                args,
            );
        }
        let Some((dst_view, dst_clear)) = resolve_step_target(
            slice.target_layer_id,
            &self.layer_composite,
            &self.retained_cache,
            &mut self.layer_cleared,
            target.color_view,
            target.clear_color,
            main_cleared,
        ) else {
            return;
        };
        let color_load = dst_clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
        let clear_stencil = if slice.uses_stencil && !*stencil_cleared {
            *stencil_cleared = true;
            true
        } else {
            false
        };
        let slice_ctx = SliceEncodeContext {
            pipelines: &self.pipelines,
            textures: &self.textures,
            backdrop_blur: &self.backdrop_blur,
            stencil_surface: self.stencil_surface.as_ref(),
            vertex_buffer: &self.vertex_buffer,
            index_buffer: &self.index_buffer,
            uniform_bind_group: &self.uniform_bind_group,
            uniform_stride: self.uniform_stride,
            bindless_bg: self.bindless_pool.as_ref().and_then(|p| p.bind_group()),
            bindless_uniform_indices: &self.bindless_batch_uniform_indices,
            plan: &self.plan,
        };
        encode_single_slice(
            encoder,
            &slice_ctx,
            SliceExecTarget {
                dst_view,
                color_load,
                color_format: target.color_format,
                depth_view: target.depth_view,
                clear_stencil,
                full_extent: self.plan.target_size,
            },
            &slice,
        );
    }

    fn encode_composite_step(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
        job_idx: usize,
        main_cleared: &mut bool,
    ) {
        let job = self.plan.composite_jobs[job_idx];
        let mut env = make_encode_env!(self, target, main_cleared);
        crate::unified_renderer::slice_encoder::encode_composite_step_on_env(
            encoder,
            &self.backdrop_blur,
            target.color_texture,
            quality_profile.backdrop_downsample_iterations,
            job_idx,
            &job,
            &mut env,
        );
    }

    fn make_step_env<'a>(
        &'a mut self,
        target: &'a UiRenderTargetSpec<'a>,
        main_cleared: &'a mut bool,
    ) -> (
        StepEncodeEnv<'a>,
        &'a [crate::unified_renderer::paint_effects::UiPaintDraw],
        &'a [crate::unified_renderer::shader_effect::UiShaderEffectJob],
    ) {
        (
            make_encode_env!(self, target, main_cleared),
            &self.plan.paint_draws,
            &self.plan.shader_effect_jobs,
        )
    }
}
