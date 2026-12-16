// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Forward scene rendering pass for skybox, ground grid, primitives, 3D models, sprites, and editor overlays.
//!
//! Employs contiguous batch iteration, precomputed matrix reflection parity, and redundant state command elimination
//! to minimize CPU-side submission overhead and GPU state thrashing.

use crate::render::engine::Render3DState;
use crate::render::types::FrameRenderStats;
use ae_mesh::SubmeshAlphaMode;
use ae_pbr::INSTANCE_SIZE;

pub(crate) use super::forward_types::{
    ActivePipeline, ForwardShadingMode, IndirectDrawSources, PrimitiveBatchSpec, RenderPassTracker,
    SurfaceMaterialQuery, indirect_cmd_byte_offset, is_override_double_sided, record_draw_stats,
    resolve_forward_shading_mode, resolve_material_override,
};
pub use super::forward_types::{ForwardPassContext, PreparedModelBatch, TransparentSubmeshDraw};

/// Configuration descriptor for batching model submeshes by alpha blending mode.
struct ModelBatchPassConfig<'a> {
    batches: &'a [PreparedModelBatch],
    target_mode: SubmeshAlphaMode,
    is_cutout: bool,
}

impl Render3DState {
    pub(crate) fn bind_surface_material_at<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
        group_slot: u32,
        query: SurfaceMaterialQuery<'_>,
    ) {
        let mat_override = resolve_material_override(ctx.material_overrides, query.material_id);
        let (uniform, slots) = crate::render::resources::resolve_surface_material_spec(
            query.model,
            query.submesh,
            query.override_tex,
            mat_override,
            &ctx.asset_manager.textures,
        );
        let mat_cache_id =
            self.material_cache
                .resolve_id(&uniform, &slots, &ctx.asset_manager.textures);
        tracker.bind_material_at(
            pass,
            group_slot,
            mat_cache_id,
            self.material_cache.bind_group(mat_cache_id),
        );
    }

    fn bind_forward_model_pipeline<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tracker: &mut RenderPassTracker,
        is_cutout: bool,
        mirrored: bool,
        double_sided: bool,
    ) {
        let (kind, pipeline) = match (is_cutout, double_sided, mirrored) {
            (true, true, _) => (
                ActivePipeline::CutoutDoubleSided,
                &self.pipelines.cutout_pipeline_double_sided,
            ),
            (true, false, true) => (ActivePipeline::CutoutCw, &self.pipelines.cutout_pipeline_cw),
            (true, false, false) => (ActivePipeline::CutoutCcw, &self.pipelines.cutout_pipeline),
            (false, true, _) => (
                ActivePipeline::RenderDoubleSided,
                &self.pipelines.render_pipeline_double_sided,
            ),
            (false, false, true) => (ActivePipeline::RenderCw, &self.pipelines.render_pipeline_cw),
            (false, false, false) => (ActivePipeline::RenderCcw, &self.pipelines.render_pipeline),
        };
        tracker.set_pipeline(pass, kind, pipeline);
    }

    fn bind_surface_material<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
        query: SurfaceMaterialQuery<'_>,
    ) {
        self.bind_surface_material_at(pass, tracker, ctx, 3, query);
    }
    /// Executes the main forward render pass:
    /// Skybox → Grid → Opaque Primitives & Models → Cutout Models → Wireframe → Transparent Models → Sprites → Overlays.
    pub(crate) fn execute_main_forward_pass(
        &self,
        queue: &wgpu::Queue,
        clear_rgb: wgpu::Color,
        encoder: &mut wgpu::CommandEncoder,
        ctx: ForwardPassContext<'_>,
    ) -> FrameRenderStats {
        let mut stats = FrameRenderStats::default();

        let (color_view, resolve_target, depth_view) = self.post_process.forward_targets();

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Main Forward Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_rgb),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_bind_group(0, &self.uniforms.camera_bind_group, &[]);
        pass.set_bind_group(1, &self.uniforms.light_bind_group, &[]);
        pass.set_bind_group(2, &self.shadow.shadow_bind_group, &[]);

        let mut tracker = RenderPassTracker::default();

        // --- SKY ---
        tracker.set_pipeline(&mut pass, ActivePipeline::Sky, &self.pipelines.sky_pipeline);
        pass.set_bind_group(1, &self.uniforms.sky_bind_group, &[]);
        pass.draw(0..3, 0..1);

        // Restore global light/IBL group for geometry passes
        tracker.reset_light_probe();
        tracker.bind_light_probe(&mut pass, 0, &self.uniforms.light_bind_group);

        // --- GRID ---
        if ctx.options.grid_enabled {
            tracker.set_pipeline(
                &mut pass,
                ActivePipeline::Grid,
                &self.pipelines.grid_pipeline,
            );
            pass.set_vertex_buffer(0, self.geometry.grid_vertex_buffer.slice(..));
            pass.draw(0..6, 0..1);
        }

        let shading_mode = resolve_forward_shading_mode(
            ctx.options.wireframe_enabled,
            self.pipelines.wireframe_pipeline.is_some(),
        );
        let has_indirect = ctx
            .indirect
            .as_ref()
            .is_some_and(IndirectDrawSources::has_any);

        if ctx.all_instances_len > 0 || (shading_mode == ForwardShadingMode::Lit && has_indirect) {
            match shading_mode {
                ForwardShadingMode::Lit => {
                    if let Some(ind) = ctx.indirect
                        && ind.has_any()
                    {
                        self.draw_indirect_geometry(
                            &mut pass,
                            &ind,
                            &ctx,
                            &mut tracker,
                            &mut stats,
                        );
                    }
                    if ctx.all_instances_len > 0 {
                        // --- PRIMITIVES (OPAQUE FALLBACK) ---
                        self.draw_all_primitives(&mut pass, &ctx, &mut tracker, &mut stats);

                        // --- PASS 1a: OPAQUE SUBMESHES ---
                        self.draw_model_batches(
                            &mut pass,
                            ModelBatchPassConfig {
                                batches: ctx.model_batches,
                                target_mode: SubmeshAlphaMode::Opaque,
                                is_cutout: false,
                            },
                            &mut tracker,
                            &ctx,
                            &mut stats,
                        );

                        // --- PASS 1b: CUTOUT / MASK SUBMESHES ---
                        let has_cutout = ctx.model_batches.iter().any(|b| {
                            ctx.asset_manager
                                .models
                                .get(b.handle)
                                .map(|m| {
                                    m.submeshes
                                        .iter()
                                        .any(|s| s.alpha_mode == SubmeshAlphaMode::Mask)
                                })
                                .unwrap_or(false)
                        });
                        if has_cutout {
                            self.draw_model_batches(
                                &mut pass,
                                ModelBatchPassConfig {
                                    batches: ctx.model_batches,
                                    target_mode: SubmeshAlphaMode::Mask,
                                    is_cutout: true,
                                },
                                &mut tracker,
                                &ctx,
                                &mut stats,
                            );
                        }

                        // --- PASS 2: TRANSPARENT SUBMESHES (BACK-TO-FRONT SORTED) ---
                        if !ctx.transparent_model_draws.is_empty() {
                            self.draw_transparent_submeshes(
                                &mut pass,
                                ctx.transparent_model_draws,
                                &mut tracker,
                                &ctx,
                                &mut stats,
                            );
                        }
                    }
                }
                ForwardShadingMode::Wireframe => {
                    // --- WIREFRAME SHADING PASS (replaces solid PBR/transparent passes) ---
                    self.draw_wireframe_pass(&mut pass, &ctx, &mut tracker, &mut stats);
                }
            }
        }

        // --- SPRITES (BACK-TO-FRONT SORTED) ---
        if !ctx.transparent_objs.is_empty() {
            self.draw_sprites(&mut pass, &ctx, &mut tracker, &mut stats);
        }

        // --- EDITOR OVERLAYS ---
        for ov in ctx.overlays {
            ov.draw_overlay(queue, &mut pass);
        }

        drop(pass);
        stats
    }

    pub(crate) fn primitive_vertex_meshes(&self) -> [(&wgpu::Buffer, u32); 6] {
        [
            (
                &self.geometry.vertex_buffer,
                self.geometry.triangle_num_vertices,
            ),
            (&self.geometry.cube_vertex_buffer, 36),
            (
                &self.geometry.sphere_vertex_buffer,
                self.geometry.sphere_num_vertices,
            ),
            (
                &self.geometry.cylinder_vertex_buffer,
                self.geometry.cylinder_num_vertices,
            ),
            (
                &self.geometry.capsule_vertex_buffer,
                self.geometry.capsule_num_vertices,
            ),
            (
                &self.geometry.torus_vertex_buffer,
                self.geometry.torus_num_vertices,
            ),
        ]
    }

    fn draw_indirect_geometry<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ind: &IndirectDrawSources<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        tracker.reset_model_buffers();
        tracker.set_pipeline(
            pass,
            ActivePipeline::RenderIndirect,
            &self.pipelines.render_pipeline_indirect,
        );
        tracker.bind_light_probe(pass, 0, &self.uniforms.light_bind_group);
        tracker.bind_material(pass, 0, self.material_cache.default_bind_group());

        let stride_prim = std::mem::size_of::<crate::render::gpu_scene::DrawIndirectCmd>() as u64;
        for (prim_idx, (vb, num_verts)) in self.primitive_vertex_meshes().into_iter().enumerate() {
            let count = ind.prim_counts[prim_idx];
            if count == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, vb.slice(..));
            let offset = indirect_cmd_byte_offset(0, 6, prim_idx as u32, stride_prim);
            pass.draw_indirect(ind.prim_indirect_buffer, offset);
            let reported_count = ind
                .readback
                .map_or(count, |rb| rb.prim_survived_counts[prim_idx].min(count));
            record_draw_stats(
                stats,
                reported_count,
                u64::from(num_verts) / 3,
                u64::from(num_verts),
            );
        }

        let model_routes = ind.model_handles.len() as u32;
        let stride_model =
            std::mem::size_of::<crate::render::gpu_scene::DrawIndexedIndirectCmd>() as u64;
        for (model_idx, &handle) in ind.model_handles.iter().enumerate() {
            let count = ind.model_counts.get(model_idx).copied().unwrap_or(0);
            if count == 0 {
                continue;
            }
            let Some(model) = ctx.asset_manager.models.get(handle) else {
                continue;
            };
            if model.num_indices == 0 {
                continue;
            }
            tracker.bind_model_buffers(pass, handle, model);
            let offset = indirect_cmd_byte_offset(0, model_routes, model_idx as u32, stride_model);
            pass.draw_indexed_indirect(ind.model_indirect_buffer, offset);
            let reported_count = ind.readback.map_or(count, |rb| {
                rb.model_survived_counts
                    .get(model_idx)
                    .copied()
                    .unwrap_or(count)
                    .min(count)
            });
            record_draw_stats(
                stats,
                reported_count,
                u64::from(model.num_indices) / 3,
                model.raw_vertices.len() as u64,
            );
        }
    }

    /// Draws all primitive geometry batches (triangles, cubes, spheres, cylinders, capsules, toruses).
    fn draw_all_primitives<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        tracker.reset_model_buffers();
        let primitives = [
            (
                ctx.triangle_instances,
                ctx.tri_start,
                &self.geometry.vertex_buffer,
                self.geometry.triangle_num_vertices,
            ),
            (
                ctx.cube_instances,
                ctx.cube_start,
                &self.geometry.cube_vertex_buffer,
                36,
            ),
            (
                ctx.sphere_instances,
                ctx.sphere_start,
                &self.geometry.sphere_vertex_buffer,
                self.geometry.sphere_num_vertices,
            ),
            (
                ctx.cylinder_instances,
                ctx.cylinder_start,
                &self.geometry.cylinder_vertex_buffer,
                self.geometry.cylinder_num_vertices,
            ),
            (
                ctx.capsule_instances,
                ctx.capsule_start,
                &self.geometry.capsule_vertex_buffer,
                self.geometry.capsule_num_vertices,
            ),
            (
                ctx.torus_instances,
                ctx.torus_start,
                &self.geometry.torus_vertex_buffer,
                self.geometry.torus_num_vertices,
            ),
        ];

        for (instances, buf_start, v_buf, num_verts) in primitives {
            if instances.is_empty() {
                continue;
            }
            pass.set_vertex_buffer(0, v_buf.slice(..));
            let mut cur = 0;
            while cur < instances.len() {
                let start = cur;
                let spec = PrimitiveBatchSpec::from_item(&instances[cur], ctx.material_overrides);
                while cur < instances.len()
                    && spec.same_draw_batch(&instances[cur], ctx.material_overrides, true)
                {
                    cur += 1;
                }
                let count = (cur - start) as u32;

                self.bind_forward_model_pipeline(
                    pass,
                    tracker,
                    false,
                    spec.is_mirrored,
                    spec.double_sided,
                );

                tracker.bind_light_probe(
                    pass,
                    spec.probe_id,
                    self.probe_cache.bind_group_for_probe_id(
                        spec.probe_id,
                        ctx.reflection_probes,
                        &self.uniforms.light_bind_group,
                    ),
                );
                self.bind_surface_material(
                    pass,
                    tracker,
                    ctx,
                    SurfaceMaterialQuery {
                        model: None,
                        submesh: None,
                        override_tex: spec.override_tex,
                        material_id: spec.material_id,
                    },
                );

                self.geometry.bind_instance_streams(pass, buf_start + start);
                pass.draw(0..num_verts, 0..count);

                record_draw_stats(stats, count, num_verts as u64 / 3, num_verts as u64);
            }
        }
    }

    /// Renders 3D model submeshes for a specific alpha mode (Opaque or Mask) across all active batches.
    fn draw_model_batches<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        config: ModelBatchPassConfig<'a>,
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
        stats: &mut FrameRenderStats,
    ) {
        for batch in config.batches {
            if batch.instance_count == 0 {
                continue;
            }
            let Some(model) = ctx.asset_manager.models.get(batch.handle) else {
                continue;
            };
            let has_matching_submesh = if model.submeshes.is_empty() {
                !config.is_cutout
            } else {
                model
                    .submeshes
                    .iter()
                    .any(|s| s.alpha_mode == config.target_mode)
            };
            if !has_matching_submesh {
                continue;
            }

            tracker.bind_model_buffers(pass, batch.handle, model);

            let instances = &ctx.model_instances
                [batch.instance_start..batch.instance_start + batch.instance_count];
            let mut cur = 0;
            while cur < instances.len() {
                let start = cur;
                let override_tex = instances[cur].texture;
                let mat_id = instances[cur].material_id;
                let probe_id = instances[cur].probe_id;
                let mirrored = instances[cur].is_mirrored;
                while cur < instances.len()
                    && instances[cur].texture == override_tex
                    && instances[cur].material_id == mat_id
                    && instances[cur].probe_id == probe_id
                    && instances[cur].is_mirrored == mirrored
                {
                    cur += 1;
                }
                let count = (cur - start) as u32;

                tracker.bind_light_probe(
                    pass,
                    probe_id,
                    self.probe_cache.bind_group_for_probe_id(
                        probe_id,
                        ctx.reflection_probes,
                        &self.uniforms.light_bind_group,
                    ),
                );
                self.geometry
                    .bind_instance_streams(pass, batch.buffer_offset + start);
                let mat_double_sided = is_override_double_sided(ctx.material_overrides, mat_id);

                if model.submeshes.is_empty() {
                    self.bind_forward_model_pipeline(
                        pass,
                        tracker,
                        config.is_cutout,
                        mirrored,
                        mat_double_sided,
                    );
                    self.bind_surface_material(
                        pass,
                        tracker,
                        ctx,
                        SurfaceMaterialQuery {
                            model: Some(model),
                            submesh: None,
                            override_tex,
                            material_id: mat_id,
                        },
                    );
                    pass.draw_indexed(0..model.num_indices, 0, 0..count);

                    record_draw_stats(
                        stats,
                        count,
                        model.num_indices as u64 / 3,
                        model.raw_vertices.len() as u64,
                    );
                } else {
                    for submesh in &model.submeshes {
                        if submesh.alpha_mode != config.target_mode {
                            continue;
                        }
                        self.bind_forward_model_pipeline(
                            pass,
                            tracker,
                            config.is_cutout,
                            mirrored,
                            submesh.double_sided || mat_double_sided,
                        );
                        self.bind_surface_material(
                            pass,
                            tracker,
                            ctx,
                            SurfaceMaterialQuery {
                                model: Some(model),
                                submesh: Some(submesh),
                                override_tex,
                                material_id: mat_id,
                            },
                        );
                        pass.draw_indexed(
                            submesh.start_index..(submesh.start_index + submesh.index_count),
                            0,
                            0..count,
                        );

                        record_draw_stats(
                            stats,
                            count,
                            submesh.index_count as u64 / 3,
                            model.raw_vertices.len() as u64,
                        );
                    }
                }
            }
        }
    }

    /// Renders transparent 3D model submeshes in back-to-front sorted depth order.
    fn draw_transparent_submeshes<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draws: &'a [TransparentSubmeshDraw],
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
        stats: &mut FrameRenderStats,
    ) {
        tracker.set_pipeline(
            pass,
            ActivePipeline::Transparent,
            &self.pipelines.transparent_pipeline,
        );

        for draw in draws {
            let Some(model) = ctx.asset_manager.models.get(draw.handle) else {
                continue;
            };
            tracker.bind_model_buffers(pass, draw.handle, model);

            if draw.submesh_index >= model.submeshes.len() {
                continue;
            }
            let submesh = &model.submeshes[draw.submesh_index];
            tracker.bind_light_probe(
                pass,
                draw.probe_id,
                self.probe_cache.bind_group_for_probe_id(
                    draw.probe_id,
                    ctx.reflection_probes,
                    &self.uniforms.light_bind_group,
                ),
            );
            self.bind_surface_material(
                pass,
                tracker,
                ctx,
                SurfaceMaterialQuery {
                    model: Some(model),
                    submesh: Some(submesh),
                    override_tex: draw.override_tex,
                    material_id: draw.material_id,
                },
            );

            self.geometry
                .bind_instance_streams(pass, draw.buffer_offset + draw.instance_index);
            pass.draw_indexed(
                submesh.start_index..(submesh.start_index + submesh.index_count),
                0,
                0..1,
            );

            record_draw_stats(
                stats,
                1,
                submesh.index_count as u64 / 3,
                model.raw_vertices.len() as u64,
            );
        }
    }

    /// Renders billboard quad sprites sorted back-to-front.
    fn draw_sprites<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        tracker.reset_model_buffers();
        tracker.set_pipeline(
            pass,
            ActivePipeline::Sprite,
            &self.pipelines.sprite_pipeline,
        );
        pass.set_bind_group(2, &self.uniforms.light_bind_group, &[]);
        pass.set_vertex_buffer(0, self.geometry.quad_vertex_buffer.slice(..));

        let mut cur = 0;
        while cur < ctx.transparent_objs.len() {
            let start = cur;
            let tid = ctx.transparent_objs[cur].1;
            while cur < ctx.transparent_objs.len() && ctx.transparent_objs[cur].1 == tid {
                cur += 1;
            }
            let count = (cur - start) as u32;
            if let Some(t) = ctx.asset_manager.textures.get(tid) {
                pass.set_bind_group(1, &t.bind_group, &[]);
                let offset_bytes = ((ctx.sprite_start + start) * INSTANCE_SIZE) as u64;
                pass.set_vertex_buffer(1, self.geometry.instance_buffer.slice(offset_bytes..));
                pass.draw(0..6, 0..count);

                record_draw_stats(stats, count, 2, 4);
            }
        }
    }

    /// Renders wireframe outlines for primitive geometries and models.
    fn draw_wireframe_pass<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        let Some(ref wireframe_pipeline) = self.pipelines.wireframe_pipeline else {
            return;
        };
        tracker.reset_model_buffers();
        tracker.set_pipeline(pass, ActivePipeline::Wireframe, wireframe_pipeline);
        tracker.bind_material(pass, 0, self.material_cache.default_bind_group());

        let primitives = [
            (
                ctx.triangle_instances.len(),
                ctx.tri_start,
                &self.geometry.vertex_buffer,
                self.geometry.triangle_num_vertices,
            ),
            (
                ctx.cube_instances.len(),
                ctx.cube_start,
                &self.geometry.cube_vertex_buffer,
                36,
            ),
            (
                ctx.sphere_instances.len(),
                ctx.sphere_start,
                &self.geometry.sphere_vertex_buffer,
                self.geometry.sphere_num_vertices,
            ),
            (
                ctx.cylinder_instances.len(),
                ctx.cylinder_start,
                &self.geometry.cylinder_vertex_buffer,
                self.geometry.cylinder_num_vertices,
            ),
            (
                ctx.capsule_instances.len(),
                ctx.capsule_start,
                &self.geometry.capsule_vertex_buffer,
                self.geometry.capsule_num_vertices,
            ),
            (
                ctx.torus_instances.len(),
                ctx.torus_start,
                &self.geometry.torus_vertex_buffer,
                self.geometry.torus_num_vertices,
            ),
        ];

        for (count, start, v_buf, num_verts) in primitives {
            if count > 0 {
                pass.set_vertex_buffer(0, v_buf.slice(..));
                self.geometry.bind_instance_streams(pass, start);
                pass.draw(0..num_verts, 0..count as u32);
                record_draw_stats(stats, count as u32, num_verts as u64 / 3, num_verts as u64);
            }
        }

        for batch in ctx.model_batches {
            let count = batch.instance_count as u32;
            if count > 0
                && let Some(model) = ctx.asset_manager.models.get(batch.handle)
            {
                tracker.bind_model_buffers(pass, batch.handle, model);
                self.geometry
                    .bind_instance_streams(pass, batch.buffer_offset);
                pass.draw_indexed(0..model.num_indices, 0, 0..count);
                record_draw_stats(
                    stats,
                    count,
                    model.num_indices as u64 / 3,
                    model.raw_vertices.len() as u64,
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "forward_tests.rs"]
mod tests;
