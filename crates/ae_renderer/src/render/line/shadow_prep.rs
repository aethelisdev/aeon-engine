// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS extraction, view-aligned CSM shadow cascade preparation, and shadow draw recording
//! for [`ae_plugin_api::LineRenderer`] ribbons.

use super::bindings::{
    Group1CutoutBgKey, LineShadowCutoutBindGroupDesc, resolve_line_albedo_handle, texture_revision,
    upsert_cached_uniform, upsert_group1_cutout_bg, upsert_group1_uniform_bg,
};
use super::mesh_cache::{LineMeshCache, LinePrepareDesc, LineViewId};
use super::pipeline_cache::LinePipelineCache;
use super::uniforms::{LineDrawUniform, LinePipelineKey, LineSamplerMode};
use crate::asset::AssetStorage;
use crate::render::resources::PbrFallbackTextures;
use crate::render::types::TextureAsset;
use ae_line::{LineProjection, LineViewParams, can_use_gpu_local_transform_aligned};
use ae_pbr::ShadowCascadePass;
use ae_plugin_api::{Hidden, LineRenderer, PbrMaterial};
use glam::{Mat4, Vec3};
use std::collections::HashMap;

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
    /// Cached un-transformed bounding sphere `(center, base_radius, width_pad)` in `line.space`
    /// so steady-state frustum culling avoids re-scanning control points every frame.
    pub cached_local_bounds: Option<(Vec3, f32, f32)>,
    /// Resolved `Single(guid)` reflection probe intensity override (`-1.0` = global scene probe).
    pub probe_intensity_override: f32,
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

/// Computes an un-transformed conservative bounding sphere `(center, base_radius, width_pad)`
/// in `line.space` (`Local` or `World`).
fn line_space_bounding_sphere(line: &LineRenderer) -> Option<(Vec3, f32, f32)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for p in &line.points {
        let v = Vec3::from_array(*p);
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
        }
    }
    if min.x > max.x || !min.is_finite() || !max.is_finite() {
        return None;
    }
    let center = (min + max) * 0.5;
    let base_radius = (max - center).length();
    let max_curve = line
        .width_curve
        .keys
        .iter()
        .fold(0.0_f32, |acc, k| {
            let v = if k.value.is_finite() {
                k.value.max(0.0)
            } else {
                0.0
            };
            // Cubic Hermite interior overshoot is conservatively bounded by |m| / 4.
            let t_out = if k.out_tangent.is_finite() {
                k.out_tangent.abs() * 0.25
            } else {
                0.0
            };
            let t_in = if k.in_tangent.is_finite() {
                k.in_tangent.abs() * 0.25
            } else {
                0.0
            };
            acc.max(v + t_out.max(t_in))
        })
        .max(1.0);
    let max_profile_radius = match &line.cross_section {
        ae_plugin_api::LineCrossSection::CustomProfile(pts) => {
            pts.iter().fold(1.0_f32, |acc, p| {
                if p[0].is_finite() && p[1].is_finite() {
                    acc.max((p[0] * p[0] + p[1] * p[1]).sqrt())
                } else {
                    acc
                }
            })
        }
        ae_plugin_api::LineCrossSection::Planar
        | ae_plugin_api::LineCrossSection::MultiPlane { .. }
        | ae_plugin_api::LineCrossSection::Tube { .. } => 1.0,
    };
    let max_attr_scale = line.point_attributes.iter().fold(1.0_f32, |acc, a| {
        if a.width_scale.is_finite() {
            acc.max(a.width_scale.max(0.0))
        } else {
            acc
        }
    });
    let width_pad = if line.width_multiplier.is_finite() {
        line.width_multiplier.max(0.0) * max_curve * max_attr_scale * max_profile_radius
    } else {
        0.0
    };
    Some((center, base_radius, width_pad))
}

#[inline]
fn world_sphere_from_bounds(
    space: ae_plugin_api::LineSpace,
    bounds: (Vec3, f32, f32),
    world_matrix: Mat4,
) -> (Vec3, f32) {
    let (center, base_radius, width_pad) = bounds;
    if matches!(space, ae_plugin_api::LineSpace::Local) {
        let wc = world_matrix.transform_point3(center);
        let sx2 = world_matrix.x_axis.truncate().length_squared();
        let sy2 = world_matrix.y_axis.truncate().length_squared();
        let sz2 = world_matrix.z_axis.truncate().length_squared();
        let max_scale = sx2.max(sy2).max(sz2).sqrt();
        // For sheared/non-uniform transforms, use Frobenius norm (>= spectral norm) to avoid
        // premature frustum culling on equal-length sheared axes.
        let radius_scale = if ae_line::has_non_uniform_scale(world_matrix) {
            (sx2 + sy2 + sz2).sqrt()
        } else {
            max_scale
        };
        let pad_scale = radius_scale.max(1.0);
        (
            wc,
            (base_radius * radius_scale + width_pad * pad_scale).max(0.01),
        )
    } else {
        (center, (base_radius + width_pad).max(0.01))
    }
}

/// Computes a conservative world-space bounding sphere `(center, radius)` over `line.points`
/// inflated by `width_multiplier` for cheap pre-clone frustum culling.
#[cfg(test)]
pub(super) fn line_world_bounding_sphere(
    line: &LineRenderer,
    world_matrix: Mat4,
) -> Option<(Vec3, f32)> {
    let bounds = line_space_bounding_sphere(line)?;
    Some(world_sphere_from_bounds(line.space, bounds, world_matrix))
}

#[inline]
fn sync_line_gpu_scalars(dst: &mut LineRenderer, src: &LineRenderer) {
    dst.enabled = src.enabled;
    dst.emissive_intensity = src.emissive_intensity;
    dst.render_mode = src.render_mode;
    dst.lighting_mode = src.lighting_mode;
    dst.shadow_mode = src.shadow_mode;
    dst.shadow_bias = src.shadow_bias;
    dst.receive_shadows = src.receive_shadows;
    dst.material_source = src.material_source;
    dst.custom_shader = src.custom_shader;
    dst.texture = src.texture;
    dst.texture_is_premultiplied = src.texture_is_premultiplied;
    dst.texture_scale = src.texture_scale;
    dst.uv_scroll = src.uv_scroll;
    dst.depth_test = src.depth_test;
    dst.depth_fade_distance = src.depth_fade_distance;
    dst.sorting_fudge = src.sorting_fudge;
    dst.sorting_layer = src.sorting_layer;
    dst.order_in_layer = src.order_in_layer;
    dst.edge_softness_px = src.edge_softness_px;
    dst.mask_interaction = src.mask_interaction;
    dst.reflection_probe_mode = src.reflection_probe_mode;
    dst.uv1 = src.uv1;
}

fn lookup_entity_by_guid(
    world: &ae_ecs::World,
    slot: &mut Option<HashMap<ae_plugin_api::EntityGuid, ae_ecs::Entity>>,
    guid: &ae_plugin_api::EntityGuid,
) -> Option<ae_ecs::Entity> {
    slot.get_or_insert_with(|| {
        world
            .query::<(ae_ecs::Entity, &ae_plugin_api::EntityGuid)>()
            .iter()
            .map(|(e, g)| (*g, e))
            .collect()
    })
    .get(guid)
    .copied()
}

/// Extracts all enabled, non-[`Hidden`] [`LineRenderer`] entities into `out`. When `frustum` is
/// supplied, non-shadow-casting lines outside the camera frustum are skipped prior to cloning.
/// Resolves `material_source` via a lazily constructed single-pass `EntityGuid -> Entity` map
/// so scenes with many lines avoid `O(L * N)` scans.
///
/// Reuses existing `out` slots in place and only clones heap-backed `Vec` fields when
/// `entity_id` or `geometry_revision` changes, keeping steady-state static frames allocation-free.
pub fn extract_lines_from_world_culled(
    world: &ae_ecs::World,
    frustum: Option<&ae_camera::Frustum>,
    out: &mut Vec<ExtractedLineItem>,
) {
    let mut write_idx = 0_usize;
    let mut guid_map: Option<HashMap<ae_plugin_api::EntityGuid, ae_ecs::Entity>> = None;
    for (entity, line, hidden, global_tf, pos, rot, scale, own_pbr) in world
        .query::<(
            ae_ecs::Entity,
            &LineRenderer,
            Option<&Hidden>,
            Option<&ae_plugin_api::GlobalTransform>,
            Option<&ae_plugin_api::Position>,
            Option<&ae_plugin_api::Rotation>,
            Option<&ae_plugin_api::Scale>,
            Option<&PbrMaterial>,
        )>()
        .iter()
    {
        if !line.enabled || line.points.len() < 2 || hidden.is_some() {
            continue;
        }
        let cols: [[f32; 4]; 4] = if let Some(gt) = global_tf {
            gt.0.into()
        } else {
            ae_transform::compose_local_matrix(pos.copied(), rot.copied(), scale.copied()).into()
        };
        let world_matrix = Mat4::from_cols_array_2d(&cols);
        let entity_id = entity.to_bits().get();
        let slot_hit = out.get(write_idx).is_some_and(|s| {
            s.entity_id == entity_id && s.line.geometry_revision == line.geometry_revision
        });
        // Reuse cached un-transformed bounds when `(entity_id, geometry_revision)` matches to
        // avoid re-scanning all control points during steady-state frustum culling.
        let bounds = if slot_hit {
            out[write_idx].cached_local_bounds
        } else {
            line_space_bounding_sphere(line)
        };
        if let Some(f) = frustum
            && !line.shadow_mode.casts_shadows()
            && let Some(b) = bounds
        {
            let (center, radius) = world_sphere_from_bounds(line.space, b, world_matrix);
            if !f.is_sphere_visible(cgmath::Vector3::new(center.x, center.y, center.z), radius) {
                continue;
            }
        }
        let pbr_material = if matches!(line.lighting_mode, ae_plugin_api::LineLightingMode::Lit)
            || line.material_source.is_some()
            || line.texture.is_none()
        {
            line.material_source
                .and_then(|guid| {
                    lookup_entity_by_guid(world, &mut guid_map, &guid)
                        .and_then(|src| world.get_copied::<PbrMaterial>(src).ok())
                })
                .or_else(|| own_pbr.copied())
        } else {
            None
        };
        let probe_intensity_override = match line.reflection_probe_mode {
            ae_plugin_api::LineReflectionProbeMode::Single(guid) => {
                lookup_entity_by_guid(world, &mut guid_map, &guid)
                    .and_then(|src| world.get_copied::<ae_plugin_api::ReflectionProbe>(src).ok())
                    .map_or(-1.0, |probe| {
                        if probe.intensity.is_finite() && probe.intensity >= 0.0 {
                            probe.intensity
                        } else {
                            -1.0
                        }
                    })
            }
            ae_plugin_api::LineReflectionProbeMode::Off
            | ae_plugin_api::LineReflectionProbeMode::BlendProbes => -1.0,
        };
        if let Some(slot) = out.get_mut(write_idx) {
            slot.world_matrix = world_matrix;
            slot.pbr_material = pbr_material;
            slot.cached_local_bounds = bounds;
            slot.probe_intensity_override = probe_intensity_override;
            if !slot_hit {
                slot.entity_id = entity_id;
                slot.line.clone_from(line);
            } else {
                #[cfg(debug_assertions)]
                debug_assert_eq!(
                    slot.line.structural_geometry_hash(),
                    line.structural_geometry_hash(),
                    "LineRenderer entity {entity_id} mutated geometry without bump_revision()"
                );
                sync_line_gpu_scalars(&mut slot.line, line);
            }
        } else {
            out.push(ExtractedLineItem {
                entity_id,
                world_matrix,
                line: line.clone(),
                pbr_material,
                cached_local_bounds: bounds,
                probe_intensity_override,
            });
        }
        write_idx += 1;
    }
    out.truncate(write_idx);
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
    /// Lookup key for the pre-built `@group(1)` cutout bind group (`Some` when `is_cutout`).
    pub cutout_bg_key: Option<Group1CutoutBgKey>,
}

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
    cutout_bind_groups: HashMap<Group1CutoutBgKey, (wgpu::BindGroup, u64)>,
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
            && can_use_gpu_local_transform_aligned(
                item.line.space,
                item.line.alignment,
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

        let albedo_handle =
            resolve_line_albedo_handle(item.line.texture, item.pbr_material.as_ref());
        let cutout_bg_key = if is_cutout {
            let (_, tex_rev) = texture_revision(ctx.textures, albedo_handle);
            let uv1_handle = item.line.uv1.texture;
            let (_, uv1_rev) = texture_revision(ctx.textures, uv1_handle);
            let uv1_sampler_mode = if item.line.uv1.requires_repeat_u_sampler() {
                LineSamplerMode::RepeatUClampV
            } else {
                LineSamplerMode::ClampUV
            };
            let bg_key = Group1CutoutBgKey {
                entity_id: item.entity_id,
                texture: albedo_handle,
                texture_rev: tex_rev,
                sampler_mode,
                uv1_texture: uv1_handle,
                uv1_texture_rev: uv1_rev,
                uv1_sampler_mode,
            };
            let albedo_view = albedo_handle
                .and_then(|h| ctx.textures.get(h))
                .map_or(&ctx.fallbacks.white_albedo, |t| &t.view);
            let uv1_view = uv1_handle
                .and_then(|h| ctx.textures.get(h))
                .map_or(&ctx.fallbacks.white_albedo, |t| &t.view);
            upsert_group1_cutout_bg(
                &mut scratch.cutout_bind_groups,
                ctx.device,
                LineShadowCutoutBindGroupDesc {
                    layout: &ctx.pipelines.layouts.shadow_cutout_bgl,
                    line_uniform_buffer: u_buf,
                    albedo_view,
                    sampler: ctx.pipelines.samplers.get(sampler_mode),
                    uv1_view,
                    uv1_sampler: ctx.pipelines.samplers.get(uv1_sampler_mode),
                },
                bg_key,
                now,
            );
            Some(bg_key)
        } else {
            upsert_group1_uniform_bg(
                &mut scratch.opaque_uniform_bgs,
                ctx.device,
                &ctx.pipelines.layouts.shadow_uniform_bgl,
                item.entity_id,
                u_buf,
                now,
            );
            None
        };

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
                cutout_bg_key,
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
                        cutout_bg_key,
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
        let (group1_bg, aux_uv1) = if draw.is_cutout {
            let bg = draw
                .cutout_bg_key
                .and_then(|k| scratch.cutout_bind_groups.get(&k))
                .map(|(bg, _)| bg);
            (bg, Some(entry.uv1_buffer.slice(..)))
        } else {
            (
                scratch
                    .opaque_uniform_bgs
                    .get(&draw.entity_id)
                    .map(|(bg, _)| bg),
                None,
            )
        };
        cascade_pass.draw_indexed_with_pipeline(
            pipeline,
            entry.vertex_buffer.slice(..),
            aux_uv1,
            entry.index_buffer.slice(..),
            group1_bg,
            entry.index_count,
        );
    }
}
