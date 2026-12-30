// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Adapter feeding scene primitive and model geometry into [`ae_pbr::ShadowSystem`].

use super::forward_types::{
    IndirectDrawSources, PreparedModelBatch, indirect_cmd_byte_offset, resolve_material_override,
};
use crate::render::engine::Render3DState;
use crate::render::resources::resolve_surface_material_spec;
use ae_mesh::SubmeshAlphaMode;
use ae_pbr::{INSTANCE_SIZE, RenderInstanceItem};
use ae_plugin_api::PbrMaterial;

/// Per-primitive buffer offsets for depth-only directional shadow passes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ShadowBatchOffsets {
    pub all_instances_count: usize,
    pub triangle_instances_count: usize,
    pub tri_start: usize,
    pub cube_instances_count: usize,
    pub cube_start: usize,
    pub sphere_instances_count: usize,
    pub sphere_start: usize,
    pub cylinder_instances_count: usize,
    pub cylinder_start: usize,
    pub capsule_instances_count: usize,
    pub capsule_start: usize,
    pub torus_instances_count: usize,
    pub torus_start: usize,
}

/// Grouped scene geometry and indirect sources passed into [`Render3DState::execute_shadow_passes`].
pub(crate) struct ShadowPassParams<'a> {
    pub offsets: ShadowBatchOffsets,
    pub indirect: Option<IndirectDrawSources<'a>>,
    pub asset_manager: &'a crate::asset::AssetManager,
    pub model_batches: &'a [PreparedModelBatch],
    pub model_instances: &'a [RenderInstanceItem],
    pub material_overrides: &'a [PbrMaterial],
}

/// Bundled input for [`Render3DState::prepare_line_shadows`].
pub(crate) struct PrepareLineShadowsDesc<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub asset_manager: &'a crate::asset::AssetManager,
    pub scene: &'a crate::render::types::RenderScene,
    pub camera: &'a ae_camera::Camera,
    pub shadow_enabled: bool,
    pub shadow_cascades: u32,
    pub shadow_res: u32,
    pub shading_mode: super::forward::ForwardShadingMode,
    pub delta_time: f32,
}

impl Render3DState {
    /// Updates ribbon shadow buffers, color-pass `@group(3)` bind groups, and the unified
    /// back-to-front transparent queue, pruning stale GPU caches once per frame after both
    /// shadow and color preparation have stamped active entries.
    pub(crate) fn prepare_line_shadows(&mut self, desc: PrepareLineShadowsDesc<'_>) {
        let is_lit = desc.shading_mode == super::forward::ForwardShadingMode::Lit;
        if is_lit {
            if desc.delta_time.is_finite() && desc.delta_time > 0.0 {
                self.line_elapsed_time += desc.delta_time;
            }
            self.line_cache.begin_frame();
            if desc.shadow_enabled && !desc.scene.lines.is_empty() {
                let sun_dir = glam::Vec3::from_array(self.uniforms.light_uniform.direction);
                let splits = self.shadow.light_space_uniform.cascade_splits;
                let cascade_ortho_heights = ae_light::cascade_ortho_heights_from_splits(splits);
                let mut prep_ctx = crate::render::line::LineShadowPrepContext {
                    device: desc.device,
                    queue: desc.queue,
                    mesh_cache: &mut self.line_cache,
                    pipelines: &mut self.line_pipelines,
                    shaders: &desc.asset_manager.shaders,
                    textures: &desc.asset_manager.textures,
                    fallbacks: self.material_cache.fallbacks(),
                    light_dir_to_sun: sun_dir,
                    cascade_count: desc.shadow_cascades,
                    shadow_resolution: desc.shadow_res,
                    cascade_ortho_heights,
                    elapsed_time: self.line_elapsed_time,
                };
                crate::render::line::prepare_line_shadow_draws(
                    &mut prep_ctx,
                    &desc.scene.lines,
                    &mut self.line_shadow_scratch,
                );
            } else {
                self.line_shadow_scratch.clear_draws();
            }

            let (_, _, forward_depth_view) = self.post_process.forward_targets();
            let (target_w, target_h) = self.post_process.target_size();
            let msaa_samples = self.post_process.msaa_samples;
            let prepass_target = self.post_process.screen_space.prepass_depth_target();
            let (prepass_depth_view, prepass_gen) = prepass_target
                .filter(|&(_, dw, dh, _)| dw == target_w && dh == target_h)
                .map_or((None, 0), |(view, _, _, pgen)| (Some(view), pgen));
            let depth_target_key = crate::render::line::LineDepthTargetKey {
                width: target_w,
                height: target_h,
                msaa_samples,
                has_resolved_1x_depth: prepass_depth_view.is_some(),
                prepass_generation: prepass_gen,
            };
            let view_params =
                crate::render::line::line_view_params_from_camera(desc.camera, target_h);
            let mut color_ctx = crate::render::line::LineColorPrepContext {
                device: desc.device,
                queue: desc.queue,
                mesh_cache: &mut self.line_cache,
                pipelines: &mut self.line_pipelines,
                shaders: &desc.asset_manager.shaders,
                textures: &desc.asset_manager.textures,
                fallbacks: self.material_cache.fallbacks(),
                view_id: crate::render::line::LineViewId::Main,
                view_params,
                scene_format: self.post_process.scene_format,
                msaa_samples,
                prepass_depth_view,
                forward_depth_view,
                depth_target_key,
                elapsed_time: self.line_elapsed_time,
            };
            crate::render::line::prepare_line_color_draws(
                &mut color_ctx,
                &desc.scene.lines,
                &mut self.line_color_scratch,
            );

            self.line_cache.prune_stale(120);
            self.line_shadow_scratch.prune_stale(120);
            self.line_color_scratch.prune_stale(120);
            self.line_pipelines
                .prune_missing_custom_shaders(&desc.asset_manager.shaders);
        } else {
            self.line_cache.begin_frame();
            self.line_shadow_scratch.clear_draws();
            self.line_color_scratch.clear_draws();
            self.line_cache.prune_stale(120);
            self.line_shadow_scratch.prune_stale(120);
            self.line_color_scratch.prune_stale(120);
            self.line_pipelines
                .prune_missing_custom_shaders(&desc.asset_manager.shaders);
        }

        let model_slice = if is_lit {
            self.frame_scratch.transparent_model_draws.as_slice()
        } else {
            &[]
        };
        let line_slice = if is_lit {
            self.line_color_scratch.transparent_draws.as_slice()
        } else {
            &[]
        };
        super::forward_types::build_unified_transparent_queue(
            model_slice,
            &desc.scene.transparent_objs,
            line_slice,
            &mut self.frame_scratch.unified_transparent_queue,
        );
    }

    /// Executes all active directional shadow cascade passes against current scene geometry.
    pub(crate) fn execute_shadow_passes(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        shadow_enabled: bool,
        shadow_cascades: u32,
        params: ShadowPassParams<'_>,
    ) {
        let ShadowPassParams {
            offsets,
            indirect,
            asset_manager,
            model_batches,
            model_instances,
            material_overrides,
        } = params;
        let primitives = &self.geometry;
        let inst_buf = &primitives.instance_buffer;
        let prim_meshes = self.primitive_vertex_meshes();
        let prim_draws = [
            (
                offsets.triangle_instances_count,
                offsets.tri_start,
                &primitives.vertex_buffer,
                primitives.triangle_num_vertices,
            ),
            (
                offsets.cube_instances_count,
                offsets.cube_start,
                &primitives.cube_vertex_buffer,
                36,
            ),
            (
                offsets.sphere_instances_count,
                offsets.sphere_start,
                &primitives.sphere_vertex_buffer,
                primitives.sphere_num_vertices,
            ),
            (
                offsets.cylinder_instances_count,
                offsets.cylinder_start,
                &primitives.cylinder_vertex_buffer,
                primitives.cylinder_num_vertices,
            ),
            (
                offsets.capsule_instances_count,
                offsets.capsule_start,
                &primitives.capsule_vertex_buffer,
                primitives.capsule_num_vertices,
            ),
            (
                offsets.torus_instances_count,
                offsets.torus_start,
                &primitives.torus_vertex_buffer,
                primitives.torus_num_vertices,
            ),
        ];

        let has_indirect = indirect.as_ref().is_some_and(IndirectDrawSources::has_any);
        let has_line_shadows = self
            .line_shadow_scratch
            .has_any_for_cascades(shadow_cascades);
        let has_casters = offsets.all_instances_count > 0 || has_indirect || has_line_shadows;
        let stride_prim = std::mem::size_of::<crate::render::gpu_scene::DrawIndirectCmd>() as u64;
        let stride_model =
            std::mem::size_of::<crate::render::gpu_scene::DrawIndexedIndirectCmd>() as u64;

        self.shadow.execute_pass(
            encoder,
            shadow_enabled,
            shadow_cascades,
            has_casters,
            |cascade_pass| {
                // Record standard opaque + cutout geometry first so line shadow pipelines never
                // clobber `direct_pipeline` or `@group(1)` when `indirect` is absent.
                let draw_direct = offsets.all_instances_count > 0;
                if let Some(ind) = indirect
                    && ind.has_any()
                {
                    cascade_pass.begin_indirect_opaque_stage();
                    let pass_id = 1 + cascade_pass.cascade_index() as u32;
                    for (prim_idx, (vb, _)) in prim_meshes.iter().enumerate() {
                        if ind.prim_counts[prim_idx] > 0 {
                            let offset =
                                indirect_cmd_byte_offset(pass_id, 6, prim_idx as u32, stride_prim);
                            cascade_pass.draw_indirect(
                                vb.slice(..),
                                ind.prim_indirect_buffer,
                                offset,
                            );
                        }
                    }
                    let model_routes = ind.model_handles.len() as u32;
                    for (model_idx, &handle) in ind.model_handles.iter().enumerate() {
                        if ind.model_counts.get(model_idx).copied().unwrap_or(0) > 0
                            && let Some(model) = asset_manager.models.get(handle)
                            && model.num_indices > 0
                        {
                            let offset = indirect_cmd_byte_offset(
                                pass_id,
                                model_routes,
                                model_idx as u32,
                                stride_model,
                            );
                            cascade_pass.draw_indexed_indirect(
                                model.vertex_buffer.slice(..),
                                model.index_buffer.slice(..),
                                ind.model_indirect_buffer,
                                offset,
                            );
                        }
                    }
                    if draw_direct {
                        cascade_pass.begin_direct_opaque_stage();
                    }
                }

                if draw_direct {
                    for (count, start, vb, vert_count) in prim_draws {
                        if count > 0 {
                            cascade_pass.draw_vertices(
                                vb.slice(..),
                                inst_buf.slice((start * INSTANCE_SIZE) as u64..),
                                0..vert_count,
                                0..count as u32,
                            );
                        }
                    }

                    for batch in model_batches {
                        if batch.instance_count == 0 {
                            continue;
                        }
                        let Some(model) = asset_manager.models.get(batch.handle) else {
                            continue;
                        };
                        let count = batch.instance_count as u32;
                        let inst_slice =
                            inst_buf.slice((batch.buffer_offset * INSTANCE_SIZE) as u64..);
                        if model.submeshes.is_empty() {
                            cascade_pass.draw_indexed(
                                model.vertex_buffer.slice(..),
                                model.index_buffer.slice(..),
                                inst_slice,
                                0..model.num_indices,
                                0..count,
                            );
                        } else {
                            for submesh in &model.submeshes {
                                if submesh.alpha_mode == SubmeshAlphaMode::Opaque {
                                    cascade_pass.draw_indexed(
                                        model.vertex_buffer.slice(..),
                                        model.index_buffer.slice(..),
                                        inst_slice,
                                        submesh.start_index
                                            ..(submesh.start_index + submesh.index_count),
                                        0..count,
                                    );
                                }
                            }
                        }
                    }

                    let has_any_cutout = model_batches.iter().any(|batch| {
                        batch.instance_count > 0
                            && asset_manager.models.get(batch.handle).is_some_and(|model| {
                                model
                                    .submeshes
                                    .iter()
                                    .any(|s| s.alpha_mode == SubmeshAlphaMode::Mask)
                            })
                    });
                    if has_any_cutout {
                        cascade_pass.begin_cutout_stage();
                        for batch in model_batches {
                            if batch.instance_count == 0 {
                                continue;
                            }
                            let Some(model) = asset_manager.models.get(batch.handle) else {
                                continue;
                            };
                            if !model
                                .submeshes
                                .iter()
                                .any(|s| s.alpha_mode == SubmeshAlphaMode::Mask)
                            {
                                continue;
                            }
                            let insts = &model_instances
                                [batch.instance_start..batch.instance_start + batch.instance_count];
                            let mut cur = 0;
                            while cur < insts.len() {
                                let start = cur;
                                let override_tex = insts[cur].texture;
                                let mat_id = insts[cur].material_id;
                                while cur < insts.len()
                                    && insts[cur].texture == override_tex
                                    && insts[cur].material_id == mat_id
                                {
                                    cur += 1;
                                }
                                let count = (cur - start) as u32;
                                let inst_slice = inst_buf.slice(
                                    ((batch.buffer_offset + start) * INSTANCE_SIZE) as u64..,
                                );
                                let mat_override =
                                    resolve_material_override(material_overrides, mat_id);

                                for submesh in &model.submeshes {
                                    if submesh.alpha_mode == SubmeshAlphaMode::Mask {
                                        let (uniform, slots) = resolve_surface_material_spec(
                                            Some(model),
                                            Some(submesh),
                                            override_tex,
                                            mat_override,
                                            &asset_manager.textures,
                                        );
                                        let cache_id = self.material_cache.resolve_id(
                                            &uniform,
                                            &slots,
                                            &asset_manager.textures,
                                        );
                                        cascade_pass.set_cutout_material(
                                            self.material_cache.bind_group(cache_id),
                                        );
                                        cascade_pass.draw_indexed(
                                            model.vertex_buffer.slice(..),
                                            model.index_buffer.slice(..),
                                            inst_slice,
                                            submesh.start_index
                                                ..(submesh.start_index + submesh.index_count),
                                            0..count,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                crate::render::line::record_line_shadow_draws_for_cascade(
                    cascade_pass,
                    &self.line_cache,
                    &self.line_pipelines,
                    &asset_manager.textures,
                    &self.line_shadow_scratch,
                );
            },
        );
    }
}
