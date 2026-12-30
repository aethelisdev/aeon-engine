// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read-only-depth transparent rendering pass, unified `Model` / `Sprite` / `Line` submission,
//! and opaque/cutout `LineRenderer` forward pass recording.
//!
//! Splits transparent rendering into a dedicated pass opened with `color: LoadOp::Load` and
//! `depth_ops: None` (implicit read-only depth in `wgpu 30.0.2`), allowing transparent ribbons
//! to sample the active scene depth attachment directly with zero `COPY_SRC` texture copies on
//! both `MSAA=1` and `MSAA=4`.

use super::forward_types::{
    ActivePipeline, ForwardPassContext, RenderDrawKind, RenderPassTracker, SurfaceMaterialQuery,
    TransparentSubmeshDraw, UnifiedTransparentKind, record_draw_stats,
};
use crate::render::engine::Render3DState;
use crate::render::line::{LineColorDraw, record_single_line_color_draw};
use crate::render::types::FrameRenderStats;
use ae_pbr::INSTANCE_SIZE;

/// Color, optional MSAA resolve, and read-only depth views bound by the transparent pass.
pub(crate) struct TransparentPassTargets<'a> {
    pub color_view: &'a wgpu::TextureView,
    pub resolve_target: Option<&'a wgpu::TextureView>,
    pub depth_view: &'a wgpu::TextureView,
}

impl Render3DState {
    /// Draws `Opaque` and `Cutout` `LineRenderer` ribbons inside the writable-depth main forward
    /// pass using [`ae_renderer::render::line::LineDepthMode::Disabled`].
    ///
    /// Restores `@group(1)` and `@group(2)` cleanly through `tracker` whenever preceding draws
    /// used a local reflection probe or different draw category.
    pub(crate) fn draw_opaque_cutout_lines<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        if !self.line_color_scratch.has_opaque() {
            return;
        }
        self.draw_line_slice(pass, &self.line_color_scratch.opaque_draws, tracker, stats);
    }

    /// Executes the dedicated read-only-depth transparent pass:
    /// unified back-to-front `Model` / `Sprite` / `Line` queue followed by non-depth-writing
    /// forward overlays.
    ///
    /// Opening `depth_stencil_attachment` with `depth_ops: None` and `stencil_ops: None` places
    /// the depth attachment in read-only mode in `wgpu 30.0.2`, permitting direct sampling inside
    /// `LineRenderer` fragment shaders without any `COPY_SRC` depth texture copy.
    pub(crate) fn execute_transparent_pass(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        targets: TransparentPassTargets<'_>,
        ctx: &ForwardPassContext<'_>,
        stats: &mut FrameRenderStats,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Transparent Read-Only Depth Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: targets.color_view,
                resolve_target: targets.resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: targets.depth_view,
                depth_ops: None,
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
        tracker.mark_scene_groups_bound();

        let queue_items = ctx.unified_transparent_queue;
        let mut cur = 0;
        while cur < queue_items.len() {
            match queue_items[cur].kind {
                UnifiedTransparentKind::ModelSubmesh(model_idx) => {
                    if let Some(draw) = ctx.transparent_model_draws.get(model_idx as usize) {
                        self.draw_single_transparent_model(
                            &mut pass,
                            draw,
                            &mut tracker,
                            ctx,
                            stats,
                        );
                    }
                    cur += 1;
                }
                UnifiedTransparentKind::Line(line_idx) => {
                    if let Some(draw) = self
                        .line_color_scratch
                        .transparent_draws
                        .get(line_idx as usize)
                    {
                        self.draw_line_slice(
                            &mut pass,
                            core::slice::from_ref(draw),
                            &mut tracker,
                            stats,
                        );
                    }
                    cur += 1;
                }
                UnifiedTransparentKind::Sprite(first_idx) => {
                    // Coalesce contiguous same-texture sprites only when indices are adjacent so
                    // interleaved Model/Line items never reorder around a sprite batch.
                    let start_idx = first_idx as usize;
                    let mut run_len = 1_usize;
                    if let Some(first_sprite) = ctx.transparent_objs.get(start_idx) {
                        let tex_id = first_sprite.1;
                        while let Some(next_item) = queue_items.get(cur + run_len) {
                            if let UnifiedTransparentKind::Sprite(next_idx) = next_item.kind
                                && next_idx as usize == start_idx + run_len
                                && ctx
                                    .transparent_objs
                                    .get(next_idx as usize)
                                    .is_some_and(|s| s.1 == tex_id)
                            {
                                run_len += 1;
                            } else {
                                break;
                            }
                        }
                        self.draw_sprite_run(
                            &mut pass,
                            SpriteRunDesc {
                                texture_id: tex_id,
                                start_idx,
                                count: run_len as u32,
                            },
                            ctx,
                            &mut tracker,
                            stats,
                        );
                    }
                    cur += run_len;
                }
            }
        }

        // Forward overlays (e.g., DebugRenderer) disable depth writes and run cleanly here.
        for ov in ctx.overlays {
            ov.draw_overlay(queue, &mut pass);
        }
        tracker.reset_all();
    }

    fn draw_line_slice<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draws: &[LineColorDraw],
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        tracker.prepare_draw_kind(
            pass,
            RenderDrawKind::Line,
            &self.uniforms.light_bind_group,
            &self.shadow.shadow_bind_group,
        );
        for draw in draws {
            if let Some((tris, verts)) = record_single_line_color_draw(
                pass,
                &self.line_cache,
                &self.line_pipelines,
                &self.line_color_scratch,
                draw,
            ) {
                record_draw_stats(stats, 1, tris, verts);
            }
        }
    }

    fn draw_single_transparent_model<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draw: &TransparentSubmeshDraw,
        tracker: &mut RenderPassTracker,
        ctx: &ForwardPassContext<'a>,
        stats: &mut FrameRenderStats,
    ) {
        let Some(model) = ctx.asset_manager.models.get(draw.handle) else {
            return;
        };
        if draw.submesh_index >= model.submeshes.len() {
            return;
        }
        tracker.prepare_draw_kind(
            pass,
            RenderDrawKind::Model,
            &self.uniforms.light_bind_group,
            &self.shadow.shadow_bind_group,
        );
        tracker.set_pipeline(
            pass,
            ActivePipeline::Transparent,
            &self.pipelines.transparent_pipeline,
        );
        tracker.bind_model_buffers(pass, draw.handle, model);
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

    fn draw_sprite_run<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        run: SpriteRunDesc,
        ctx: &ForwardPassContext<'a>,
        tracker: &mut RenderPassTracker,
        stats: &mut FrameRenderStats,
    ) {
        let Some(tex) = ctx.asset_manager.textures.get(run.texture_id) else {
            return;
        };
        let plan = tracker.prepare_draw_kind(
            pass,
            RenderDrawKind::Sprite,
            &self.uniforms.light_bind_group,
            &self.shadow.shadow_bind_group,
        );
        tracker.set_pipeline(
            pass,
            ActivePipeline::Sprite,
            &self.pipelines.sprite_pipeline,
        );
        if plan.invalidated_material_and_buffers {
            // `sprite_pipeline` expects global light at `@group(2)` and quad mesh on slot 0.
            pass.set_bind_group(2, &self.uniforms.light_bind_group, &[]);
            pass.set_vertex_buffer(0, self.geometry.quad_vertex_buffer.slice(..));
        }
        pass.set_bind_group(1, &tex.bind_group, &[]);
        let offset_bytes = ((ctx.sprite_start + run.start_idx) * INSTANCE_SIZE) as u64;
        pass.set_vertex_buffer(1, self.geometry.instance_buffer.slice(offset_bytes..));
        pass.draw(0..6, 0..run.count);
        record_draw_stats(stats, run.count, 2, 4);
    }
}

/// Contiguous same-texture billboard sprite run inside the unified transparent queue.
struct SpriteRunDesc {
    texture_id: crate::asset::AssetHandle,
    start_idx: usize,
    count: u32,
}

#[cfg(test)]
#[path = "forward_transparent_tests.rs"]
mod tests;
