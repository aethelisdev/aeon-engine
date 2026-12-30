// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D [`LineRenderer`] extraction, orthographic view conversion, GPU uniform packing,
//! and deterministic painter-ordered interleaving across sprites, skinned meshes, and ribbons.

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
use ae_plugin_api::{Hidden, LineAlignment, LineRenderMode, LineRenderer};
use ae_renderer::asset::{AssetHandle, AssetStorage};
use ae_renderer::render::TextureAsset;
use ae_transform::get_world_matrix;
use glam::{Mat4, Vec3};
use slotmap::Key;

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

/// Builds sanitized orthographic [`LineViewParams`] matching `Camera::build_view_projection_matrix`.
#[must_use]
pub fn line_2d_view_params(camera: &Camera, viewport_height_px: u32) -> LineViewParams {
    let ortho_height = finite_or(camera.ortho_scale, 10.0).max(0.0001);
    LineViewParams {
        camera_pos: Vec3::new(camera.position.x, camera.position.y, camera.position.z),
        camera_forward: Vec3::NEG_Z,
        camera_up: Vec3::Y,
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

fn cgmath_to_glam(m: cgmath::Matrix4<f32>) -> Mat4 {
    let cols: [[f32; 4]; 4] = m.into();
    Mat4::from_cols_array_2d(&cols)
}

/// Extracts and tessellates all visible [`LineRenderer`] components from `world` into `batcher`,
/// recycling `scratch` with zero steady-state heap allocations per ribbon.
///
/// Returns the number of non-degenerate lines submitted to `batcher`.
pub fn collect_world_lines_2d(
    batcher: &mut Line2DBatcher,
    world: &World,
    textures: &AssetStorage<TextureAsset>,
    view: &LineViewParams,
    elapsed_time: f32,
    scratch: &mut LineScratchBuffer,
) -> usize {
    let mut submitted = 0usize;
    for (entity, line, hidden_opt) in world
        .query::<(ae_ecs::Entity, &LineRenderer, Option<&Hidden>)>()
        .iter()
    {
        if !is_renderable_2d_line(line, hidden_opt.is_some()) {
            continue;
        }
        let world_matrix = cgmath_to_glam(get_world_matrix(world, entity));
        let (tess_matrix, gpu_model_matrix) = split_line_2d_transform(line, world_matrix);
        let stats = tessellate_line_renderer(line, tess_matrix, view, scratch);
        if stats.index_count == 0 || scratch.vertices.is_empty() {
            continue;
        }
        let (texture_id, texture_revision) = line
            .texture
            .and_then(|h: AssetHandle| textures.get(h).map(|t| (h.data().as_ffi(), t.revision)))
            .unwrap_or((0, 0));
        let sampler_mode = if line.requires_repeat_u_sampler() {
            Line2DSamplerMode::RepeatUClampV
        } else {
            Line2DSamplerMode::ClampUV
        };
        let desc = Line2DDrawDesc {
            entity_id: entity.to_bits().get(),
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
        };
        let verts: &[Line2DVertex] = bytemuck::cast_slice(&scratch.vertices);
        batcher.push_line(desc, verts, &scratch.indices);
        submitted += 1;
    }
    submitted
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_camera::ProjectionMode;
    use ae_plugin_api::{LineShadowMode, LineSpace, Position, Scale};

    #[test]
    fn test_interleaved_2d_queue_orders_sprites_meshes_and_lines_by_layer_and_order() {
        let sprites = [
            SpriteBatch {
                sort_layer_order: (-1, 5),
                texture_id: 0,
                start_instance: 0,
                instance_count: 1,
            },
            SpriteBatch {
                sort_layer_order: (0, 1),
                texture_id: 0,
                start_instance: 1,
                instance_count: 1,
            },
            SpriteBatch {
                sort_layer_order: (1, -5),
                texture_id: 0,
                start_instance: 2,
                instance_count: 1,
            },
        ];
        let meshes = [Mesh2DBatch {
            sort_layer_order: (0, 10),
            texture_id: 0,
            first_index: 0,
            index_count: 3,
        }];
        let lines = [
            Line2DBatch {
                sort_layer_order: (0, 5),
                entity_id: 2,
                blend_mode: Line2DBlendMode::Alpha,
                first_index: 6,
                index_count: 6,
            },
            Line2DBatch {
                sort_layer_order: (0, 0),
                entity_id: 1,
                blend_mode: Line2DBlendMode::Opaque,
                first_index: 0,
                index_count: 6,
            },
        ];
        let mut queue = Vec::new();
        build_interleaved_2d_queue(&sprites, &meshes, &lines, &mut queue);

        let kinds: Vec<Interleaved2DKind> = queue.iter().map(|i| i.kind).collect();
        assert_eq!(
            kinds,
            vec![
                Interleaved2DKind::SpriteBatch(0), // (-1, 5)
                Interleaved2DKind::LineBatch(1),   // (0, 0)
                Interleaved2DKind::SpriteBatch(1), // (0, 1)
                Interleaved2DKind::LineBatch(0),   // (0, 5)
                Interleaved2DKind::MeshBatch(0),   // (0, 10)
                Interleaved2DKind::SpriteBatch(2), // (1, -5)
            ]
        );

        // Exact tie breaks deterministically: Sprite (0) < Mesh (1) < Line (2).
        let tie_s = [SpriteBatch {
            sort_layer_order: (0, 3),
            texture_id: 0,
            start_instance: 0,
            instance_count: 1,
        }];
        let tie_m = [Mesh2DBatch {
            sort_layer_order: (0, 3),
            texture_id: 0,
            first_index: 0,
            index_count: 3,
        }];
        let tie_l = [Line2DBatch {
            sort_layer_order: (0, 3),
            entity_id: 7,
            blend_mode: Line2DBlendMode::Additive,
            first_index: 0,
            index_count: 6,
        }];
        build_interleaved_2d_queue(&tie_s, &tie_m, &tie_l, &mut queue);
        assert_eq!(
            queue.iter().map(|i| i.kind).collect::<Vec<_>>(),
            vec![
                Interleaved2DKind::SpriteBatch(0),
                Interleaved2DKind::MeshBatch(0),
                Interleaved2DKind::LineBatch(0),
            ]
        );
    }

    #[test]
    fn test_line_2d_filtering_transform_split_and_nan_sanitization() {
        let mut line = LineRenderer {
            points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            space: LineSpace::Local,
            alignment: LineAlignment::FixedNormal([0.0, 0.0, 1.0]),
            scale_width_with_transform: false,
            texture_scale: [f32::NAN, 2.0],
            uv_scroll: [f32::INFINITY, -1.5],
            edge_softness_px: -3.0,
            emissive_intensity: f32::NEG_INFINITY,
            render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.35 },
            ..Default::default()
        };
        assert!(is_renderable_2d_line(&line, false));
        assert!(!is_renderable_2d_line(&line, true));

        line.shadow_mode = LineShadowMode::ShadowsOnly;
        assert!(!is_renderable_2d_line(&line, false));
        line.shadow_mode = LineShadowMode::Off;

        line.enabled = false;
        assert!(!is_renderable_2d_line(&line, false));
        line.enabled = true;

        line.points.pop();
        assert!(!is_renderable_2d_line(&line, false));
        line.points.push([2.0, 0.0, 0.0]);

        // Uniform local transform uses GPU model_matrix.
        let uniform = Mat4::from_translation(Vec3::new(3.0, 4.0, 0.0));
        let (tess_u, gpu_u) = split_line_2d_transform(&line, uniform);
        assert_eq!(tess_u, Mat4::IDENTITY);
        assert_eq!(gpu_u, uniform);

        // Non-uniform scale with scale_width_with_transform=false falls back to CPU world bake.
        let non_uniform = Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0));
        let (tess_n, gpu_n) = split_line_2d_transform(&line, non_uniform);
        assert_eq!(tess_n, non_uniform);
        assert_eq!(gpu_n, Mat4::IDENTITY);

        // World-space lines always bake in world space.
        line.space = LineSpace::World;
        let (tess_w, gpu_w) = split_line_2d_transform(&line, uniform);
        assert_eq!(tess_w, uniform);
        assert_eq!(gpu_w, Mat4::IDENTITY);

        // Uniform sanitization clamps negative/non-finite fields cleanly.
        let u = line_2d_uniform_from_component(
            &line,
            f32::NAN,
            Mat4::from_scale(Vec3::splat(f32::NAN)),
        );
        assert_eq!(u.uv_transform, [1.0, 2.0, 0.0, -1.5]);
        assert_eq!(u.render_params, [0.0, 0.0, 1.0, 0.35]);
        assert_eq!(u.mode_flags, [1.0, 1.0, 0.0, 0.0]);
        assert_eq!(u.model_matrix, Mat4::IDENTITY.to_cols_array_2d());

        // Orthographic view sanitization guards non-finite / zero height and ortho_scale.
        let cam = Camera {
            position: cgmath::Point3::new(0.0, 0.0, 10.0),
            yaw: cgmath::Rad(0.0),
            pitch: cgmath::Rad(0.0),
            aspect: 1.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 100.0,
            mode: ProjectionMode::Orthographic,
            ortho_scale: f32::NAN,
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
        };
        let view = line_2d_view_params(&cam, 0);
        assert_eq!(view.viewport_height_px, 1.0);
        assert_eq!(
            view.projection,
            LineProjection::Orthographic { ortho_height: 10.0 }
        );
        assert!(view.directional_billboard);

        // Smoke-check world matrix conversion for entities with Position + Scale.
        let mut world = World::new();
        let e = world.spawn((Position::new(1.0, 2.0, 0.0), Scale::new(2.0, 2.0, 1.0)));
        let wm = cgmath_to_glam(get_world_matrix(&world, e));
        assert!((wm.w_axis.x - 1.0).abs() < 1e-5);
        assert!((wm.w_axis.y - 2.0).abs() < 1e-5);
    }
}
