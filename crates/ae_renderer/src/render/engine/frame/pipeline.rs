// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Frame rendering pipeline execution, passes orchestration, and GPU submission.

#[path = "pipeline/frame_2d.rs"]
mod frame_2d;
#[path = "pipeline/gpu_cull.rs"]
mod gpu_cull;
#[path = "pipeline/post_pass.rs"]
mod post_pass;
#[path = "pipeline/surface.rs"]
mod surface;

pub(crate) use surface::AcquiredFrameSurface;
pub use surface::{
    VIEWPORT_BUCKET_SIZE, needs_viewport_target_sync, quantize_dimension,
    resolve_surface_target_size, viewport_target_dimensions,
};

use super::super::gpu_profiler::GpuPassProfiler;
use super::forward;
use crate::render::engine::state::{RenderState, linear_environment_clear_color};
use crate::render::types::{
    OverlayRenderer, RenderError, RenderFrameParams, UiRenderCallback, UiRenderFrameInfo,
    ViewportPassTarget,
};
use crate::render::viewport_texture::ViewportTexture;

impl RenderState {
    /// Evaluates the active environment color converted from sRGB to linear gamma space.
    ///
    /// Avoids repeating redundant perceptual powf(2.2) conversions across render passes.
    #[inline]
    pub fn environment_clear_color(&self) -> wgpu::Color {
        linear_environment_clear_color(&self.graphics_settings)
    }

    /// Returns `true` when 3D GPU-driven indirect culling & draw paths can run for `wireframe_enabled`.
    #[must_use]
    pub fn can_use_gpu_indirect(&self, wireframe_enabled: bool) -> bool {
        self.r3d.as_ref().is_some_and(|r3d| {
            r3d.can_use_gpu_indirect(
                &self.device,
                self.graphics_settings.shadow_resolution.as_u32(),
                wireframe_enabled,
            )
        })
    }

    /// Acknowledges ECS structural revision changes after marker cleanup when 3D scene tracking is active.
    #[inline]
    pub fn acknowledge_marker_cleanup_if_3d(&mut self, structural_revision: u64) {
        if let Some(ref mut r3d) = self.r3d {
            r3d.gpu_scene
                .tracker
                .acknowledge_marker_cleanup(structural_revision);
        }
    }

    /// Acquires the next swapchain surface texture, handling surface loss and reconfiguration.
    pub(crate) fn acquire_surface_frame(&self) -> Result<AcquiredFrameSurface, RenderError> {
        acquire_surface_frame_parts(self.surface.as_ref(), &self.device, &self.config)
    }

    /// Submits the finished command encoder and presents the frame to the display subsystem.
    ///
    /// Aggregates surface acquisition, queue submission, and presentation latencies into `last_present_wait_secs`.
    pub(crate) fn submit_and_present(
        &mut self,
        encoder: wgpu::CommandEncoder,
        output: wgpu::SurfaceTexture,
        acquire_wait: std::time::Duration,
    ) {
        submit_and_present_parts(
            &self.queue,
            &mut self.last_present_wait_secs,
            self.r3d.as_mut().map(|r| &mut r.gpu_culling.hiz),
            encoder,
            output,
            acquire_wait,
        );
    }

    /// Encodes a single color clear render pass on the target texture view.
    pub(crate) fn encode_clear_pass(
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        clear_color: wgpu::Color,
        label: &'static str,
    ) {
        let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_color),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    /// Parameters for recording Pass 3 post-tonemap editor overlays without borrowing `RenderState`.
    fn encode_editor_overlay_pass(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        overlay_pass_state: &mut ae_post_process::MsaaOverlayPass,
        target: (&wgpu::TextureView, u32, u32, u32),
        editor_overlays: &[&dyn OverlayRenderer],
    ) {
        if editor_overlays.is_empty() {
            return;
        }
        let (target_view, width, height, msaa_samples) = target;
        overlay_pass_state.ensure_targets(device, width, height, msaa_samples);
        {
            let mut pass = overlay_pass_state.begin_overlay_pass(encoder, target_view);
            for ov in editor_overlays {
                ov.draw_overlay(queue, &mut pass);
            }
        }
        overlay_pass_state.composite_if_needed(encoder, target_view);
    }

    /// Executes the full frame render pipeline: shadow pass → main pass (sky, grid,
    /// opaque geometry, wireframe, sprites, overlays) → bloom/post-process → Iris UI.
    pub fn render(&mut self, params: RenderFrameParams<'_>) -> Result<(), RenderError> {
        let RenderFrameParams {
            scene,
            camera,
            overlays,
            editor_overlays,
            viewport_passes,
            asset_manager,
            enabled_modules,
            options,
            ui_renderer,
        } = params;
        if self.size.width == 0 || self.size.height == 0 {
            return Ok(());
        }

        // Keep viewport texture and post-process targets matched 1:1 to exact physical pixels
        // so bilinear UI sampling never stretches 3D imagery, billboards, or 1px WGSL grid lines.
        let (vp_w, vp_h) =
            viewport_target_dimensions(self.last_viewport_rect, options.scale_factor);
        if vp_w > 0 && vp_h > 0 {
            let vt_size = self
                .viewport_texture
                .as_ref()
                .map(|vt| (vt.width, vt.height));
            let pp_size = self.r3d.as_ref().map(|r3d| r3d.post_process.target_size());
            let target_size = (vp_w, vp_h);
            let needs_vt_alloc = vt_size != Some(target_size);

            if needs_viewport_target_sync(vt_size, pp_size, target_size) {
                if needs_vt_alloc {
                    self.viewport_texture = Some(ViewportTexture::new(
                        &self.device,
                        vp_w,
                        vp_h,
                        vp_w,
                        vp_h,
                        self.config.format,
                        "Viewport Texture",
                    ));
                }

                // Re-configure 3D post-process targets whenever viewport or post-process diverged
                // (e.g. after a main swapchain resize while the viewport texture remained active).
                if let Some(ref mut r3d) = self.r3d
                    && r3d.post_process.target_size() != target_size
                {
                    let vp_config = wgpu::SurfaceConfiguration {
                        usage: self.config.usage,
                        format: self.config.format,
                        width: vp_w,
                        height: vp_h,
                        present_mode: self.config.present_mode,
                        alpha_mode: self.config.alpha_mode,
                        view_formats: vec![],
                        desired_maximum_frame_latency: self.config.desired_maximum_frame_latency,
                        color_space: self.config.color_space,
                    };
                    r3d.post_process.resize(
                        &self.device,
                        &vp_config,
                        self.graphics_settings.msaa_samples,
                    );
                    r3d.gpu_culling.hiz.invalidate_history();
                }
            } else if let Some(vt) = &mut self.viewport_texture {
                vt.logical_width = vp_w;
                vt.logical_height = vp_h;
            }
            if let Some(ref mut r3d) = self.r3d
                && (r3d.outline.width != vp_w || r3d.outline.height != vp_h)
            {
                r3d.outline.resize(&self.device, &self.queue, vp_w, vp_h);
            }
        }

        let is_2d_mode = options.is_2d_mode;
        let render_enabled = if is_2d_mode {
            enabled_modules.contains(&ae_core::modules::EngineModule::Render2D)
        } else {
            enabled_modules.contains(&ae_core::modules::EngineModule::Render)
        };

        if !render_enabled {
            self.last_gpu_upload_ms = 0.0;
            if let Some(ref mut r3d) = self.r3d {
                r3d.post_process.invalidate_screen_space_history();
                r3d.gpu_culling.hiz.invalidate_history();
                r3d.last_ss_camera_pos = None;
            }
            let AcquiredFrameSurface {
                output,
                surface_view,
                surface_size,
                acquire_wait,
            } = self.acquire_surface_frame()?;
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Disabled Render Encoder"),
                });

            let clear_rgb = self.environment_clear_color();
            // Pass 1: Clear OS Surface View
            Self::encode_clear_pass(
                &mut encoder,
                &surface_view,
                clear_rgb,
                "Clear OS Surface Pass (Render Disabled)",
            );

            // Pass 2: Clear Viewport Texture (if present)
            if let Some(vt) = &self.viewport_texture {
                Self::encode_clear_pass(
                    &mut encoder,
                    &vt.view,
                    clear_rgb,
                    "Clear Viewport Texture Pass (Render Disabled)",
                );
            }

            if let Some(render_ui) = ui_renderer {
                self.last_viewport_rect = render_ui(UiRenderFrameInfo {
                    device: &self.device,
                    queue: &self.queue,
                    encoder: &mut encoder,
                    surface_view: &surface_view,
                    viewport_target: self.viewport_texture.as_ref(),
                    scene_depth_view: None,
                    surface_size,
                });
            }

            self.submit_and_present(encoder, output, acquire_wait);
            return Ok(());
        }

        if is_2d_mode {
            if let Some(ref mut r3d) = self.r3d {
                r3d.post_process.invalidate_screen_space_history();
                r3d.gpu_culling.hiz.invalidate_history();
                r3d.last_ss_camera_pos = None;
            }
            return self.render_2d_frame(
                overlays,
                editor_overlays,
                viewport_passes,
                ui_renderer,
                options.scale_factor,
            );
        }

        self.ensure_3d(camera);
        let clear_rgb = linear_environment_clear_color(&self.graphics_settings);
        let shadow_res = self.graphics_settings.shadow_resolution.as_u32();
        let shadow_enabled = self.graphics_settings.shadow_enabled;
        let shadow_cascades = self.graphics_settings.shadow_cascades;
        let overlay_msaa = self.editor_overlay_msaa_samples();
        let Some(ref mut r3d) = self.r3d else {
            return Ok(());
        };

        let shading_mode = super::forward::resolve_forward_shading_mode(
            options.wireframe_enabled,
            r3d.pipelines.wireframe_pipeline.is_some(),
        );
        let ss_config = if shading_mode == super::forward::ForwardShadingMode::Lit {
            self.graphics_settings.to_screen_space_config()
        } else {
            ae_post_process::ScreenSpaceConfig::disabled()
        };
        let volumetric_config = if shading_mode == super::forward::ForwardShadingMode::Lit {
            self.graphics_settings.to_volumetric_config()
        } else {
            ae_post_process::VolumetricConfig::disabled()
        };
        r3d.post_process.sync_screen_space(&self.device, ss_config);

        let cur_ss_gen = r3d.post_process.screen_space.generation();
        if cur_ss_gen != r3d.last_screen_space_gen {
            if let Some((gtao_view, ssr_view)) = r3d.post_process.screen_space.output_views() {
                r3d.uniforms.set_screen_space_targets(
                    &self.device,
                    Some(gtao_view),
                    Some(ssr_view),
                );
            } else {
                r3d.uniforms
                    .set_screen_space_targets(&self.device, None, None);
            }
            r3d.last_screen_space_gen = cur_ss_gen;
        }
        r3d.post_process.sync_volumetric(
            &self.device,
            volumetric_config,
            &r3d.shadow.shadow_array_view,
            &r3d.shadow.shadow_sampler,
        );

        let cam_p = [camera.position.x, camera.position.y, camera.position.z];
        if let Some(prev_p) = r3d.last_ss_camera_pos {
            let jump_sq = (cam_p[0] - prev_p[0]).powi(2)
                + (cam_p[1] - prev_p[1]).powi(2)
                + (cam_p[2] - prev_p[2]).powi(2);
            if jump_sq > 625.0 {
                r3d.post_process.invalidate_screen_space_history();
                r3d.gpu_culling.hiz.invalidate_history();
            }
        }
        r3d.last_ss_camera_pos = Some(cam_p);

        let upload_timer = std::time::Instant::now();
        if scene.transparent_objs.len() > 1 {
            scene
                .transparent_objs
                .sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        }

        let staged = r3d.stage_frame_geometry(gpu_cull::StageGeometryParams {
            device: &self.device,
            queue: &self.queue,
            shadow_res,
            scene,
            camera,
            asset_manager,
            shading_mode,
        });

        r3d.uniforms.update(&self.queue, camera);
        r3d.uniforms.light_uniform.grid_scale = if options.grid_scale > 0.001 {
            options.grid_scale
        } else {
            1.0
        };
        r3d.uniforms
            .update_pbr_config(&self.queue, self.graphics_settings.to_pbr_global_uniform());
        r3d.ibl_system
            .set_resolution(self.graphics_settings.pbr.ibl_resolution);
        r3d.uniforms.update_environment(
            &self.queue,
            &self.graphics_settings.to_environment_light_config(),
            &scene.light_uniform,
        );

        // Shadow Cascades share the sun vector
        r3d.shadow.update_cascades(
            &self.queue,
            &self.graphics_settings.to_cascade_config(),
            camera,
            cgmath::Vector3::new(
                r3d.uniforms.light_uniform.direction[0],
                r3d.uniforms.light_uniform.direction[1],
                r3d.uniforms.light_uniform.direction[2],
            ),
        );

        // Write effective post-processing & bloom parameters (cached inside PostProcessSystem)
        r3d.post_process
            .set_bloom_params(&self.queue, self.graphics_settings.to_bloom_params());

        r3d.gpu_scene
            .stage_pending_uploads(&self.device, &self.queue);
        r3d.prepare_gpu_culling(
            &self.device,
            &self.queue,
            camera,
            asset_manager,
            shadow_enabled,
        );
        r3d.prepare_frame_materials(&self.device, scene, asset_manager, staged.use_gpu_indirect);
        r3d.prepare_ibl_and_probes(&self.device, &self.queue, shadow_res, scene, asset_manager);
        self.last_gpu_upload_ms = upload_timer.elapsed().as_secs_f32() * 1000.0;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("3D Forward Command Encoder"),
            });
        let gpu_slot = self
            .gpu_profiler
            .as_mut()
            .and_then(|p| p.poll_and_reserve(&self.device, &mut self.last_gpu_timings));
        let cull_readback_slot = r3d
            .gpu_culling
            .poll_and_reserve_readback(&self.device, staged.use_gpu_indirect);
        let mut compute_dispatches = 0_u32;
        compute_dispatches += r3d.gpu_scene.record_scatter_pass(&mut encoder);
        compute_dispatches += r3d.gpu_culling.record_passes(&mut encoder);
        r3d.gpu_culling
            .record_readback_copy(&mut encoder, cull_readback_slot);

        let indirect_sources =
            staged
                .use_gpu_indirect
                .then(|| super::forward_types::IndirectDrawSources {
                    prim_counts: *r3d.gpu_scene.tracker.indirect_primitive_counts(),
                    model_handles: r3d.gpu_scene.tracker.model_handles(),
                    model_counts: r3d.gpu_scene.tracker.indirect_model_counts(),
                    prim_indirect_buffer: &r3d.gpu_culling.prim_indirect_buffer,
                    model_indirect_buffer: &r3d.gpu_culling.model_indirect_buffer,
                    readback: r3d.gpu_culling.readback.latest(),
                });
        let (tri_slice, cube_slice, sphere_slice, cyl_slice, cap_slice, tor_slice) =
            if staged.use_gpu_indirect {
                (
                    r3d.frame_scratch.fallback_primitives[0].as_slice(),
                    r3d.frame_scratch.fallback_primitives[1].as_slice(),
                    r3d.frame_scratch.fallback_primitives[2].as_slice(),
                    r3d.frame_scratch.fallback_primitives[3].as_slice(),
                    r3d.frame_scratch.fallback_primitives[4].as_slice(),
                    r3d.frame_scratch.fallback_primitives[5].as_slice(),
                )
            } else {
                (
                    scene.triangle_instances.as_slice(),
                    scene.cube_instances.as_slice(),
                    scene.sphere_instances.as_slice(),
                    scene.cylinder_instances.as_slice(),
                    scene.capsule_instances.as_slice(),
                    scene.torus_instances.as_slice(),
                )
            };

        let shadow_timer = std::time::Instant::now();
        if shading_mode == super::forward::ForwardShadingMode::Lit {
            r3d.line_elapsed_time += if options.delta_time.is_finite() && options.delta_time > 0.0 {
                options.delta_time
            } else {
                0.0
            };
            r3d.line_cache.begin_frame();
            if shadow_enabled && !scene.lines.is_empty() {
                let sun_dir = glam::Vec3::from_array(scene.light_uniform.direction);
                let mut prep_ctx = crate::render::line::LineShadowPrepContext {
                    device: &self.device,
                    queue: &self.queue,
                    mesh_cache: &mut r3d.line_cache,
                    pipelines: &mut r3d.line_pipelines,
                    shaders: &asset_manager.shaders,
                    textures: &asset_manager.textures,
                    fallbacks: r3d.material_cache.fallbacks(),
                    light_dir_to_sun: sun_dir,
                    cascade_count: shadow_cascades,
                    shadow_resolution: shadow_res,
                    elapsed_time: r3d.line_elapsed_time,
                };
                crate::render::line::prepare_line_shadow_draws(
                    &mut prep_ctx,
                    &scene.lines,
                    &mut r3d.line_shadow_scratch,
                );
            } else {
                r3d.line_shadow_scratch.clear_draws();
            }
            r3d.line_cache.prune_stale(120);
            GpuPassProfiler::begin_span_opt(&self.gpu_profiler, &mut encoder, gpu_slot, 0);
            r3d.execute_shadow_passes(
                &mut encoder,
                shadow_enabled,
                shadow_cascades,
                super::shadow::ShadowPassParams {
                    offsets: super::shadow::ShadowBatchOffsets {
                        all_instances_count: r3d.frame_scratch.all_instances.len(),
                        triangle_instances_count: tri_slice.len(),
                        tri_start: staged.tri_start,
                        cube_instances_count: cube_slice.len(),
                        cube_start: staged.cube_start,
                        sphere_instances_count: sphere_slice.len(),
                        sphere_start: staged.sphere_start,
                        cylinder_instances_count: cyl_slice.len(),
                        cylinder_start: staged.cylinder_start,
                        capsule_instances_count: cap_slice.len(),
                        capsule_start: staged.capsule_start,
                        torus_instances_count: tor_slice.len(),
                        torus_start: staged.torus_start,
                    },
                    indirect: indirect_sources,
                    asset_manager,
                    model_batches: &r3d.frame_scratch.model_batches,
                    model_instances: &r3d.frame_scratch.model_instances,
                    material_overrides: &scene.material_overrides,
                },
            );
            GpuPassProfiler::end_span_opt(&mut self.gpu_profiler, &mut encoder, gpu_slot, 0);
        }
        let shadow_pass_record_ms = shadow_timer.elapsed().as_secs_f32() * 1000.0;

        let forward_ctx = forward::ForwardPassContext {
            options,
            indirect: indirect_sources,
            all_instances_len: r3d.frame_scratch.all_instances.len(),
            triangle_instances: tri_slice,
            tri_start: staged.tri_start,
            cube_instances: cube_slice,
            cube_start: staged.cube_start,
            sphere_instances: sphere_slice,
            sphere_start: staged.sphere_start,
            cylinder_instances: cyl_slice,
            cylinder_start: staged.cylinder_start,
            capsule_instances: cap_slice,
            capsule_start: staged.capsule_start,
            torus_instances: tor_slice,
            torus_start: staged.torus_start,
            transparent_objs: &scene.transparent_objs,
            sprite_start: staged.sprite_start,
            model_batches: &r3d.frame_scratch.model_batches,
            model_instances: &r3d.frame_scratch.model_instances,
            transparent_model_draws: &r3d.frame_scratch.transparent_model_draws,
            material_overrides: &scene.material_overrides,
            reflection_probes: &scene.reflection_probes,
            overlays,
            asset_manager,
        };

        // STAGE 5 PRE-PASS PIPELINE: 1x Depth+Normal -> Hi-Z MIN -> GTAO & prev_hdr_scene SSR
        let main_timer = std::time::Instant::now();
        if ss_config.is_active()
            && let Some((prepass_depth, prepass_normal)) =
                r3d.post_process.screen_space.prepass_targets()
        {
            GpuPassProfiler::begin_span_opt(&self.gpu_profiler, &mut encoder, gpu_slot, 1);
            r3d.execute_depth_normal_prepass(
                &mut encoder,
                prepass_depth,
                prepass_normal,
                &forward_ctx,
            );
            compute_dispatches += gpu_cull::record_occlusion_hiz_build(
                &self.device,
                &mut r3d.gpu_culling.hiz,
                r3d.post_process.prepass_depth_target(),
                r3d.uniforms.camera_uniform.view_proj,
                &mut encoder,
            );
            let ss_camera = ae_post_process::ScreenSpaceCameraData {
                view_proj: r3d.uniforms.camera_uniform.view_proj,
                view_inv: r3d.uniforms.camera_uniform.view_inv,
                proj_inv: r3d.uniforms.camera_uniform.proj_inv,
                camera_pos: r3d.uniforms.camera_uniform.camera_pos,
            };
            compute_dispatches += r3d.post_process.execute_screen_space_compute(
                &mut encoder,
                &self.queue,
                &ss_camera,
                ss_config,
            );
            GpuPassProfiler::end_span_opt(&mut self.gpu_profiler, &mut encoder, gpu_slot, 1);
        }

        // PASS 1: MAIN FORWARD PASS (renders to decoupled scene_texture / MSAA target)
        GpuPassProfiler::begin_span_opt(&self.gpu_profiler, &mut encoder, gpu_slot, 2);
        self.last_render_stats =
            r3d.execute_main_forward_pass(&self.queue, clear_rgb, &mut encoder, forward_ctx);
        compute_dispatches +=
            r3d.record_volumetric_composite(&self.queue, &mut encoder, camera, volumetric_config);
        GpuPassProfiler::end_span_opt(&mut self.gpu_profiler, &mut encoder, gpu_slot, 2);
        let main_opaque_pass_record_ms = main_timer.elapsed().as_secs_f32() * 1000.0;
        let gpu_culled_meshes = if staged.use_gpu_indirect {
            r3d.gpu_culling.latest_readback().map_or(0, |rb| {
                rb.main_frustum_culled.saturating_add(rb.main_hiz_culled)
            })
        } else {
            0
        };
        self.last_render_stats.culled_meshes = scene
            .culled_entities_count
            .saturating_add(gpu_culled_meshes);

        // Late Swapchain Acquisition:
        let has_viewport = self.viewport_texture.is_some();
        let early_acquired_surface = if !has_viewport {
            Some(acquire_surface_frame_parts(
                self.surface.as_ref(),
                &self.device,
                &self.config,
            )?)
        } else {
            None
        };

        // BLOOM & POST PROCESS
        let post_timer = std::time::Instant::now();
        let (target_view, target_w, target_h) = if let Some(vt) = &self.viewport_texture {
            (&vt.view, vt.width, vt.height)
        } else if let Some(early_surface) = &early_acquired_surface {
            (
                &early_surface.surface_view,
                early_surface.surface_size.0,
                early_surface.surface_size.1,
            )
        } else {
            return Ok(());
        };
        GpuPassProfiler::begin_span_opt(&self.gpu_profiler, &mut encoder, gpu_slot, 3);
        compute_dispatches += Self::record_post_process_composite(
            &mut encoder,
            post_pass::PostProcessStageContext {
                post_process: &mut r3d.post_process,
                queue: &self.queue,
                settings: &self.graphics_settings,
                target_view,
                view_proj: r3d.uniforms.camera_uniform.view_proj,
                shading_mode,
                delta_time: options.delta_time,
            },
        );

        // PASS 2: SCREEN-SPACE SILHOUETTE OUTLINE PASS
        r3d.execute_selection_outline_pass(
            &self.device,
            &mut encoder,
            target_view,
            &scene.selected_primitive_instances,
            &scene.selected_model_instances,
            asset_manager,
        );

        // PASS 3: POST-TONEMAP UNLIT EDITOR OVERLAYS (4x MSAA isolated resolve + composite)
        Self::encode_editor_overlay_pass(
            &self.device,
            &self.queue,
            &mut encoder,
            &mut self.editor_overlay,
            (target_view, target_w, target_h, overlay_msaa),
            editor_overlays,
        );
        let scene_depth_view = r3d.post_process.resolved_1x_depth_view(target_w, target_h);
        let logical_size = self
            .viewport_texture
            .as_ref()
            .map_or((target_w, target_h), |vt| {
                (vt.logical_width, vt.logical_height)
            });
        for vp_pass in viewport_passes {
            vp_pass.render_viewport_passes(ViewportPassTarget {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                color_view: target_view,
                color_format: self.config.format,
                depth_view: scene_depth_view,
                texture_size: (target_w, target_h),
                logical_size,
                scale_factor: options.scale_factor,
            });
        }
        GpuPassProfiler::end_span_opt(&mut self.gpu_profiler, &mut encoder, gpu_slot, 3);
        let post_process_pass_record_ms = post_timer.elapsed().as_secs_f32() * 1000.0;

        // Acquire swapchain surface now if it was deferred during decoupled viewport rendering
        let AcquiredFrameSurface {
            output,
            surface_view,
            surface_size,
            acquire_wait,
        } = match early_acquired_surface {
            Some(s) => s,
            None => acquire_surface_frame_parts(self.surface.as_ref(), &self.device, &self.config)?,
        };

        let ui_timer = std::time::Instant::now();
        if let Some(render_ui) = ui_renderer {
            GpuPassProfiler::begin_span_opt(&self.gpu_profiler, &mut encoder, gpu_slot, 4);
            self.last_viewport_rect = render_ui(UiRenderFrameInfo {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                surface_view: &surface_view,
                viewport_target: self.viewport_texture.as_ref(),
                scene_depth_view,
                surface_size,
            });
            GpuPassProfiler::end_span_opt(&mut self.gpu_profiler, &mut encoder, gpu_slot, 4);
        }
        let ui_pass_record_ms = ui_timer.elapsed().as_secs_f32() * 1000.0;

        let total_record_ms = shadow_pass_record_ms
            + main_opaque_pass_record_ms
            + post_process_pass_record_ms
            + ui_pass_record_ms;
        self.last_recording_timings = ae_diagnostic::RenderPassRecordingTimings {
            shadow_pass_record_ms,
            main_opaque_pass_record_ms,
            post_process_pass_record_ms,
            ui_pass_record_ms,
            total_record_ms,
        };

        self.last_render_stats.dispatched_compute = compute_dispatches;
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_ref(), gpu_slot) {
            p.resolve_and_copy(&mut encoder, s);
        }
        submit_and_present_parts(
            &self.queue,
            &mut self.last_present_wait_secs,
            Some(&mut r3d.gpu_culling.hiz),
            encoder,
            output,
            acquire_wait,
        );
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_mut(), gpu_slot) {
            p.begin_async_readback(s);
        }
        r3d.gpu_culling.begin_readback(cull_readback_slot);

        Ok(())
    }
}

fn acquire_surface_frame_parts(
    surface: Option<&wgpu::Surface<'static>>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) -> Result<AcquiredFrameSurface, RenderError> {
    let Some(surface) = surface else {
        return Err(RenderError::SurfaceLost);
    };
    let acquire_start = std::time::Instant::now();
    let output = match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(tex)
        | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
        wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
            surface.configure(device, config);
            return Err(RenderError::SurfaceLost);
        }
        wgpu::CurrentSurfaceTexture::Timeout => return Err(RenderError::Timeout),
        other => return Err(RenderError::Other(format!("{:?}", other))),
    };
    let acquire_wait = acquire_start.elapsed();
    let tex_extent = output.texture.size();
    let surface_size = resolve_surface_target_size(
        (tex_extent.width, tex_extent.height),
        (config.width, config.height),
    );
    let surface_view = output
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());

    Ok(AcquiredFrameSurface {
        output,
        surface_view,
        surface_size,
        acquire_wait,
    })
}

fn submit_and_present_parts(
    queue: &wgpu::Queue,
    last_present_wait_secs: &mut f32,
    hiz: Option<&mut crate::render::gpu_scene::GpuOcclusionHiz>,
    encoder: wgpu::CommandEncoder,
    output: wgpu::SurfaceTexture,
    acquire_wait: std::time::Duration,
) {
    let submit_start = std::time::Instant::now();
    queue.submit(std::iter::once(encoder.finish()));
    if let Some(hiz_pass) = hiz {
        hiz_pass.flush_retired();
    }
    let submit_wait = submit_start.elapsed();

    let present_start = std::time::Instant::now();
    queue.present(output);
    let present_wait = present_start.elapsed();

    *last_present_wait_secs = (acquire_wait + submit_wait + present_wait).as_secs_f32();
}

#[cfg(test)]
#[path = "pipeline/tests.rs"]
mod tests;
