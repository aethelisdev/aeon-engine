// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS extraction, view-aligned CSM shadow cascade preparation, and shadow draw recording
//! for [`ae_plugin_api::LineRenderer`] ribbons.

use super::bindings::{
    LineShadowCutoutBindGroupDesc, create_line_shadow_cutout_bind_group,
    create_line_shadow_uniform_bind_group, texture_revision, upsert_cached_uniform,
};
use super::mesh_cache::{LineMeshCache, LinePrepareDesc, LineViewId};
use super::pipeline_cache::LinePipelineCache;
use super::uniforms::{LineDrawUniform, LinePipelineKey, LineSamplerMode};
use crate::asset::{AssetHandle, AssetStorage};
use crate::render::resources::PbrFallbackTextures;
use crate::render::types::TextureAsset;
use ae_line::{LineProjection, LineViewParams, can_use_gpu_local_transform};
use ae_pbr::ShadowCascadePass;
use ae_plugin_api::{Hidden, LineRenderer, PbrMaterial};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Extracted [`LineRenderer`] entity snapshot collected during scene extraction.
#[derive(Debug, Clone)]
pub struct ExtractedLineItem {
    /// Stable ECS entity identifier bits.
    pub entity_id: u64,
    /// Entity world transform matrix resolved via [`ae_transform::get_world_matrix`].
    pub world_matrix: Mat4,
    /// Component data snapshot (`points`, curves, modes, revision).
    pub line: LineRenderer,
    /// Optional owning entity `PbrMaterial` snapshot (used by lit ribbons).
    pub pbr_material: Option<PbrMaterial>,
}

/// Returns `true` when `line` should execute during color rendering passes.
///
/// Disabled lines and [`ae_plugin_api::LineShadowMode::ShadowsOnly`] lines are excluded from
/// color passes while `ShadowsOnly` continues casting into `ShadowDepth` cascades.
#[inline]
#[must_use]
pub const fn should_render_in_color_pass(line: &LineRenderer) -> bool {
    line.enabled && !line.shadow_mode.is_shadows_only()
}

/// Constructs orthographic directional [`LineViewParams`] oriented perpendicular to the active
/// shadow cascade's light direction so `View`-aligned cables cast full-width shadows.
///
/// `ortho_height` specifies the active cascade's world-space vertical span (`>= 1.0`, falling
/// back to `100.0` when non-finite or non-positive).
#[must_use]
pub fn shadow_view_params_for_cascade(
    light_direction_to_sun: Vec3,
    resolution: u32,
    ortho_height: f32,
) -> LineViewParams {
    let to_sun = light_direction_to_sun.normalize_or(Vec3::Y);
    let forward = -to_sun;
    let fallback_up = if forward.y.abs() > 0.95 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let span = if ortho_height.is_finite() && ortho_height > 0.0 {
        ortho_height.max(1.0)
    } else {
        100.0
    };
    LineViewParams {
        camera_pos: to_sun * (span * 0.5),
        camera_forward: forward,
        camera_up: fallback_up,
        viewport_height_px: resolution.max(1) as f32,
        projection: LineProjection::Orthographic { ortho_height: span },
        directional_billboard: true,
    }
}

/// Computes a conservative world-space bounding sphere `(center, radius)` over `line.points`
/// inflated by `width_multiplier` for cheap pre-clone frustum culling.
fn line_world_bounding_sphere(line: &LineRenderer, world_matrix: Mat4) -> Option<(Vec3, f32)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let is_local = matches!(line.space, ae_plugin_api::LineSpace::Local);
    for p in &line.points {
        let v = Vec3::from_array(*p);
        if !v.is_finite() {
            continue;
        }
        let wp = if is_local {
            world_matrix.transform_point3(v)
        } else {
            v
        };
        if wp.is_finite() {
            min = min.min(wp);
            max = max.max(wp);
        }
    }
    if min.x > max.x || !min.is_finite() || !max.is_finite() {
        return None;
    }
    let center = (min + max) * 0.5;
    let max_curve = line
        .width_curve
        .keys
        .iter()
        .fold(0.0_f32, |acc, k| {
            if k.value.is_finite() {
                acc.max(k.value.max(0.0))
            } else {
                acc
            }
        })
        .max(1.0);
    let max_scale = if is_local {
        world_matrix
            .x_axis
            .truncate()
            .length()
            .max(world_matrix.y_axis.truncate().length())
            .max(world_matrix.z_axis.truncate().length())
            .max(1.0)
    } else {
        1.0
    };
    let pad = if line.width_multiplier.is_finite() {
        line.width_multiplier.max(0.0) * max_curve * max_scale
    } else {
        0.0
    };
    let radius = (max - center).length() + pad;
    Some((center, radius.max(0.01)))
}

/// Extracts all enabled, non-[`Hidden`] [`LineRenderer`] entities from `world` into reusable `out`.
///
/// Resolves world transforms via [`ae_transform::get_world_matrix`] so entities without a cached
/// `GlobalTransform` still honor local `Position` / `Rotation` / `Scale`. When `frustum` is
/// supplied, non-shadow-casting lines outside the camera frustum are skipped prior to cloning.
/// Resolves `material_source` via a lazily constructed single-pass `EntityGuid -> Entity` map
/// so scenes with many lines avoid `O(L * N)` scans.
pub fn extract_lines_from_world_culled(
    world: &ae_ecs::World,
    frustum: Option<&ae_camera::Frustum>,
    out: &mut Vec<ExtractedLineItem>,
) {
    out.clear();
    let mut guid_map: Option<HashMap<ae_plugin_api::EntityGuid, ae_ecs::Entity>> = None;
    for (entity, line) in world.query::<(ae_ecs::Entity, &LineRenderer)>().iter() {
        if !line.enabled || line.points.len() < 2 || world.has::<Hidden>(entity) {
            continue;
        }
        let cols: [[f32; 4]; 4] = ae_transform::get_world_matrix(world, entity).into();
        let world_matrix = Mat4::from_cols_array_2d(&cols);
        // Cull non-shadow-casting lines before cloning `Vec<points>` on off-screen entities.
        if let Some(f) = frustum
            && !line.shadow_mode.casts_shadows()
            && let Some((center, radius)) = line_world_bounding_sphere(line, world_matrix)
            && !f.is_sphere_visible(cgmath::Vector3::new(center.x, center.y, center.z), radius)
        {
            continue;
        }
        let pbr_material = world.get_copied::<PbrMaterial>(entity).ok().or_else(|| {
            let guid = line.material_source?;
            let map = guid_map.get_or_insert_with(|| {
                world
                    .query::<(ae_ecs::Entity, &ae_plugin_api::EntityGuid)>()
                    .iter()
                    .map(|(e, g)| (*g, e))
                    .collect()
            });
            map.get(&guid)
                .and_then(|&src| world.get_copied::<PbrMaterial>(src).ok())
        });
        out.push(ExtractedLineItem {
            entity_id: entity.to_bits().get(),
            world_matrix,
            line: line.clone(),
            pbr_material,
        });
    }
}

/// Extracts all enabled, non-[`Hidden`] [`LineRenderer`] entities without frustum culling.
pub fn extract_lines_from_world(world: &ae_ecs::World, out: &mut Vec<ExtractedLineItem>) {
    extract_lines_from_world_culled(world, None, out);
}

/// Prepared draw record for one shadow-casting ribbon inside a single CSM cascade.
#[derive(Debug, Clone, Copy)]
pub struct LineShadowDraw {
    /// Owning entity ID used to fetch GPU buffers from [`LineMeshCache`].
    pub entity_id: u64,
    /// CSM cascade view identifier (`LineViewId::ShadowCascade(cascade_idx)`).
    pub view_id: LineViewId,
    /// Normalized `ShadowDepth` pipeline key (deduplicated across non-cutout modes).
    pub pipeline_key: LinePipelineKey,
    /// True when the cutout fragment shader and `@group(1)` cutout bind group are required.
    pub is_cutout: bool,
    /// Sampler wrap policy matching `line.requires_repeat_u_sampler()`.
    pub sampler_mode: LineSamplerMode,
    /// Optional line albedo/mask texture handle (`None` uses shared white fallback).
    pub texture: Option<AssetHandle>,
}

type CutoutBgKey = (u64, Option<AssetHandle>, u64, LineSamplerMode);

/// Reusable scratch storage and uniform/bind-group cache for shadow-casting ribbons.
///
/// Tracks `last_used_frame` across cutout uniform buffers and bind groups so despawned entities
/// and replaced textures are reclaimed cleanly via [`Self::prune_stale`].
#[derive(Default)]
pub struct LineShadowPrepScratch {
    /// Per-cascade prepared draw lists (`[cascade_0 ..= cascade_3]`).
    pub cascade_draws: [Vec<LineShadowDraw>; 4],
    shadow_uniform_buffers: HashMap<u64, (wgpu::Buffer, LineDrawUniform, u64)>,
    opaque_uniform_bgs: HashMap<u64, (wgpu::BindGroup, u64)>,
    cutout_bind_groups: HashMap<CutoutBgKey, (wgpu::BindGroup, u64)>,
    frame_index: u64,
}

impl LineShadowPrepScratch {
    /// Advances the internal frame stamp and clears per-cascade draw lists while keeping capacity.
    pub fn clear_draws(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
        for list in &mut self.cascade_draws {
            list.clear();
        }
    }

    /// Returns `true` when any active cascade (`0..cascade_count`) contains at least one line shadow draw.
    #[must_use]
    pub fn has_any_for_cascades(&self, cascade_count: u32) -> bool {
        let count = (cascade_count as usize).min(4);
        self.cascade_draws[..count].iter().any(|l| !l.is_empty())
    }

    /// Evicts cutout shadow uniform buffers and bind groups unused for more than `max_idle_frames`.
    pub fn prune_stale(&mut self, max_idle_frames: u64) {
        let now = self.frame_index;
        self.shadow_uniform_buffers
            .retain(|_, (_, _, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.opaque_uniform_bgs
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
        self.cutout_bind_groups
            .retain(|_, (_, stamp)| now.saturating_sub(*stamp) <= max_idle_frames);
    }

    /// Returns the number of cached shadow uniform buffers and cutout bind groups (test inspection).
    #[cfg(test)]
    #[must_use]
    pub fn cutout_cache_counts(&self) -> (usize, usize) {
        (
            self.shadow_uniform_buffers.len(),
            self.cutout_bind_groups.len(),
        )
    }
}

/// Bundled context for preparing all active CSM cascade line shadow draws.
pub struct LineShadowPrepContext<'a> {
    /// Target GPU device used for buffer/pipeline/bind-group creation on cache miss.
    pub device: &'a wgpu::Device,
    /// GPU queue used for uniform & vertex uploads.
    pub queue: &'a wgpu::Queue,
    /// Persistent ribbon mesh cache storing static and per-cascade dynamic buffers.
    pub mesh_cache: &'a mut LineMeshCache,
    /// Ribbon pipeline cache holding compiled `ShadowDepth` pipelines.
    pub pipelines: &'a mut LinePipelineCache,
    /// Resident shader storage (passed to `LinePipelineCache::get_or_create`).
    pub shaders: &'a AssetStorage<crate::asset::ShaderAsset>,
    /// Resident texture storage for resolving cutout alpha masks.
    pub textures: &'a AssetStorage<TextureAsset>,
    /// Shared 1x1 neutral fallback textures.
    pub fallbacks: &'a PbrFallbackTextures,
    /// Normalized world-space vector pointing toward the directional light source.
    pub light_dir_to_sun: Vec3,
    /// Active directional shadow cascade count (`1..=4`).
    pub cascade_count: u32,
    /// Shadow-map cascade texel resolution.
    pub shadow_resolution: u32,
    /// World-space vertical span per cascade (`ortho_height`), driving `ScreenPixels` shadow widths.
    pub cascade_ortho_heights: [f32; 4],
    /// Frame elapsed time in seconds (for scrolling cutout textures).
    pub elapsed_time: f32,
}

/// Tessellates/reuses buffers and compiles `ShadowDepth` pipelines for every shadow-casting
/// ribbon across all active CSM cascades (`LineViewId::ShadowCascade(0..cascade_count)`).
pub fn prepare_line_shadow_draws(
    ctx: &mut LineShadowPrepContext<'_>,
    lines: &[ExtractedLineItem],
    scratch: &mut LineShadowPrepScratch,
) {
    scratch.clear_draws();
    let cascades = (ctx.cascade_count as usize).min(4);
    if cascades == 0 || lines.is_empty() {
        return;
    }

    let now = scratch.frame_index;
    for item in lines {
        let Some(pipeline_key) = LinePipelineKey::for_shadow(&item.line) else {
            continue;
        };
        let is_cutout = item.line.render_mode.cutout_threshold().is_some();
        let sampler_mode = LineSamplerMode::from_component(&item.line);
        let use_gpu_local = item.line.is_static_cacheable()
            && can_use_gpu_local_transform(
                item.line.space,
                item.world_matrix,
                item.line.scale_width_with_transform,
            );
        let gpu_model = if use_gpu_local {
            item.world_matrix
        } else {
            Mat4::IDENTITY
        };
        let uniform = LineDrawUniform::from_component(&item.line, ctx.elapsed_time, false)
            .with_transform(gpu_model);
        let _ = ctx
            .pipelines
            .get_or_create(ctx.device, pipeline_key, None, ctx.shaders);

        let u_buf = upsert_cached_uniform(
            &mut scratch.shadow_uniform_buffers,
            ctx.device,
            ctx.queue,
            item.entity_id,
            uniform,
            now,
            "Line Shadow Uniform",
        );

        if is_cutout {
            let (_, tex_rev) = texture_revision(ctx.textures, item.line.texture);
            let bg_key = (item.entity_id, item.line.texture, tex_rev, sampler_mode);
            match scratch.cutout_bind_groups.entry(bg_key) {
                Entry::Occupied(mut occ) => {
                    occ.get_mut().1 = now;
                }
                Entry::Vacant(slot) => {
                    let albedo_view = item
                        .line
                        .texture
                        .and_then(|h| ctx.textures.get(h))
                        .map_or(&ctx.fallbacks.white_albedo, |t| &t.view);
                    let bg = create_line_shadow_cutout_bind_group(
                        ctx.device,
                        LineShadowCutoutBindGroupDesc {
                            layout: &ctx.pipelines.layouts.shadow_cutout_bgl,
                            line_uniform_buffer: u_buf,
                            albedo_view,
                            sampler: ctx.pipelines.samplers.get(sampler_mode),
                        },
                    );
                    slot.insert((bg, now));
                }
            }
        } else {
            match scratch.opaque_uniform_bgs.entry(item.entity_id) {
                Entry::Occupied(mut occ) => {
                    occ.get_mut().1 = now;
                }
                Entry::Vacant(slot) => {
                    let bg = create_line_shadow_uniform_bind_group(
                        ctx.device,
                        &ctx.pipelines.layouts.shadow_uniform_bgl,
                        u_buf,
                    );
                    slot.insert((bg, now));
                }
            }
        }

        for cascade_idx in 0..cascades {
            let view_id = LineViewId::ShadowCascade(cascade_idx as u8);
            let cascade_view = shadow_view_params_for_cascade(
                ctx.light_dir_to_sun,
                ctx.shadow_resolution,
                ctx.cascade_ortho_heights[cascade_idx],
            );
            let _ = ctx.mesh_cache.prepare_entry(
                ctx.device,
                ctx.queue,
                &LinePrepareDesc {
                    entity_id: item.entity_id,
                    view_id,
                    line: &item.line,
                    world_matrix: item.world_matrix,
                    view: &cascade_view,
                    force_lighting: false,
                },
            );
            scratch.cascade_draws[cascade_idx].push(LineShadowDraw {
                entity_id: item.entity_id,
                view_id,
                pipeline_key,
                is_cutout,
                sampler_mode,
                texture: item.line.texture,
            });
            // Static lines share one buffer across all cascades; dynamic lines stay isolated per cascade.
            if item.line.is_static_cacheable() {
                for (rem, list) in scratch
                    .cascade_draws
                    .iter_mut()
                    .enumerate()
                    .take(cascades)
                    .skip(cascade_idx + 1)
                {
                    list.push(LineShadowDraw {
                        entity_id: item.entity_id,
                        view_id: LineViewId::ShadowCascade(rem as u8),
                        pipeline_key,
                        is_cutout,
                        sampler_mode,
                        texture: item.line.texture,
                    });
                }
                break;
            }
        }
    }
}

/// Records all prepared line shadow draws for the currently active CSM cascade pass.
///
/// Invoke this after standard primitive/model shadow draws because
/// [`ShadowCascadePass::draw_indexed_with_pipeline`] replaces the active pipeline and `@group(1)`.
pub fn record_line_shadow_draws_for_cascade<'a>(
    cascade_pass: &mut ShadowCascadePass<'a, '_>,
    mesh_cache: &'a LineMeshCache,
    pipelines: &'a LinePipelineCache,
    textures: &AssetStorage<TextureAsset>,
    scratch: &'a LineShadowPrepScratch,
) {
    let idx = cascade_pass.cascade_index().min(3);
    for draw in &scratch.cascade_draws[idx] {
        let Some(entry) = mesh_cache.get_entry(draw.entity_id, draw.view_id) else {
            continue;
        };
        if entry.index_count == 0 {
            continue;
        }
        let Some(pipeline) = pipelines.get_builtin(draw.pipeline_key) else {
            continue;
        };
        let group1_bg = if draw.is_cutout {
            let (_, tex_rev) = texture_revision(textures, draw.texture);
            scratch
                .cutout_bind_groups
                .get(&(draw.entity_id, draw.texture, tex_rev, draw.sampler_mode))
                .map(|(bg, _)| bg)
        } else {
            scratch
                .opaque_uniform_bgs
                .get(&draw.entity_id)
                .map(|(bg, _)| bg)
        };
        cascade_pass.draw_indexed_with_pipeline(
            pipeline,
            entry.vertex_buffer.slice(..),
            entry.index_buffer.slice(..),
            group1_bg,
            entry.index_count,
        );
    }
}
