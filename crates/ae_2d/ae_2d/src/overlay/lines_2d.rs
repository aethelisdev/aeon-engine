// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D [`LineRenderer`] extraction, orthographic view conversion, GPU uniform packing,
//! static tessellation caching, and deterministic painter-ordered interleaving across sprites,
//! skinned meshes, and ribbons.

use ae_2d_core::components::SpriteSortKey;
use ae_2d_render::{
    Line2DBatch, Line2DBatcher, Line2DBlendMode, Line2DDrawDesc, Line2DSamplerMode, Line2DUniform,
    Line2DVertex, Mesh2DBatch, SpriteBatch,
};
use ae_camera::Camera;
use ae_ecs::World;
use ae_line::{
    LineProjection, LineScratchBuffer, LineVertex, LineViewParams, can_use_gpu_local_transform,
    tessellate_line_renderer,
};
use ae_plugin_api::{Hidden, LineAlignment, LineRenderMode, LineRenderer, LineWidthMode};
use ae_renderer::asset::{AssetHandle, AssetStorage};
use ae_renderer::render::TextureAsset;
use ae_transform::get_world_matrix;
use glam::{Mat4, Vec3};
use slotmap::Key;
use std::collections::HashMap;

const _: () = assert!(core::mem::size_of::<LineVertex>() == core::mem::size_of::<Line2DVertex>());
const _: () = assert!(core::mem::align_of::<LineVertex>() == core::mem::align_of::<Line2DVertex>());

/// Discriminant identifying which batcher owns an entry inside the interleaved 2D draw queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interleaved2DKind {
    /// Batch index inside [`ae_2d_render::SpriteBatcher`].
    SpriteBatch(u32),
    /// Batch index inside [`ae_2d_render::Mesh2DBatcher`].
    MeshBatch(u32),
    /// Batch index inside [`ae_2d_render::Line2DBatcher`].
    LineBatch(u32),
}

impl Interleaved2DKind {
    /// Deterministic tie-breaker when sprite, mesh, and line share identical `(layer, order)`.
    #[inline]
    #[must_use]
    pub const fn sub_order(self) -> u8 {
        match self {
            Self::SpriteBatch(_) => 0,
            Self::MeshBatch(_) => 1,
            Self::LineBatch(_) => 2,
        }
    }
}

/// One painter-ordered draw command merging sprites, skinned meshes, and ribbons by layer/order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interleaved2DItem {
    /// Signed `(sorting_layer, order_in_layer)` ascending draw order.
    pub sort_layer_order: (i32, i32),
    /// Deterministic batcher tie-breaker (`0 = sprite`, `1 = mesh`, `2 = line`).
    pub sub_order: u8,
    /// Target batcher and batch index.
    pub kind: Interleaved2DKind,
}

/// Rebuilds `out` with all sprite, mesh, and line batches sorted ascending by
/// `(sorting_layer, order_in_layer, sub_order)` without freeing vector capacity.
pub fn build_interleaved_2d_queue(
    sprite_batches: &[SpriteBatch],
    mesh_batches: &[Mesh2DBatch],
    line_batches: &[Line2DBatch],
    out: &mut Vec<Interleaved2DItem>,
) {
    out.clear();
    for (idx, b) in sprite_batches.iter().enumerate() {
        out.push(Interleaved2DItem {
            sort_layer_order: b.sort_layer_order,
            sub_order: 0,
            kind: Interleaved2DKind::SpriteBatch(idx as u32),
        });
    }
    for (idx, b) in mesh_batches.iter().enumerate() {
        out.push(Interleaved2DItem {
            sort_layer_order: b.sort_layer_order,
            sub_order: 1,
            kind: Interleaved2DKind::MeshBatch(idx as u32),
        });
    }
    for (idx, b) in line_batches.iter().enumerate() {
        out.push(Interleaved2DItem {
            sort_layer_order: b.sort_layer_order,
            sub_order: 2,
            kind: Interleaved2DKind::LineBatch(idx as u32),
        });
    }
    out.sort_by_key(|item| (item.sort_layer_order, item.sub_order));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StaticLine2DKey {
    geometry_revision: u64,
    world_matrix_bits: [u32; 16],
}

struct CachedStaticLine2D {
    key: StaticLine2DKey,
    vertices: Vec<Line2DVertex>,
    indices: Vec<u32>,
    last_frame: u64,
}

/// Reusable CPU tessellation cache skipping rebuilds for static camera-independent 2D ribbons.
///
/// GPU-transformable `LineSpace::Local` ribbons store zeroed `world_matrix_bits` so moving,
/// rotating, or uniformly scaling entities stay at `0` CPU tessellations across frames.
#[derive(Default)]
pub struct Line2DStaticCache {
    entries: HashMap<u64, CachedStaticLine2D>,
    frame_stamp: u64,
    last_hits: u64,
    last_misses: u64,
}

impl Line2DStaticCache {
    /// Grace window in frames before idle static entries are evicted.
    pub const MAX_IDLE_FRAMES: u64 = 120;

    /// Advances the frame stamp and resets per-frame hit/miss counters.
    pub fn begin_frame(&mut self) {
        self.frame_stamp = self.frame_stamp.wrapping_add(1);
        self.last_hits = 0;
        self.last_misses = 0;
    }

    /// Evicts cached static ribbons unused for more than [`Self::MAX_IDLE_FRAMES`].
    pub fn prune_stale(&mut self) {
        let stamp = self.frame_stamp;
        self.entries
            .retain(|_, e| stamp.wrapping_sub(e.last_frame) <= Self::MAX_IDLE_FRAMES);
    }

    /// Number of cached static ribbon entries retained.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no static ribbon entries are currently cached.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Static cache hits recorded during the most recent collection pass.
    #[inline]
    #[must_use]
    pub fn last_hits(&self) -> u64 {
        self.last_hits
    }

    /// Static cache misses (tessellations executed) during the most recent collection pass.
    #[inline]
    #[must_use]
    pub fn last_misses(&self) -> u64 {
        self.last_misses
    }
}

#[inline]
fn mat4_to_bits(m: Mat4) -> [u32; 16] {
    let raw = m.to_cols_array();
    let mut out = [0u32; 16];
    for (dst, src) in out.iter_mut().zip(raw.iter()) {
        *dst = src.to_bits();
    }
    out
}

/// Returns `true` when a 2D ribbon is independent of camera view and viewport pixel scale.
#[inline]
#[must_use]
pub const fn is_static_cacheable_2d(line: &LineRenderer) -> bool {
    !matches!(line.alignment, LineAlignment::View)
        && matches!(line.width_mode, LineWidthMode::World)
        && line.min_screen_width_px <= 0.0
}

#[inline]
fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Maps a component [`LineRenderMode`] onto its 2D depth-less blend mode.
#[inline]
#[must_use]
pub const fn line_2d_blend_mode(mode: LineRenderMode) -> Line2DBlendMode {
    match mode {
        LineRenderMode::Opaque => Line2DBlendMode::Opaque,
        LineRenderMode::Cutout { .. } => Line2DBlendMode::Cutout,
        LineRenderMode::Alpha => Line2DBlendMode::Alpha,
        LineRenderMode::Premultiplied => Line2DBlendMode::Premultiplied,
        LineRenderMode::Additive => Line2DBlendMode::Additive,
    }
}

/// Builds sanitized orthographic [`LineViewParams`] aligned to `camera`'s forward basis.
///
/// Falls back cleanly to `(-Z, +Y)` when `target == position` or coordinates are non-finite.
#[must_use]
pub fn line_2d_view_params(camera: &Camera, viewport_height_px: u32) -> LineViewParams {
    let ortho_height = finite_or(camera.ortho_scale, 10.0).max(0.0001);
    let pos = Vec3::new(camera.position.x, camera.position.y, camera.position.z);
    let tgt = Vec3::new(camera.target.x, camera.target.y, camera.target.z);
    let delta = tgt - pos;
    let forward = if delta.is_finite() && delta.length_squared() > 1e-8 {
        delta.normalize()
    } else {
        Vec3::NEG_Z
    };
    let ref_up = if forward.y.abs() > 0.99 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let right = forward.cross(ref_up).normalize_or(Vec3::X);
    let camera_up = right.cross(forward).normalize_or(Vec3::Y);
    LineViewParams {
        camera_pos: if pos.is_finite() { pos } else { Vec3::ZERO },
        camera_forward: forward,
        camera_up,
        viewport_height_px: viewport_height_px.max(1) as f32,
        projection: LineProjection::Orthographic { ortho_height },
        directional_billboard: true,
    }
}

/// Builds a sanitized [`Line2DUniform`] matching 3D `LineDrawUniform` semantics for 2D shaders.
#[must_use]
pub fn line_2d_uniform_from_component(
    line: &LineRenderer,
    elapsed_time: f32,
    model_matrix: Mat4,
) -> Line2DUniform {
    let cutout = line.render_mode.cutout_threshold();
    let is_opaque_or_cutout = line.render_mode.writes_depth();
    Line2DUniform {
        uv_transform: [
            finite_or(line.texture_scale[0], 1.0),
            finite_or(line.texture_scale[1], 1.0),
            finite_or(line.uv_scroll[0], 0.0),
            finite_or(line.uv_scroll[1], 0.0),
        ],
        render_params: [
            finite_or(elapsed_time, 0.0),
            finite_or(line.edge_softness_px, 1.0).max(0.0),
            finite_or(line.emissive_intensity, 1.0).max(0.0),
            cutout.unwrap_or(0.5),
        ],
        mode_flags: [
            f32::from(u8::from(is_opaque_or_cutout)),
            f32::from(u8::from(cutout.is_some())),
            f32::from(u8::from(line.render_mode.is_premultiplied_mode())),
            f32::from(u8::from(line.texture_is_premultiplied)),
        ],
        model_matrix: if model_matrix.is_finite() {
            model_matrix.to_cols_array_2d()
        } else {
            Mat4::IDENTITY.to_cols_array_2d()
        },
    }
}

/// Returns `true` when `line` participates in 2D color rendering passes.
#[inline]
#[must_use]
pub const fn is_renderable_2d_line(line: &LineRenderer, hidden: bool) -> bool {
    line.enabled && !hidden && !line.shadow_mode.is_shadows_only() && line.points.len() >= 2
}

/// Resolves whether a 2D line should tessellate in local space and apply `world_matrix` on GPU.
#[inline]
#[must_use]
pub fn split_line_2d_transform(line: &LineRenderer, world_matrix: Mat4) -> (Mat4, Mat4) {
    let use_gpu_local = !matches!(line.alignment, LineAlignment::View)
        && can_use_gpu_local_transform(line.space, world_matrix, line.scale_width_with_transform);
    if use_gpu_local {
        (Mat4::IDENTITY, world_matrix)
    } else {
        (world_matrix, Mat4::IDENTITY)
    }
}

pub(super) fn cgmath_to_glam(m: cgmath::Matrix4<f32>) -> Mat4 {
    let cols: [[f32; 4]; 4] = m.into();
    Mat4::from_cols_array_2d(&cols)
}

fn build_line_desc(
    entity_id: u64,
    line: &LineRenderer,
    textures: &AssetStorage<TextureAsset>,
    elapsed_time: f32,
    gpu_model_matrix: Mat4,
) -> Line2DDrawDesc {
    let (texture_id, texture_revision) = line
        .texture
        .and_then(|h: AssetHandle| textures.get(h).map(|t| (h.data().as_ffi(), t.revision)))
        .unwrap_or((0, 0));
    let sampler_mode = if line.requires_repeat_u_sampler() {
        Line2DSamplerMode::RepeatUClampV
    } else {
        Line2DSamplerMode::ClampUV
    };
    Line2DDrawDesc {
        entity_id,
        sort_key: SpriteSortKey::from_layer_order_texture(
            line.sorting_layer,
            line.order_in_layer,
            (texture_id & 0xFFFF_FFFF) as u32,
        ),
        blend_mode: line_2d_blend_mode(line.render_mode),
        sampler_mode,
        texture_id,
        texture_revision,
        uniform: line_2d_uniform_from_component(line, elapsed_time, gpu_model_matrix),
    }
}

/// Extracts and tessellates visible [`LineRenderer`] components using `static_cache` to skip
/// steady-state CPU tessellation on camera-independent ribbons.
pub fn collect_world_lines_2d_cached(
    batcher: &mut Line2DBatcher,
    world: &World,
    textures: &AssetStorage<TextureAsset>,
    view: &LineViewParams,
    elapsed_time: f32,
    scratch: &mut LineScratchBuffer,
    static_cache: &mut Line2DStaticCache,
) -> usize {
    static_cache.begin_frame();
    let stamp = static_cache.frame_stamp;
    let mut submitted = 0usize;

    for (entity, line, hidden_opt) in world
        .query::<(ae_ecs::Entity, &LineRenderer, Option<&Hidden>)>()
        .iter()
    {
        if !is_renderable_2d_line(line, hidden_opt.is_some()) {
            continue;
        }
        let entity_id = entity.to_bits().get();
        let world_matrix = cgmath_to_glam(get_world_matrix(world, entity));
        let (tess_matrix, gpu_model_matrix) = split_line_2d_transform(line, world_matrix);
        let desc = build_line_desc(entity_id, line, textures, elapsed_time, gpu_model_matrix);

        if is_static_cacheable_2d(line) {
            let key = StaticLine2DKey {
                geometry_revision: line.geometry_revision,
                world_matrix_bits: mat4_to_bits(tess_matrix),
            };
            let hit = static_cache
                .entries
                .get(&entity_id)
                .is_some_and(|e| e.key == key);
            if hit {
                if let Some(entry) = static_cache.entries.get_mut(&entity_id) {
                    entry.last_frame = stamp;
                    if !entry.indices.is_empty() && !entry.vertices.is_empty() {
                        batcher.push_line(desc, &entry.vertices, &entry.indices);
                        submitted += 1;
                    }
                }
                static_cache.last_hits += 1;
                continue;
            }

            let stats = tessellate_line_renderer(line, tess_matrix, view, scratch);
            static_cache.last_misses += 1;
            let verts: &[Line2DVertex] = bytemuck::cast_slice(&scratch.vertices);
            let entry =
                static_cache
                    .entries
                    .entry(entity_id)
                    .or_insert_with(|| CachedStaticLine2D {
                        key,
                        vertices: Vec::new(),
                        indices: Vec::new(),
                        last_frame: stamp,
                    });
            entry.key = key;
            entry.last_frame = stamp;
            entry.vertices.clear();
            entry.indices.clear();
            if stats.index_count > 0 && !verts.is_empty() {
                entry.vertices.extend_from_slice(verts);
                entry.indices.extend_from_slice(&scratch.indices);
                batcher.push_line(desc, &entry.vertices, &entry.indices);
                submitted += 1;
            }
            continue;
        }

        let stats = tessellate_line_renderer(line, tess_matrix, view, scratch);
        if stats.index_count == 0 || scratch.vertices.is_empty() {
            continue;
        }
        let verts: &[Line2DVertex] = bytemuck::cast_slice(&scratch.vertices);
        batcher.push_line(desc, verts, &scratch.indices);
        submitted += 1;
    }

    static_cache.prune_stale();
    submitted
}

/// Extracts and tessellates all visible [`LineRenderer`] components from `world` into `batcher`
/// without retaining a static CPU cache across frames.
pub fn collect_world_lines_2d(
    batcher: &mut Line2DBatcher,
    world: &World,
    textures: &AssetStorage<TextureAsset>,
    view: &LineViewParams,
    elapsed_time: f32,
    scratch: &mut LineScratchBuffer,
) -> usize {
    let mut temp_cache = Line2DStaticCache::default();
    collect_world_lines_2d_cached(
        batcher,
        world,
        textures,
        view,
        elapsed_time,
        scratch,
        &mut temp_cache,
    )
}

#[cfg(test)]
#[path = "lines_2d_tests.rs"]
mod tests;
