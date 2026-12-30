// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Color-pass preparation, bind-group caching, linear AABB sort-key calculation, and draw
//! recording for [`ae_plugin_api::LineRenderer`] ribbons.
//!
//! `Opaque` and `Cutout` draws emit into [`LineColorPrepScratch::opaque_draws`] using
//! [`LineDepthMode::Disabled`] so they write depth cleanly inside the main forward pass.
//! `Alpha`, `Premultiplied`, and `Additive` draws emit into
//! [`LineColorPrepScratch::transparent_draws`] sorted by world-space AABB center linear camera
//! distance plus `sorting_fudge`, executing inside the read-only-depth transparent pass with
//! zero `COPY_SRC` depth copies.

use super::bindings::{
    Group1CutoutBgKey, LineDrawBindGroupDesc, LineMaterialTextures, LineShadowCutoutBindGroupDesc,
    create_line_draw_bind_group, resolve_line_albedo_handle, resolve_line_pbr_material_uniform,
    texture_revision, upsert_cached_uniform, upsert_group1_cutout_bg, upsert_group1_uniform_bg,
};
use super::mesh_cache::{LineMeshCache, LinePrepareDesc, LineViewId};
use super::pipeline_cache::LinePipelineCache;
use super::shadow_prep::{ExtractedLineItem, should_render_in_color_pass};
use super::uniforms::{LineDepthMode, LineDrawUniform, LinePipelineKey, LineSamplerMode};
use crate::asset::{AssetHandle, AssetStorage, ShaderAsset};
use crate::render::resources::PbrFallbackTextures;
use crate::render::types::TextureAsset;
use ae_camera::{Camera, ProjectionMode};
use ae_line::{LineProjection, LineViewParams, transform_aabb};
use ae_pbr::PbrMaterialUniform;
use ae_plugin_api::LineLightingMode;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Identifies the active scene depth target texture layout so cached `@group(3)` bind groups
/// referencing a resized, re-sampled, or rebuilt prepass `TextureView` are invalidated safely.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LineDepthTargetKey {
    /// Scene target width in physical pixels.
    pub width: u32,
    /// Scene target height in physical pixels.
    pub height: u32,
    /// Active MSAA sample count for the forward target (`1`, `2`, `4`, ...).
    pub msaa_samples: u32,
    /// True when transparent lines sample a resolved `1x` prepass depth texture instead of the
    /// forward pass's own depth attachment.
    pub has_resolved_1x_depth: bool,
    /// Prepass generation counter (`0` when sampling the forward depth attachment directly).
    pub prepass_generation: u64,
}

/// Complete cache key for a color-pass `@group(3)` line bind group.
///
/// Includes texture revisions for all 5 material texture slots so replacing or hot-reloading
/// any texture updates the bind group on the very next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineDrawBindGroupKey {
    /// Owning entity ID bits.
    pub entity_id: u64,
    /// Camera view identifier isolating per-view uniform buffers when multi-view passes run.
    pub view_id: LineViewId,
    /// Selected depth binding variant (`Disabled`, `SingleSample`, or `Multisampled`).
    pub depth_mode: LineDepthMode,
    /// Selected U/V sampler wrap policy for `uv0`.
    pub sampler_mode: LineSamplerMode,
    /// Selected U/V sampler wrap policy for `uv1`.
    pub uv1_sampler_mode: LineSamplerMode,
    /// `(handle, revision)` pairs for `[albedo, normal, metallic_roughness, emissive, ao, uv1]`.
    pub texture_revs: [(Option<AssetHandle>, u64); 6],
}

/// Prepared draw record for one ribbon rendered inside either the opaque/cutout forward pass
/// or the unified read-only-depth transparent pass.
#[derive(Debug, Clone, Copy)]
pub struct LineColorDraw {
    /// Owning entity ID used to resolve GPU buffers in [`LineMeshCache`].
    pub entity_id: u64,
    /// Camera view identifier isolating dynamic `View`-aligned buffers.
    pub view_id: LineViewId,
    /// Compiled pipeline key matching pass depth semantics and MSAA sample count.
    pub pipeline_key: LinePipelineKey,
    /// Optional validated custom shader handle and source hash returned by pipeline preparation.
    pub custom_shader_key: Option<(AssetHandle, u64)>,
    /// True when vertex stream `1` (`LineLightingVertex`) must be bound for `Lit` shading.
    pub is_lit: bool,
    /// True when this draw uses alpha-tested `Cutout` discard semantics.
    pub is_cutout: bool,
    /// Linear Euclidean distance from the camera eye to the ribbon's world-space AABB center.
    pub linear_distance: f32,
    /// Unified transparent sort key (`linear_distance + sorting_fudge`).
    pub sort_key: f32,
    /// Lookup key for the pre-built `@group(3)` bind group inside [`LineColorPrepScratch`].
    pub bg_key: LineDrawBindGroupKey,
    /// Lookup key for the pre-built `@group(1)` Z-prepass bind group (`Some` for opaque/cutout).
    pub prepass_bg_key: Option<Group1CutoutBgKey>,
}

/// Converts an engine [`Camera`] and viewport pixel height into [`LineViewParams`].
///
/// Handles both perspective (`fovy` degrees -> radians) and orthographic (`ortho_scale` vertical
/// span) projections while sanitizing degenerate heights or angles.
#[must_use]
pub fn line_view_params_from_camera(camera: &Camera, viewport_height_px: u32) -> LineViewParams {
    let fwd = camera.get_forward();
    let up = camera.get_up();
    let projection = match camera.mode {
        ProjectionMode::Perspective => LineProjection::Perspective {
            fov_y_rad: camera.fovy.to_radians().clamp(0.05, 3.0),
        },
        ProjectionMode::Orthographic => LineProjection::Orthographic {
            ortho_height: if camera.ortho_scale.is_finite() && camera.ortho_scale > 0.0 {
                camera.ortho_scale
            } else {
                10.0
            },
        },
    };
    LineViewParams {
        camera_pos: Vec3::new(camera.position.x, camera.position.y, camera.position.z),
        camera_forward: Vec3::new(fwd.x, fwd.y, fwd.z).normalize_or(Vec3::NEG_Z),
        camera_up: Vec3::new(up.x, up.y, up.z).normalize_or(Vec3::Y),
        viewport_height_px: viewport_height_px.max(1) as f32,
        projection,
        directional_billboard: false,
    }
}

/// Computes `(linear_distance, sort_key)` from a ribbon's world-space AABB center, camera eye
/// position, and `sorting_fudge`.
///
/// Using the AABB center ensures `LineSpace::World` ribbons whose entity `Transform` remains at
/// `(0, 0, 0)` sort accurately relative to distant sprites and transparent models.
#[inline]
#[must_use]
pub fn resolve_line_draw_sort_key(
    aabb_center: Vec3,
    camera_pos: Vec3,
    sorting_fudge: f32,
) -> (f32, f32) {
    let raw_dist = if aabb_center.is_finite() && camera_pos.is_finite() {
        (aabb_center - camera_pos).length()
    } else {
        0.0
    };
    let linear_distance = if raw_dist.is_finite() { raw_dist } else { 0.0 };
    let fudge = if sorting_fudge.is_finite() {
        sorting_fudge
    } else {
        0.0
    };
    (linear_distance, linear_distance + fudge)
}

/// Reusable scratch lists and `@group(3)` uniform/bind-group caches for ribbon color passes.
///
/// Separates depth-free opaque/cutout bind groups from depth-sampling transparent bind groups so
/// scene resizes or MSAA changes only invalidate transparent entries referencing scene depth.
#[derive(Default)]
pub struct LineColorPrepScratch {
    /// Prepared `Opaque` and `Cutout` draws rendered in the writable-depth main forward pass.
    pub opaque_draws: Vec<LineColorDraw>,
    /// Prepared `Alpha`, `Premultiplied`, and `Additive` draws rendered in the transparent pass.
    pub transparent_draws: Vec<LineColorDraw>,
    line_uniform_buffers: HashMap<(u64, LineViewId), (wgpu::Buffer, LineDrawUniform, u64)>,
    material_uniform_buffers: HashMap<u64, (wgpu::Buffer, PbrMaterialUniform, u64)>,
    opaque_bind_groups: HashMap<LineDrawBindGroupKey, (wgpu::BindGroup, u64)>,
    transparent_bind_groups: HashMap<LineDrawBindGroupKey, (wgpu::BindGroup, u64)>,
    prepass_uniform_bgs: HashMap<u64, (wgpu::BindGroup, u64)>,
    prepass_cutout_bgs: HashMap<Group1CutoutBgKey, (wgpu::BindGroup, u64)>,
    last_depth_key: Option<LineDepthTargetKey>,
    frame_index: u64,
}

impl LineColorPrepScratch {
    /// Advances the internal frame stamp and clears per-frame draw lists while retaining capacity.
    pub fn clear_draws(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
        self.opaque_draws.clear();
        self.transparent_draws.clear();
    }

    /// Invalidates cached transparent `@group(3)` bind groups whenever the bound depth target
    /// identity changes (`resize`, `msaa_samples`, or Z-prepass toggle/rebuild).
    pub fn sync_depth_target(&mut self, key: LineDepthTargetKey) {
        if self.last_depth_key != Some(key) {
            self.transparent_bind_groups.clear();
            self.last_depth_key = Some(key);
        }
    }

    /// Returns `true` when at least one `Opaque` or `Cutout` line draw is queued for Pass 1.
    #[inline]
    #[must_use]
    pub fn has_opaque(&self) -> bool {
        !self.opaque_draws.is_empty()
    }

    /// Returns `true` when at least one transparent line draw is queued for Pass 2.
    #[inline]
    #[must_use]
    pub fn has_transparent(&self) -> bool {
        !self.transparent_draws.is_empty()
    }

    /// Evicts uniform buffers and bind groups unused for more than `max_idle_frames`.
    pub fn prune_stale(&mut self, max_idle_frames: u64) {
        let now = self.frame_index;
        self.line_uniform_buffers
            .retain(|_, (_, _, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.material_uniform_buffers
            .retain(|_, (_, _, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.opaque_bind_groups
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.transparent_bind_groups
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.prepass_uniform_bgs
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.prepass_cutout_bgs
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
    }

    #[inline]
    fn get_bind_group(
        &self,
        is_transparent: bool,
        key: &LineDrawBindGroupKey,
    ) -> Option<&wgpu::BindGroup> {
        let map = if is_transparent {
            &self.transparent_bind_groups
        } else {
            &self.opaque_bind_groups
        };
        map.get(key).map(|(bg, _)| bg)
    }

    /// Returns cache entry counts `(line_uniforms, mat_uniforms, opaque_bgs, transparent_bgs)`.
    #[cfg(test)]
    #[must_use]
    pub fn cache_counts(&self) -> (usize, usize, usize, usize) {
        (
            self.line_uniform_buffers.len(),
            self.material_uniform_buffers.len(),
            self.opaque_bind_groups.len(),
            self.transparent_bind_groups.len(),
        )
    }
}

/// Bundled GPU resources and camera state passed into [`prepare_line_color_draws`].
pub struct LineColorPrepContext<'a> {
    /// Target GPU device used on cache misses.
    pub device: &'a wgpu::Device,
    /// GPU queue used for uniform & vertex uploads.
    pub queue: &'a wgpu::Queue,
    /// Persistent ribbon mesh cache shared with shadow preparation.
    pub mesh_cache: &'a mut LineMeshCache,
    /// Compiled ribbon pipeline bank.
    pub pipelines: &'a mut LinePipelineCache,
    /// Resident shader assets (`custom_shader` validation & binding).
    pub shaders: &'a AssetStorage<ShaderAsset>,
    /// Resident texture assets for line albedo and lit PBR material channels.
    pub textures: &'a AssetStorage<TextureAsset>,
    /// Shared 1x1 neutral PBR fallback textures.
    pub fallbacks: &'a PbrFallbackTextures,
    /// View identifier isolating dynamic camera buffers.
    pub view_id: LineViewId,
    /// Camera projection & basis vectors derived via [`line_view_params_from_camera`].
    pub view_params: LineViewParams,
    /// Forward HDR color attachment format.
    pub scene_format: wgpu::TextureFormat,
    /// Forward MSAA sample count (`1`, `2`, `4`, ...).
    pub msaa_samples: u32,
    /// Active single-sample prepass depth view when available (`None` binds forward `depth_view`).
    pub prepass_depth_view: Option<&'a wgpu::TextureView>,
    /// Forward pass depth attachment view (bound read-only in Pass 2 when `prepass_depth_view` is `None`).
    pub forward_depth_view: &'a wgpu::TextureView,
    /// Identity tuple invalidating transparent bind groups when depth targets change.
    pub depth_target_key: LineDepthTargetKey,
    /// Accumulated elapsed time in seconds driving GPU UV scroll.
    pub elapsed_time: f32,
}

/// Prepares mesh buffers, compiled pipelines (including `custom_shader`), uniform buffers, and
/// `@group(3)` bind groups for every visible color-pass [`LineRenderer`].
///
/// Splits results cleanly into [`LineColorPrepScratch::opaque_draws`] (`Opaque`/`Cutout`,
/// `LineDepthMode::Disabled`) and [`LineColorPrepScratch::transparent_draws`]
/// (`Alpha`/`Premultiplied`/`Additive`, read-only depth sampling).
pub fn prepare_line_color_draws(
    ctx: &mut LineColorPrepContext<'_>,
    lines: &[ExtractedLineItem],
    scratch: &mut LineColorPrepScratch,
) {
    scratch.clear_draws();
    scratch.sync_depth_target(ctx.depth_target_key);
    if lines.is_empty() {
        return;
    }

    let now = scratch.frame_index;
    let has_resolved_1x = ctx.prepass_depth_view.is_some();
    let transparent_depth_view = ctx.prepass_depth_view.unwrap_or(ctx.forward_depth_view);

    for item in lines {
        if !should_render_in_color_pass(&item.line) {
            continue;
        }
        let pipeline_key = LinePipelineKey::for_color(
            &item.line,
            ctx.scene_format,
            ctx.msaa_samples,
            has_resolved_1x,
        );
        let custom_shader_key = ctx.pipelines.ensure_pipeline(
            ctx.device,
            pipeline_key,
            item.line.custom_shader,
            ctx.shaders,
        );
        let entry = ctx.mesh_cache.prepare_entry(
            ctx.device,
            ctx.queue,
            &LinePrepareDesc {
                entity_id: item.entity_id,
                view_id: ctx.view_id,
                line: &item.line,
                world_matrix: item.world_matrix,
                view: &ctx.view_params,
                force_lighting: false,
            },
        );
        if entry.index_count == 0 {
            continue;
        }
        let (gpu_model, world_aabb) = if entry.is_local_space {
            (
                item.world_matrix,
                transform_aabb(entry.aabb, item.world_matrix),
            )
        } else {
            (Mat4::IDENTITY, entry.aabb)
        };
        let (linear_distance, sort_key) = resolve_line_draw_sort_key(
            world_aabb.center(),
            ctx.view_params.camera_pos,
            item.line.sorting_fudge,
        );

        let mat_ref = item.pbr_material.as_ref();
        let is_lit = matches!(item.line.lighting_mode, LineLightingMode::Lit);
        let prepass_roughness = if is_lit {
            mat_ref.map_or(0.55, |m| m.roughness)
        } else {
            1.0
        };
        let line_uniform =
            LineDrawUniform::from_component(&item.line, ctx.elapsed_time, mat_ref.is_some())
                .with_transform(gpu_model)
                .with_prepass_roughness(prepass_roughness)
                .with_probe_override(item.probe_intensity_override);
        let line_u_buf = upsert_cached_uniform(
            &mut scratch.line_uniform_buffers,
            ctx.device,
            ctx.queue,
            (item.entity_id, ctx.view_id),
            line_uniform,
            now,
            "Line Draw Uniform",
        );
        let mat_uniform = resolve_line_pbr_material_uniform(mat_ref, ctx.textures);
        let mat_u_buf = upsert_cached_uniform(
            &mut scratch.material_uniform_buffers,
            ctx.device,
            ctx.queue,
            item.entity_id,
            mat_uniform,
            now,
            "Line Material Uniform",
        );

        let sampler_mode = LineSamplerMode::from_component(&item.line);
        let uv1_sampler_mode = if item.line.uv1.requires_repeat_u_sampler() {
            LineSamplerMode::RepeatUClampV
        } else {
            LineSamplerMode::ClampUV
        };
        let is_transparent = pipeline_key.render_mode.is_transparent();
        let is_cutout = item.line.render_mode.cutout_threshold().is_some();
        let albedo_handle = resolve_line_albedo_handle(item.line.texture, mat_ref);
        let albedo_rev = texture_revision(ctx.textures, albedo_handle);
        let bg_key = LineDrawBindGroupKey {
            entity_id: item.entity_id,
            view_id: ctx.view_id,
            depth_mode: pipeline_key.depth_mode,
            sampler_mode,
            uv1_sampler_mode,
            texture_revs: [
                albedo_rev,
                texture_revision(ctx.textures, mat_ref.and_then(|m| m.normal_texture)),
                texture_revision(
                    ctx.textures,
                    mat_ref.and_then(|m| m.metallic_roughness_texture),
                ),
                texture_revision(ctx.textures, mat_ref.and_then(|m| m.emissive_texture)),
                texture_revision(ctx.textures, mat_ref.and_then(|m| m.ao_texture)),
                texture_revision(ctx.textures, item.line.uv1.texture),
            ],
        };
        let bg_map = if is_transparent {
            &mut scratch.transparent_bind_groups
        } else {
            &mut scratch.opaque_bind_groups
        };
        match bg_map.entry(bg_key) {
            Entry::Occupied(mut occ) => {
                occ.get_mut().1 = now;
            }
            Entry::Vacant(slot) => {
                let resolved_textures = LineMaterialTextures::resolve(
                    item.line.texture,
                    item.line.uv1.texture,
                    mat_ref,
                    ctx.textures,
                    ctx.fallbacks,
                );
                let depth_opt = is_transparent.then_some(transparent_depth_view);
                let bg = create_line_draw_bind_group(
                    ctx.device,
                    LineDrawBindGroupDesc {
                        layout: ctx.pipelines.layouts.draw_layout(pipeline_key.depth_mode),
                        line_uniform_buffer: line_u_buf,
                        textures: resolved_textures,
                        sampler: ctx.pipelines.samplers.get(sampler_mode),
                        uv1_sampler: ctx.pipelines.samplers.get(uv1_sampler_mode),
                        material_sampler: &ctx.pipelines.samplers.repeat_uv,
                        scene_depth_view: depth_opt,
                        material_uniform_buffer: mat_u_buf,
                    },
                );
                slot.insert((bg, now));
            }
        }

        let prepass_bg_key = if !is_transparent {
            ctx.pipelines.ensure_prepass_pipeline(
                ctx.device,
                is_cutout,
                is_lit,
                pipeline_key.depth_test,
            );
            let uv1_rev = texture_revision(ctx.textures, item.line.uv1.texture);
            let p_key = Group1CutoutBgKey {
                entity_id: item.entity_id,
                texture: albedo_handle,
                texture_rev: albedo_rev.1,
                sampler_mode,
                uv1_texture: item.line.uv1.texture,
                uv1_texture_rev: uv1_rev.1,
                uv1_sampler_mode,
            };
            if is_cutout {
                let albedo_view = albedo_handle
                    .and_then(|h| ctx.textures.get(h))
                    .map_or(&ctx.fallbacks.white_albedo, |t| &t.view);
                let uv1_view = item
                    .line
                    .uv1
                    .texture
                    .and_then(|h| ctx.textures.get(h))
                    .map_or(&ctx.fallbacks.white_albedo, |t| &t.view);
                upsert_group1_cutout_bg(
                    &mut scratch.prepass_cutout_bgs,
                    ctx.device,
                    LineShadowCutoutBindGroupDesc {
                        layout: &ctx.pipelines.layouts.shadow_cutout_bgl,
                        line_uniform_buffer: line_u_buf,
                        albedo_view,
                        sampler: ctx.pipelines.samplers.get(sampler_mode),
                        uv1_view,
                        uv1_sampler: ctx.pipelines.samplers.get(uv1_sampler_mode),
                    },
                    p_key,
                    now,
                );
            } else {
                upsert_group1_uniform_bg(
                    &mut scratch.prepass_uniform_bgs,
                    ctx.device,
                    &ctx.pipelines.layouts.shadow_uniform_bgl,
                    item.entity_id,
                    line_u_buf,
                    now,
                );
            }
            Some(p_key)
        } else {
            None
        };

        let draw = LineColorDraw {
            entity_id: item.entity_id,
            view_id: ctx.view_id,
            pipeline_key,
            custom_shader_key,
            is_lit,
            is_cutout,
            linear_distance,
            sort_key,
            bg_key,
            prepass_bg_key,
        };
        if is_transparent {
            scratch.transparent_draws.push(draw);
        } else {
            scratch.opaque_draws.push(draw);
        }
    }
}

/// Records all `Opaque` and `Cutout` ribbon draws into the `1x` Depth + Normal Z-Prepass.
///
/// Assumes `@group(0)` (`camera_bgl`) is already bound on `pass`. Call after standard opaque and
/// cutout model pre-pass batches because this replaces `@group(1)` and the active pipeline.
pub fn record_opaque_cutout_line_prepass<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    mesh_cache: &'a LineMeshCache,
    pipelines: &'a LinePipelineCache,
    scratch: &'a LineColorPrepScratch,
) {
    for draw in &scratch.opaque_draws {
        let Some(p_key) = draw.prepass_bg_key else {
            continue;
        };
        let Some(entry) = mesh_cache.get_entry(draw.entity_id, draw.view_id) else {
            continue;
        };
        if entry.index_count == 0 || (draw.is_lit && entry.lighting_buffer.is_none()) {
            continue;
        }
        let Some(pipeline) = pipelines.get_prepass_pipeline(
            draw.is_cutout,
            draw.is_lit,
            draw.pipeline_key.depth_test,
        ) else {
            continue;
        };
        let group1_bg = if draw.is_cutout {
            scratch.prepass_cutout_bgs.get(&p_key).map(|(bg, _)| bg)
        } else {
            scratch
                .prepass_uniform_bgs
                .get(&draw.entity_id)
                .map(|(bg, _)| bg)
        };
        let Some(bg) = group1_bg else {
            continue;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, bg, &[]);
        pass.set_vertex_buffer(0, entry.vertex_buffer.slice(..));
        if draw.is_lit
            && let Some(ref l_buf) = entry.lighting_buffer
        {
            pass.set_vertex_buffer(1, l_buf.slice(..));
            if draw.is_cutout {
                pass.set_vertex_buffer(2, entry.uv1_buffer.slice(..));
            }
        } else if draw.is_cutout {
            pass.set_vertex_buffer(1, entry.uv1_buffer.slice(..));
        }
        pass.set_index_buffer(entry.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..entry.index_count, 0, 0..1);
    }
}

/// Records one prepared color-pass ribbon draw onto `pass` and returns `(triangles, vertices)`
/// emitted (or `None` if a buffer, pipeline, or bind group was unavailable).
///
/// Assumes `@group(0)` (camera), `@group(1)` (global light/IBL), and `@group(2)` (shadow map)
/// are already bound by the caller's render pass tracker.
pub fn record_single_line_color_draw<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    mesh_cache: &'a LineMeshCache,
    pipelines: &'a LinePipelineCache,
    scratch: &'a LineColorPrepScratch,
    draw: &LineColorDraw,
) -> Option<(u64, u64)> {
    let entry = mesh_cache.get_entry(draw.entity_id, draw.view_id)?;
    if entry.index_count == 0 {
        return None;
    }
    let pipeline = pipelines.get_for_draw(draw.pipeline_key, draw.custom_shader_key)?;
    let is_transparent = draw.pipeline_key.render_mode.is_transparent();
    let bind_group = scratch.get_bind_group(is_transparent, &draw.bg_key)?;
    if draw.is_lit && entry.lighting_buffer.is_none() {
        return None;
    }

    pass.set_pipeline(pipeline);
    pass.set_bind_group(3, bind_group, &[]);
    pass.set_vertex_buffer(0, entry.vertex_buffer.slice(..));
    if draw.is_lit
        && let Some(ref l_buf) = entry.lighting_buffer
    {
        pass.set_vertex_buffer(1, l_buf.slice(..));
        pass.set_vertex_buffer(2, entry.uv1_buffer.slice(..));
    } else {
        pass.set_vertex_buffer(1, entry.uv1_buffer.slice(..));
    }
    pass.set_index_buffer(entry.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..entry.index_count, 0, 0..1);

    let tris = u64::from(entry.index_count) / 3;
    let verts = u64::from(entry.vertex_count);
    Some((tris, verts))
}
