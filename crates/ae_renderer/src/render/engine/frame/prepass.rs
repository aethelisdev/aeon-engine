// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single-sample (`1x`) Depth + Octahedral Normal/Roughness pre-pass for GTAO and Hi-Z SSR.
//!
//! Renders strictly `AlphaMode::Opaque` primitives/models and alpha-tested `AlphaMode::Mask`
//! cutouts. Excludes `AlphaMode::Blend`, sprites, sky, grid, and overlays so background surfaces
//! retain clean occlusion and never produce self-reflecting transparency artifacts.

use super::forward_types::{
    ActivePipeline, ForwardPassContext, IndirectDrawSources, PreparedModelBatch,
    PrimitiveBatchSpec, RenderPassTracker, SurfaceMaterialQuery, indirect_cmd_byte_offset,
    is_override_double_sided,
};
use crate::render::engine::Render3DState;
use ae_mesh::SubmeshAlphaMode;

impl Render3DState {
    fn draw_prepass_primitives<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
    ) {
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
                    && spec.same_draw_batch(&instances[cur], ctx.material_overrides, false)
                {
                    cur += 1;
                }
                let count = (cur - start) as u32;

                self.bind_prepass_model_pipeline(
                    pass,
                    tracker,
                    false,
                    spec.is_mirrored,
                    spec.double_sided,
                );
                self.bind_surface_material_at(
                    pass,
                    tracker,
                    ctx,
                    1,
                    SurfaceMaterialQuery {
                        model: None,
                        submesh: None,
                        override_tex: spec.override_tex,
                        material_id: spec.material_id,
                    },
                );
                self.geometry.bind_instance_streams(pass, buf_start + start);
                pass.draw(0..num_verts, 0..count);
            }
        }
    }

    fn bind_prepass_model_pipeline<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tracker: &mut RenderPassTracker,
        is_cutout: bool,
        mirrored: bool,
        double_sided: bool,
    ) {
        let (kind, pipeline) = match (is_cutout, double_sided, mirrored) {
            (true, true, _) => (
                ActivePipeline::PrepassCutoutDoubleSided,
                &self.pipelines.prepass.cutout_double_sided,
            ),
            (true, false, true) => (
                ActivePipeline::PrepassCutoutCw,
                &self.pipelines.prepass.cutout_cw,
            ),
            (true, false, false) => (
                ActivePipeline::PrepassCutoutCcw,
                &self.pipelines.prepass.cutout_ccw,
            ),
            (false, true, _) => (
                ActivePipeline::PrepassOpaqueDoubleSided,
                &self.pipelines.prepass.opaque_double_sided,
            ),
            (false, false, true) => (
                ActivePipeline::PrepassOpaqueCw,
                &self.pipelines.prepass.opaque_cw,
            ),
            (false, false, false) => (
                ActivePipeline::PrepassOpaqueCcw,
                &self.pipelines.prepass.opaque_ccw,
            ),
        };
        tracker.set_pipeline(pass, kind, pipeline);
    }

    fn draw_prepass_model_batches<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        batches: &'a [PreparedModelBatch],
        target_mode: SubmeshAlphaMode,
        is_cutout: bool,
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
    ) {
        for batch in batches {
            if batch.instance_count == 0 {
                continue;
            }
            let Some(model) = ctx.asset_manager.models.get(batch.handle) else {
                continue;
            };
            let has_match = if model.submeshes.is_empty() {
                !is_cutout
            } else {
                model.submeshes.iter().any(|s| s.alpha_mode == target_mode)
            };
            if !has_match {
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
                let mirrored = instances[cur].is_mirrored;
                while cur < instances.len()
                    && instances[cur].texture == override_tex
                    && instances[cur].material_id == mat_id
                    && instances[cur].is_mirrored == mirrored
                {
                    cur += 1;
                }
                let count = (cur - start) as u32;

                self.geometry
                    .bind_instance_streams(pass, batch.buffer_offset + start);
                let mat_double_sided = is_override_double_sided(ctx.material_overrides, mat_id);

                if model.submeshes.is_empty() {
                    self.bind_prepass_model_pipeline(
                        pass,
                        tracker,
                        is_cutout,
                        mirrored,
                        mat_double_sided,
                    );
                    self.bind_surface_material_at(
                        pass,
                        tracker,
                        ctx,
                        1,
                        SurfaceMaterialQuery {
                            model: Some(model),
                            submesh: None,
                            override_tex,
                            material_id: mat_id,
                        },
                    );
                    pass.draw_indexed(0..model.num_indices, 0, 0..count);
                } else {
                    for submesh in &model.submeshes {
                        if submesh.alpha_mode != target_mode {
                            continue;
                        }
                        self.bind_prepass_model_pipeline(
                            pass,
                            tracker,
                            is_cutout,
                            mirrored,
                            submesh.double_sided || mat_double_sided,
                        );
                        self.bind_surface_material_at(
                            pass,
                            tracker,
                            ctx,
                            1,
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
                    }
                }
            }
        }
    }

    /// Executes the single-sample (`1x`) Depth + Normal/Roughness pre-pass strictly for opaque and
    /// alpha-cutout geometry.
    pub(crate) fn execute_depth_normal_prepass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        depth_view: &wgpu::TextureView,
        normal_view: &wgpu::TextureView,
        ctx: &ForwardPassContext<'_>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("1x Depth + Normal Z-Prepass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: normal_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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

        let has_indirect = ctx
            .indirect
            .as_ref()
            .is_some_and(IndirectDrawSources::has_any);
        let has_opaque_lines = self.line_color_scratch.has_opaque();
        if ctx.all_instances_len == 0 && !has_indirect && !has_opaque_lines {
            return;
        }

        pass.set_bind_group(0, &self.uniforms.camera_bind_group, &[]);
        let mut tracker = RenderPassTracker::default();

        if let Some(ind) = ctx.indirect
            && ind.has_any()
        {
            self.draw_prepass_indirect(&mut pass, &ind, ctx, &mut tracker);
        }

        if ctx.all_instances_len > 0 {
            self.draw_prepass_primitives(&mut pass, ctx, &mut tracker);
            self.draw_prepass_model_batches(
                &mut pass,
                ctx.model_batches,
                SubmeshAlphaMode::Opaque,
                false,
                &mut tracker,
                ctx,
            );
            let has_cutout = ctx.model_batches.iter().any(|b| {
                ctx.asset_manager.models.get(b.handle).is_some_and(|m| {
                    m.submeshes
                        .iter()
                        .any(|s| s.alpha_mode == SubmeshAlphaMode::Mask)
                })
            });
            if has_cutout {
                self.draw_prepass_model_batches(
                    &mut pass,
                    ctx.model_batches,
                    SubmeshAlphaMode::Mask,
                    true,
                    &mut tracker,
                    ctx,
                );
            }
        }

        if has_opaque_lines {
            crate::render::line::record_opaque_cutout_line_prepass(
                &mut pass,
                &self.line_cache,
                &self.line_pipelines,
                &self.line_color_scratch,
            );
            tracker.reset_all();
        }
    }

    fn draw_prepass_indirect<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        ind: &IndirectDrawSources<'a>,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
    ) {
        tracker.reset_model_buffers();
        tracker.set_pipeline(
            pass,
            ActivePipeline::PrepassOpaqueCcwIndirect,
            &self.pipelines.prepass.opaque_ccw_indirect,
        );
        tracker.bind_material_at(pass, 1, 0, self.material_cache.default_bind_group());

        let stride_prim = std::mem::size_of::<crate::render::gpu_scene::DrawIndirectCmd>() as u64;
        for (prim_idx, (vb, _)) in self.primitive_vertex_meshes().into_iter().enumerate() {
            if ind.prim_counts[prim_idx] == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, vb.slice(..));
            let offset = indirect_cmd_byte_offset(0, 6, prim_idx as u32, stride_prim);
            pass.draw_indirect(ind.prim_indirect_buffer, offset);
        }

        let model_routes = ind.model_handles.len() as u32;
        let stride_model =
            std::mem::size_of::<crate::render::gpu_scene::DrawIndexedIndirectCmd>() as u64;
        for (model_idx, &handle) in ind.model_handles.iter().enumerate() {
            if ind.model_counts.get(model_idx).copied().unwrap_or(0) == 0 {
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
        }
    }
}
