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
pub use surface::{VIEWPORT_BUCKET_SIZE, quantize_dimension, resolve_surface_target_size};

use super::forward;
use crate::render::engine::state::{RenderOptions, RenderState};
use crate::render::types::{OverlayRenderer, RenderError};
use crate::render::viewport_texture::ViewportTexture;
use ae_camera::{Camera, ViewportRect};

/// Type alias for the UI render callback to reduce type complexity.
///
/// The sixth argument `(u32, u32)` provides the authoritative physical pixel dimensions
/// `(width, height)` of the acquired swapchain surface texture for the current frame.
pub type UiRenderCallback<'a> = &'a mut dyn FnMut(
    &wgpu::Device,
    &wgpu::Queue,
    &mut wgpu::CommandEncoder,
    &wgpu::TextureView,
    Option<&wgpu::TextureView>,
    (u32, u32),
) -> ViewportRect;

/// Parameters for executing a single frame rendering pipeline pass.
pub struct RenderFrameParams<'a> {
    pub scene: &'a mut crate::render::types::RenderScene,
    pub camera: &'a Camera,
    /// Scene-space overlays rendered inside the main forward pass with depth testing.
    pub overlays: &'a [&'a dyn OverlayRenderer],
    /// Post-tonemap screen-space overlays (gizmos, editor HUD) rendered directly onto target_view.
    pub editor_overlays: &'a [&'a dyn OverlayRenderer],
    pub asset_manager: &'a crate::asset::AssetManager,
    pub enabled_modules: &'a std::collections::HashSet<ae_core::modules::EngineModule>,
    pub options: &'a RenderOptions,
    pub ui_renderer: Option<UiRenderCallback<'a>>,
}

impl RenderState {
    /// Evaluates the active environment color converted from sRGB to linear gamma space.
    ///
    /// Avoids repeating redundant perceptual powf(2.2) conversions across render passes.
    #[inline]
    pub fn environment_clear_color(&self) -> wgpu::Color {
        let [r, g, b] = ae_light::linear_clear_rgb(self.graphics_settings.environment_color);
        wgpu::Color { r, g, b, a: 1.0 }
    }

    /// Acquires the next swapchain surface texture, handling surface loss and reconfiguration.
    pub(crate) fn acquire_surface_frame(&self) -> Result<AcquiredFrameSurface, RenderError> {
        let Some(ref surface) = self.surface else {
            return Err(RenderError::SurfaceLost);
        };
        let acquire_start = std::time::Instant::now();
        let output = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&self.device, &self.config);
                return Err(RenderError::SurfaceLost);
            }
            other => return Err(RenderError::Other(format!("{:?}", other))),
        };
        let acquire_wait = acquire_start.elapsed();
        let tex_extent = output.texture.size();
        let surface_size = resolve_surface_target_size(
            (tex_extent.width, tex_extent.height),
            (self.config.width, self.config.height),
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

    /// Submits the finished command encoder and presents the frame to the display subsystem.
    ///
    /// Aggregates surface acquisition, queue submission, and presentation latencies into `last_present_wait_secs`.
    pub(crate) fn submit_and_present(
        &mut self,
        encoder: wgpu::CommandEncoder,
        output: wgpu::SurfaceTexture,
        acquire_wait: std::time::Duration,
    ) {
        let submit_start = std::time::Instant::now();
        self.queue.submit(std::iter::once(encoder.finish()));
        let submit_wait = submit_start.elapsed();

        let present_start = std::time::Instant::now();
        self.queue.present(output);
        let present_wait = present_start.elapsed();

        self.last_present_wait_secs = (acquire_wait + submit_wait + present_wait).as_secs_f32();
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
            asset_manager,
            enabled_modules,
            options,
            ui_renderer,
        } = params;
        if self.size.width == 0 || self.size.height == 0 {
            return Ok(());
        }

        // Resize viewport texture and post-process systems if the last known viewport rect size changed or is not yet initialized
        let scale = if options.scale_factor > 0.0 {
            options.scale_factor
        } else {
            1.0
        };
        let vp_w = ((self.last_viewport_rect.max_x - self.last_viewport_rect.min_x) * scale)
            .max(0.0) as u32;
        let vp_h = ((self.last_viewport_rect.max_y - self.last_viewport_rect.min_y) * scale)
            .max(0.0) as u32;
        if vp_w > 0 && vp_h > 0 {
            let bucket_w = quantize_dimension(vp_w, VIEWPORT_BUCKET_SIZE);
            let bucket_h = quantize_dimension(vp_h, VIEWPORT_BUCKET_SIZE);

            let needs_resize = match &self.viewport_texture {
                Some(vt) => vt.width != bucket_w || vt.height != bucket_h,
                None => true,
            };
            if needs_resize {
                self.viewport_texture = Some(ViewportTexture::new(
                    &self.device,
                    bucket_w,
                    bucket_h,
                    vp_w,
                    vp_h,
                    self.config.format,
                    "Viewport Texture",
                ));

                // Re-configure post-process pipeline intermediate targets to bucketed viewport size
                let vp_config = wgpu::SurfaceConfiguration {
                    usage: self.config.usage,
                    format: self.config.format,
                    width: bucket_w,
                    height: bucket_h,
                    present_mode: self.config.present_mode,
                    alpha_mode: self.config.alpha_mode,
                    view_formats: vec![],
                    desired_maximum_frame_latency: self.config.desired_maximum_frame_latency,
                    color_space: self.config.color_space,
                };
                self.post_process.resize(
                    &self.device,
                    &vp_config,
                    self.graphics_settings.msaa_samples,
                );
                self.gpu_culling.hiz.invalidate_history();
            } else if let Some(vt) = &mut self.viewport_texture {
                vt.logical_width = vp_w;
                vt.logical_height = vp_h;
            }
            if self.outline.width != bucket_w || self.outline.height != bucket_h {
                self.outline
                    .resize(&self.device, &self.queue, bucket_w, bucket_h);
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
            self.post_process.invalidate_screen_space_history();
            self.gpu_culling.hiz.invalidate_history();
            self.last_ss_camera_pos = None;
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
                let vt_view = self.viewport_texture.as_ref().map(|vt| &vt.view);
                self.last_viewport_rect = render_ui(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &surface_view,
                    vt_view,
                    surface_size,
                );
            }

            self.submit_and_present(encoder, output, acquire_wait);
            return Ok(());
        }

        if is_2d_mode {
            self.post_process.invalidate_screen_space_history();
            self.gpu_culling.hiz.invalidate_history();
            self.last_ss_camera_pos = None;
            return self.render_2d_frame(overlays, editor_overlays, ui_renderer);
        }

        let shading_mode = super::forward::resolve_forward_shading_mode(
            options.wireframe_enabled,
            self.pipelines.wireframe_pipeline.is_some(),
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
        self.post_process.sync_screen_space(&self.device, ss_config);

        let cur_ss_gen = self.post_process.screen_space.generation();
        if cur_ss_gen != self.last_screen_space_gen {
            if let Some((gtao_view, ssr_view)) = self.post_process.screen_space.output_views() {
                self.uniforms.set_screen_space_targets(
                    &self.device,
                    Some(gtao_view),
                    Some(ssr_view),
                );
            } else {
                self.uniforms
                    .set_screen_space_targets(&self.device, None, None);
            }
            self.last_screen_space_gen = cur_ss_gen;
        }
        self.post_process.sync_volumetric(
            &self.device,
            volumetric_config,
            &self.shadow.shadow_array_view,
            &self.shadow.shadow_sampler,
        );

        let cam_p = [camera.position.x, camera.position.y, camera.position.z];
        if let Some(prev_p) = self.last_ss_camera_pos {
            let jump_sq = (cam_p[0] - prev_p[0]).powi(2)
                + (cam_p[1] - prev_p[1]).powi(2)
                + (cam_p[2] - prev_p[2]).powi(2);
            if jump_sq > 625.0 {
                self.post_process.invalidate_screen_space_history();
                self.gpu_culling.hiz.invalidate_history();
            }
        }
        self.last_ss_camera_pos = Some(cam_p);

        let upload_timer = std::time::Instant::now();
        if scene.transparent_objs.len() > 1 {
            scene
                .transparent_objs
                .sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        }

        let triangle_instances = &scene.triangle_instances;
        let cube_instances = &scene.cube_instances;
        let sphere_instances = &scene.sphere_instances;
        let cylinder_instances = &scene.cylinder_instances;
        let capsule_instances = &scene.capsule_instances;
        let torus_instances = &scene.torus_instances;
        let transparent_objs = &scene.transparent_objs;
        let model_instance_data = &scene.model_instance_data;

        self.frame_scratch.clear();

        let total_primitive_instances = triangle_instances.len()
            + cube_instances.len()
            + sphere_instances.len()
            + cylinder_instances.len()
            + capsule_instances.len()
            + torus_instances.len()
            + transparent_objs.len();

        let total_model_instances: usize = model_instance_data.values().map(Vec::len).sum();

        self.frame_scratch
            .all_instances
            .reserve(total_primitive_instances + total_model_instances);
        self.frame_scratch
            .all_instance_materials
            .reserve(total_primitive_instances + total_model_instances);
        self.frame_scratch
            .populate_material_palette(&scene.material_overrides);

        // Buffer Prep
        let tri_start = self
            .frame_scratch
            .push_primitives(triangle_instances, &scene.material_overrides);
        let cube_start = self
            .frame_scratch
            .push_primitives(cube_instances, &scene.material_overrides);
        let sphere_start = self
            .frame_scratch
            .push_primitives(sphere_instances, &scene.material_overrides);
        let cylinder_start = self
            .frame_scratch
            .push_primitives(cylinder_instances, &scene.material_overrides);
        let capsule_start = self
            .frame_scratch
            .push_primitives(capsule_instances, &scene.material_overrides);
        let torus_start = self
            .frame_scratch
            .push_primitives(torus_instances, &scene.material_overrides);

        let sprite_start = self.frame_scratch.all_instances.len();
        self.frame_scratch
            .all_instances
            .extend(transparent_objs.iter().map(|(_, _, i)| *i));
        self.frame_scratch
            .all_instance_materials
            .extend(std::iter::repeat_n(
                ae_pbr::InstanceMaterialIndex::FALLBACK,
                transparent_objs.len(),
            ));
        self.frame_scratch
            .all_instance_materials
            .extend(std::iter::repeat_n(
                ae_pbr::InstanceMaterialIndex::FALLBACK,
                transparent_objs.len(),
            ));

        let cam_pos = camera.position_vec3();

        for (handle, insts) in model_instance_data {
            if insts.is_empty() {
                continue;
            }
            if let Some(model) = asset_manager.models.get(*handle) {
                let buffer_offset = self.frame_scratch.all_instances.len();
                self.frame_scratch
                    .model_starts
                    .insert(*handle, buffer_offset);
                self.frame_scratch
                    .all_instances
                    .extend(insts.iter().map(|item| item.instance));
                self.frame_scratch
                    .all_instance_materials
                    .extend(std::iter::repeat_n(
                        ae_pbr::InstanceMaterialIndex::FALLBACK,
                        insts.len(),
                    ));
                self.frame_scratch
                    .all_instance_materials
                    .extend(std::iter::repeat_n(
                        ae_pbr::InstanceMaterialIndex::FALLBACK,
                        insts.len(),
                    ));
                let instance_start = self.frame_scratch.model_instances.len();
                self.frame_scratch.model_instances.extend_from_slice(insts);
                let instance_count = insts.len();

                self.frame_scratch
                    .model_batches
                    .push(forward::PreparedModelBatch {
                        handle: *handle,
                        instance_start,
                        instance_count,
                        buffer_offset,
                    });

                // O(N) Camera Distance Evaluation for Transparent Submeshes
                // If any submesh requires alpha blending, computes distance squared ONCE per instance
                // and reuses it across all blended submeshes instead of repeating O(N * M) calculations.
                let has_blend_submeshes = model
                    .submeshes
                    .iter()
                    .any(|s| s.alpha_mode == ae_mesh::SubmeshAlphaMode::Blend);

                if has_blend_submeshes {
                    for (inst_idx, item) in insts.iter().enumerate() {
                        let dx = item.world_position[0] - cam_pos.x;
                        let dy = item.world_position[1] - cam_pos.y;
                        let dz = item.world_position[2] - cam_pos.z;
                        let dist_sq = dx * dx + dy * dy + dz * dz;

                        for (submesh_index, submesh) in model.submeshes.iter().enumerate() {
                            if submesh.alpha_mode == ae_mesh::SubmeshAlphaMode::Blend {
                                self.frame_scratch.transparent_model_draws.push(
                                    forward::TransparentSubmeshDraw {
                                        distance_sq: dist_sq,
                                        handle: *handle,
                                        submesh_index,
                                        buffer_offset,
                                        instance_index: inst_idx,
                                        override_tex: item.texture,
                                        material_id: item.material_id,
                                        probe_id: item.probe_id,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        // Sort transparent model submeshes Back-to-Front (descending distance) using engine scratch method
        self.frame_scratch.sort_transparent_model_draws();

        self.geometry.update_instances_with_materials(
            &self.device,
            &self.queue,
            &self.frame_scratch.all_instances,
            &self.frame_scratch.all_instance_materials,
        );
        self.uniforms.update_material_palette(
            &self.device,
            &self.queue,
            &self.frame_scratch.material_palette,
        );

        self.uniforms.update(&self.queue, camera);
        self.uniforms.light_uniform.grid_scale = if options.grid_scale > 0.001 {
            options.grid_scale
        } else {
            1.0
        };
        self.uniforms
            .update_pbr_config(&self.queue, self.graphics_settings.to_pbr_global_uniform());
        self.ibl_system
            .set_resolution(self.graphics_settings.pbr.ibl_resolution);
        self.uniforms.update_environment(
            &self.queue,
            &self.graphics_settings.to_environment_light_config(),
            &scene.light_uniform,
        );

        // Shadow Cascades share the sun vector
        self.shadow.update_cascades(
            &self.queue,
            &self.graphics_settings.to_cascade_config(),
            camera,
            cgmath::Vector3::new(
                self.uniforms.light_uniform.direction[0],
                self.uniforms.light_uniform.direction[1],
                self.uniforms.light_uniform.direction[2],
            ),
        );

        // Write effective post-processing & bloom parameters (cached inside PostProcessSystem)
        self.post_process
            .set_bloom_params(&self.queue, self.graphics_settings.to_bloom_params());

        self.prepare_frame_materials(scene, asset_manager);
        self.prepare_ibl_and_probes(scene, asset_manager);
        self.gpu_scene
            .stage_pending_uploads(&self.device, &self.queue);
        self.prepare_gpu_culling(camera, asset_manager, self.graphics_settings.shadow_enabled);
        self.last_gpu_upload_ms = upload_timer.elapsed().as_secs_f32() * 1000.0;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("3D Forward Command Encoder"),
            });
        self.gpu_scene.record_scatter_pass(&mut encoder);
        self.gpu_culling.record_passes(&mut encoder);
        let gpu_slot = self.gpu_poll_and_reserve();

        let shadow_timer = std::time::Instant::now();
        if shading_mode == super::forward::ForwardShadingMode::Lit {
            self.gpu_span_begin(&mut encoder, gpu_slot, 0);
            self.execute_shadow_passes(
                &mut encoder,
                super::shadow::ShadowBatchOffsets {
                    all_instances_count: self.frame_scratch.all_instances.len(),
                    triangle_instances_count: triangle_instances.len(),
                    tri_start,
                    cube_instances_count: cube_instances.len(),
                    cube_start,
                    sphere_instances_count: sphere_instances.len(),
                    sphere_start,
                    cylinder_instances_count: cylinder_instances.len(),
                    cylinder_start,
                    capsule_instances_count: capsule_instances.len(),
                    capsule_start,
                    torus_instances_count: torus_instances.len(),
                    torus_start,
                },
                asset_manager,
                model_instance_data,
                &scene.material_overrides,
            );
            self.gpu_span_end(&mut encoder, gpu_slot, 0);
        }
        let shadow_pass_record_ms = shadow_timer.elapsed().as_secs_f32() * 1000.0;

        let forward_ctx = forward::ForwardPassContext {
            options,
            all_instances_len: self.frame_scratch.all_instances.len(),
            triangle_instances,
            tri_start,
            cube_instances,
            cube_start,
            sphere_instances,
            sphere_start,
            cylinder_instances,
            cylinder_start,
            capsule_instances,
            capsule_start,
            torus_instances,
            torus_start,
            transparent_objs,
            sprite_start,
            model_batches: &self.frame_scratch.model_batches,
            model_instances: &self.frame_scratch.model_instances,
            transparent_model_draws: &self.frame_scratch.transparent_model_draws,
            material_overrides: &scene.material_overrides,
            reflection_probes: &scene.reflection_probes,
            overlays,
            asset_manager,
        };

        // STAGE 5 PRE-PASS PIPELINE: 1x Depth+Normal -> Hi-Z MIN -> GTAO & prev_hdr_scene SSR
        let main_timer = std::time::Instant::now();
        if ss_config.is_active()
            && let Some((prepass_depth, prepass_normal)) =
                self.post_process.screen_space.prepass_targets()
        {
            self.gpu_span_begin(&mut encoder, gpu_slot, 1);
            self.execute_depth_normal_prepass(
                &mut encoder,
                prepass_depth,
                prepass_normal,
                &forward_ctx,
            );
            gpu_cull::record_occlusion_hiz_build(
                &self.device,
                &mut self.gpu_culling.hiz,
                self.post_process.prepass_depth_target(),
                self.uniforms.camera_uniform.view_proj,
                &mut encoder,
            );
            let ss_camera = ae_post_process::ScreenSpaceCameraData {
                view_proj: self.uniforms.camera_uniform.view_proj,
                view_inv: self.uniforms.camera_uniform.view_inv,
                proj_inv: self.uniforms.camera_uniform.proj_inv,
                camera_pos: self.uniforms.camera_uniform.camera_pos,
            };
            self.post_process.execute_screen_space_compute(
                &mut encoder,
                &self.queue,
                &ss_camera,
                ss_config,
            );
            super::super::GpuPassProfiler::end_span_opt(
                &mut self.gpu_profiler,
                &mut encoder,
                gpu_slot,
                1,
            );
        }

        // PASS 1: MAIN FORWARD PASS (renders to decoupled scene_texture / MSAA target)
        self.gpu_span_begin(&mut encoder, gpu_slot, 2);
        self.last_render_stats = self.execute_main_forward_pass(&mut encoder, forward_ctx);
        self.record_volumetric_composite(&mut encoder, camera, volumetric_config);
        super::super::GpuPassProfiler::end_span_opt(
            &mut self.gpu_profiler,
            &mut encoder,
            gpu_slot,
            2,
        );
        let main_opaque_pass_record_ms = main_timer.elapsed().as_secs_f32() * 1000.0;
        self.last_render_stats.culled_meshes = scene.culled_entities_count;

        // Late Swapchain Acquisition:
        // When decoupled ViewportTexture is active, defer swapchain surface acquisition
        // until post-processing and outlines have recorded their commands.
        // This avoids blocking CPU threads on VSync (FIFO/Mailbox get_current_texture stalls)
        // during shadow cascade updates, forward pass encoding, and bloom execution.
        let has_viewport = self.viewport_texture.is_some();
        let early_acquired_surface = if !has_viewport {
            Some(self.acquire_surface_frame()?)
        } else {
            None
        };

        // BLOOM & POST PROCESS
        let post_timer = std::time::Instant::now();
        let overlay_msaa = self.editor_overlay_msaa_samples();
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
        self.gpu_span_begin(&mut encoder, gpu_slot, 3);
        Self::record_post_process_composite(
            &mut encoder,
            post_pass::PostProcessStageContext {
                post_process: &mut self.post_process,
                queue: &self.queue,
                settings: &self.graphics_settings,
                target_view,
                view_proj: self.uniforms.camera_uniform.view_proj,
                shading_mode,
                delta_time: options.delta_time,
            },
        );

        // PASS 2: SCREEN-SPACE SILHOUETTE OUTLINE PASS
        self.execute_selection_outline_pass(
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
        self.gpu_span_end(&mut encoder, gpu_slot, 3);
        let post_process_pass_record_ms = post_timer.elapsed().as_secs_f32() * 1000.0;

        // Acquire swapchain surface now if it was deferred during decoupled viewport rendering
        let AcquiredFrameSurface {
            output,
            surface_view,
            surface_size,
            acquire_wait,
        } = match early_acquired_surface {
            Some(s) => s,
            None => self.acquire_surface_frame()?,
        };

        let ui_timer = std::time::Instant::now();
        if let Some(render_ui) = ui_renderer {
            self.gpu_span_begin(&mut encoder, gpu_slot, 4);
            let vt_view = self.viewport_texture.as_ref().map(|vt| &vt.view);
            self.last_viewport_rect = render_ui(
                &self.device,
                &self.queue,
                &mut encoder,
                &surface_view,
                vt_view,
                surface_size,
            );
            self.gpu_span_end(&mut encoder, gpu_slot, 4);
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

        self.gpu_resolve_and_copy(&mut encoder, gpu_slot);
        self.submit_and_present(encoder, output, acquire_wait);
        self.gpu_begin_readback(gpu_slot);

        Ok(())
    }
}

#[cfg(test)]
#[path = "pipeline/tests.rs"]
mod tests;