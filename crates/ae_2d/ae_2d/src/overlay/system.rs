// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Engine-facing 2D sprite, skinned mesh, ribbon line, and analytical grid system plus
//! [`OverlayRenderer`] adapters shared between the editor host and standalone runtime player.

use super::lines_2d::{
    Interleaved2DItem, Interleaved2DKind, Line2DStaticCache, build_interleaved_2d_queue,
    collect_world_lines_2d_cached, line_2d_view_params,
};
use super::sprite_quads::{self, SpriteTransform2D};
use ae_2d_core::components::{SpriteRenderer, SpriteSortKey};
use ae_2d_render::{
    Grid2DPipeline, Line2DBatcher, Line2DPipeline, Mesh2DBatcher, Mesh2DPipeline, Mesh2DVertex,
    Sprite2DPipeline, SpriteBatcher, SpriteInstance,
};
use ae_2d_skeleton::MeshSkin2D;
use ae_camera::{Camera, ProjectionMode};
use ae_ecs::World;
use ae_line::LineScratchBuffer;
use ae_plugin_api::{GlobalTransform, Hidden, Position, Rotation, Scale, TransformDirty};
use ae_renderer::asset::{AssetHandle, AssetStorage};
use ae_renderer::render::{OverlayRenderer, TextureAsset};
use ae_transform::compose_local_matrix;
use slotmap::Key;

/// Per-frame timing and viewport inputs for preparing 2D sprites, skinned meshes, and ribbons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prepare2DFrameParams {
    /// Optional Edit-mode snap grid spacing; `None` omits the analytical XY viewport grid.
    pub grid_scale: Option<f32>,
    /// Frame delta time in seconds accumulated for GPU `uv_scroll` animation (`0.0` when paused).
    pub delta_time: f32,
    /// Active 2D viewport height in physical pixels for `ScreenPixels` and `min_screen_width_px`.
    pub viewport_height_px: u32,
}

impl Default for Prepare2DFrameParams {
    fn default() -> Self {
        Self {
            grid_scale: None,
            delta_time: 0.0,
            viewport_height_px: 1080,
        }
    }
}

/// Owns the GPU 2D sprite, triangulated mesh, ribbon line, and analytical grid pipelines.
pub struct Sprite2DSystem {
    /// Compiled WGPU pipeline for textured 2D quad instancing.
    pub pipeline: Sprite2DPipeline,
    /// Dynamic vertex/instance batcher partitioned by `(layer, order, full texture FFI)`.
    pub batcher: SpriteBatcher,
    /// Compiled WGPU pipeline for triangulated deformed 2D skeletal meshes.
    pub mesh_pipeline: Mesh2DPipeline,
    /// Zero-steady-state-allocation indexed triangle batcher for deformed 2D meshes.
    pub mesh_batcher: Mesh2DBatcher,
    /// Compiled WGPU pipeline bank for all 5 blend modes of 2D [`ae_plugin_api::LineRenderer`] ribbons.
    pub line_pipeline: Line2DPipeline,
    /// Reusable dynamic vertex/index batcher and cached uniform bind groups for 2D ribbons.
    pub line_batcher: Line2DBatcher,
    /// Analytical anti-aliased XY viewport grid pipeline rendered in Edit mode.
    pub grid_pipeline: Grid2DPipeline,
    mesh_vertex_scratch: Vec<Mesh2DVertex>,
    line_scratch: LineScratchBuffer,
    line_static_cache: Line2DStaticCache,
    interleaved_queue: Vec<Interleaved2DItem>,
    line_elapsed_time: f64,
}

impl Sprite2DSystem {
    /// Allocates a new 2D sprite, skinned mesh, ribbon line, and grid pipeline set for `format`.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let pipeline = Sprite2DPipeline::new(device, format, None, 1);
        let batcher = SpriteBatcher::new(device, queue, &pipeline);
        let mesh_pipeline = Mesh2DPipeline::new(device, format, None, 1);
        let mesh_batcher = Mesh2DBatcher::new(device, queue, &mesh_pipeline);
        let line_pipeline = Line2DPipeline::new(device, format, None, 1);
        let line_batcher = Line2DBatcher::new(device, queue, &line_pipeline);
        let grid_pipeline = Grid2DPipeline::new(device, format, None, 1);
        Self {
            pipeline,
            batcher,
            mesh_pipeline,
            mesh_batcher,
            line_pipeline,
            line_batcher,
            grid_pipeline,
            mesh_vertex_scratch: Vec::with_capacity(256),
            line_scratch: LineScratchBuffer::default(),
            line_static_cache: Line2DStaticCache::default(),
            interleaved_queue: Vec::with_capacity(64),
            line_elapsed_time: 0.0,
        }
    }

    /// Rebuilds GPU pipelines after swapchain/settings changes while preserving `uv_scroll` time.
    pub fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) {
        let saved_elapsed = self.line_elapsed_time;
        *self = Self::new(device, queue, format);
        self.line_elapsed_time = saved_elapsed;
    }

    /// Returns accumulated unpaused `uv_scroll` time in seconds.
    #[inline]
    #[must_use]
    pub fn line_elapsed_time(&self) -> f64 {
        self.line_elapsed_time
    }

    /// Collects visible [`SpriteRenderer`] quads, [`MeshSkin2D`] meshes, and
    /// [`ae_plugin_api::LineRenderer`] ribbons, uploads GPU buffers, builds the deterministic
    /// interleaved painter-order queue, and emits an optional analytical XY grid overlay.
    pub fn prepare_overlays_with_params<'a>(
        &'a mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &World,
        camera: &Camera,
        textures: &'a AssetStorage<TextureAsset>,
        params: Prepare2DFrameParams,
    ) -> (Sprite2DOverlay<'a>, Option<Grid2DOverlay<'a>>) {
        if params.delta_time.is_finite() && params.delta_time > 0.0 {
            self.line_elapsed_time += f64::from(params.delta_time);
        }
        self.batcher.begin_frame();
        self.mesh_batcher.begin_frame();
        self.line_batcher.begin_frame();
        let view_proj = camera.build_view_projection_matrix();
        self.batcher.update_camera(queue, &view_proj);
        self.mesh_batcher.update_camera(queue, &view_proj);
        self.line_batcher.update_camera(queue, &view_proj);

        collect_world_sprites(&mut self.batcher, world);
        collect_world_skinned_meshes(&mut self.mesh_batcher, world, &mut self.mesh_vertex_scratch);
        let line_view = line_2d_view_params(camera, params.viewport_height_px);
        collect_world_lines_2d_cached(
            &mut self.line_batcher,
            world,
            textures,
            &line_view,
            self.line_elapsed_time as f32,
            &mut self.line_scratch,
            &mut self.line_static_cache,
        );

        self.batcher.finish_and_upload(device, queue);
        self.mesh_batcher.finish_and_upload(device, queue);
        self.line_batcher
            .finish_and_upload(device, queue, &self.line_pipeline, |ffi| {
                let handle = AssetHandle::from(slotmap::KeyData::from_ffi(ffi));
                textures.get(handle).map(|t| &t.view)
            });

        build_interleaved_2d_queue(
            self.batcher.batches(),
            self.mesh_batcher.batches(),
            self.line_batcher.batches(),
            &mut self.interleaved_queue,
        );

        let grid_overlay = params.grid_scale.map(|scale| {
            let vp_cols: [[f32; 4]; 4] = view_proj.into();
            self.grid_pipeline.update_uniform(queue, &vp_cols, scale);
            Grid2DOverlay {
                pipeline: &self.grid_pipeline,
            }
        });
        (
            Sprite2DOverlay {
                pipeline: &self.pipeline,
                batcher: &self.batcher,
                mesh_pipeline: &self.mesh_pipeline,
                mesh_batcher: &self.mesh_batcher,
                line_pipeline: &self.line_pipeline,
                line_batcher: &self.line_batcher,
                interleaved_queue: &self.interleaved_queue,
                textures,
            },
            grid_overlay,
        )
    }

    /// Collects visible 2D sprites, skinned meshes, and ribbons without a viewport grid overlay.
    pub fn prepare_overlay<'a>(
        &'a mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &World,
        camera: &Camera,
        textures: &'a AssetStorage<TextureAsset>,
    ) -> Sprite2DOverlay<'a> {
        self.prepare_overlays_with_params(
            device,
            queue,
            world,
            camera,
            textures,
            Prepare2DFrameParams::default(),
        )
        .0
    }
}

/// Configures `camera` with standard 2D orthographic framing along the -Z view axis.
pub fn configure_2d_camera(camera: &mut Camera) {
    camera.position = cgmath::Point3::new(0.0, 0.0, 10.0);
    camera.target = cgmath::Point3::new(0.0, 0.0, 0.0);
    camera.yaw = cgmath::Deg(-90.0).into();
    camera.pitch = cgmath::Deg(0.0).into();
    camera.mode = ProjectionMode::Orthographic;
    camera.ortho_scale = 10.0;
}

#[inline]
fn has_renderable_mesh_skin(skin: &MeshSkin2D) -> bool {
    !skin.mesh_indices.is_empty()
        && !skin.deformed_positions.is_empty()
        && skin.deformed_positions.len() == skin.mesh_uvs.len()
}

#[inline]
fn sprite_texture_ffi(sprite: &SpriteRenderer) -> u64 {
    sprite.texture.map_or(0, |h| h.data().as_ffi())
}

/// Builds the [`SpriteSortKey`] and world-space [`Mesh2DVertex`] buffer for one skinned sprite.
///
/// Clears and populates `out_vertices` without shrinking capacity. Non-finite local deformed
/// coordinates are clamped to `0.0` instead of propagating `NaN` to the GPU vertex buffer.
pub fn build_skinned_mesh_draw_item(
    pos: Position,
    rot: Option<Rotation>,
    scale: Scale,
    sprite: &SpriteRenderer,
    skin: &MeshSkin2D,
    out_vertices: &mut Vec<Mesh2DVertex>,
) -> SpriteSortKey {
    build_skinned_mesh_draw_item_with_model(
        compose_local_matrix(Some(pos), rot, Some(scale)),
        sprite,
        skin,
        out_vertices,
    )
}

/// Builds the [`SpriteSortKey`] and world-space [`Mesh2DVertex`] buffer for one skinned sprite
/// using a pre-resolved 4x4 world model matrix (e.g. from [`GlobalTransform`]).
///
/// Clears and populates `out_vertices` without shrinking capacity. Non-finite local deformed
/// coordinates are clamped to `0.0` instead of propagating `NaN` to the GPU vertex buffer.
pub fn build_skinned_mesh_draw_item_with_model(
    model: cgmath::Matrix4<f32>,
    sprite: &SpriteRenderer,
    skin: &MeshSkin2D,
    out_vertices: &mut Vec<Mesh2DVertex>,
) -> SpriteSortKey {
    let key = sprite_quads::build_sprite_sort_key(sprite);
    let flip_sx = if sprite.flip_x { -1.0 } else { 1.0 };
    let flip_sy = if sprite.flip_y { -1.0 } else { 1.0 };
    let [u0, v0, u1, v1] = sprite.uv_rect;
    let du = u1 - u0;
    let dv = v1 - v0;

    out_vertices.clear();
    for (idx, &local_xy) in skin.deformed_positions.iter().enumerate() {
        let lx = if local_xy[0].is_finite() {
            local_xy[0] * flip_sx
        } else {
            0.0
        };
        let ly = if local_xy[1].is_finite() {
            local_xy[1] * flip_sy
        } else {
            0.0
        };
        let p = model * cgmath::Vector4::new(lx, ly, 0.0, 1.0);
        let uv = skin.mesh_uvs[idx];
        out_vertices.push(Mesh2DVertex {
            position: [p.x, p.y],
            uv: [u0 + uv[0] * du, v0 + uv[1] * dv],
            tint: sprite.tint,
        });
    }
    key
}

/// Extracts all visible unskinned [`SpriteRenderer`] quads from `world` into a custom emitter,
/// preserving the full 64-bit `slotmap` FFI texture handle key.
pub fn collect_world_sprites_into<F>(world: &World, mut emit: F) -> usize
where
    F: FnMut(SpriteSortKey, u64, SpriteInstance),
{
    let mut pushed = 0usize;
    for (pos, rot_opt, scale_opt, gt_opt, dirty_opt, sprite, skin_opt, hidden_opt) in world
        .query::<(
            &Position,
            Option<&Rotation>,
            Option<&Scale>,
            Option<&GlobalTransform>,
            Option<&TransformDirty>,
            &SpriteRenderer,
            Option<&MeshSkin2D>,
            Option<&Hidden>,
        )>()
        .iter()
    {
        if !sprite.enabled || hidden_opt.is_some() || skin_opt.is_some_and(has_renderable_mesh_skin)
        {
            continue;
        }
        let tex_ffi = sprite_texture_ffi(sprite);
        pushed += sprite_quads::emit_sprite_draw_items(
            SpriteTransform2D {
                pos: *pos,
                rot: rot_opt.copied(),
                scale: scale_opt.copied().unwrap_or_else(Scale::one),
                global_transform: gt_opt.filter(|_| dirty_opt.is_none()).copied(),
            },
            sprite,
            |key, inst| emit(key, tex_ffi, inst),
        );
    }
    pushed
}

/// Extracts all visible unskinned [`SpriteRenderer`] quads from `world` into `batcher`.
pub fn collect_world_sprites(batcher: &mut SpriteBatcher, world: &World) -> usize {
    collect_world_sprites_into(world, |key, tex_ffi, instance| {
        batcher.push_instance(key, tex_ffi, instance)
    })
}

/// Collects deformed skinned meshes into an arbitrary receiver callback while recycling `scratch`,
/// preserving the full 64-bit `slotmap` FFI texture handle key.
pub fn collect_world_skinned_meshes_into<F>(
    world: &World,
    scratch: &mut Vec<Mesh2DVertex>,
    mut emit: F,
) -> usize
where
    F: FnMut(SpriteSortKey, u64, &[Mesh2DVertex], &[u16]),
{
    let mut submitted = 0usize;
    for (pos, rot_opt, scale_opt, gt_opt, dirty_opt, sprite, skin, hidden_opt) in world
        .query::<(
            &Position,
            Option<&Rotation>,
            Option<&Scale>,
            Option<&GlobalTransform>,
            Option<&TransformDirty>,
            &SpriteRenderer,
            &MeshSkin2D,
            Option<&Hidden>,
        )>()
        .iter()
    {
        if !sprite.enabled || hidden_opt.is_some() || !has_renderable_mesh_skin(skin) {
            continue;
        }
        let tex_ffi = sprite_texture_ffi(sprite);
        let model = gt_opt
            .filter(|_| dirty_opt.is_none())
            .map(|g| g.0)
            .unwrap_or_else(|| {
                compose_local_matrix(
                    Some(*pos),
                    rot_opt.copied(),
                    Some(scale_opt.copied().unwrap_or_else(Scale::one)),
                )
            });
        let key = build_skinned_mesh_draw_item_with_model(model, sprite, skin, scratch);
        emit(key, tex_ffi, scratch, &skin.mesh_indices);
        submitted += 1;
    }
    submitted
}

/// Transforms local deformed [`MeshSkin2D`] triangles into world space and queues them cleanly
/// into `mesh_batcher`, recycling `scratch` with zero steady-state heap allocations.
pub fn collect_world_skinned_meshes(
    mesh_batcher: &mut Mesh2DBatcher,
    world: &World,
    scratch: &mut Vec<Mesh2DVertex>,
) -> usize {
    collect_world_skinned_meshes_into(world, scratch, |key, tex_ffi, verts, indices| {
        mesh_batcher.push_mesh(key, tex_ffi, verts, indices);
    })
}

/// Forward-pass overlay adapter rendering interleaved 2D sprite quads, skinned meshes, and ribbons.
pub struct Sprite2DOverlay<'a> {
    pipeline: &'a Sprite2DPipeline,
    batcher: &'a SpriteBatcher,
    mesh_pipeline: &'a Mesh2DPipeline,
    mesh_batcher: &'a Mesh2DBatcher,
    line_pipeline: &'a Line2DPipeline,
    line_batcher: &'a Line2DBatcher,
    interleaved_queue: &'a [Interleaved2DItem],
    textures: &'a AssetStorage<TextureAsset>,
}

/// Overlay adapter drawing the analytical screen-space anti-aliased 2D XY viewport grid.
pub struct Grid2DOverlay<'a> {
    pipeline: &'a Grid2DPipeline,
}

impl OverlayRenderer for Grid2DOverlay<'_> {
    fn draw_overlay<'b>(&'b self, _queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'b>) {
        self.pipeline.render(pass);
    }
}

impl OverlayRenderer for Sprite2DOverlay<'_> {
    fn draw_overlay<'b>(&'b self, _queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'b>) {
        let mut active_kind: Option<u8> = None;
        let mut last_line_blend = None;
        let lookup_bg = |ffi: u64| {
            let handle = AssetHandle::from(slotmap::KeyData::from_ffi(ffi));
            self.textures.get(handle).map(|t| &t.bind_group)
        };
        for item in self.interleaved_queue {
            match item.kind {
                Interleaved2DKind::SpriteBatch(idx) => {
                    if active_kind != Some(0) {
                        self.batcher.bind_pipeline_and_buffers(pass, self.pipeline);
                        active_kind = Some(0);
                        last_line_blend = None;
                    }
                    self.batcher.render_batch(pass, idx as usize, lookup_bg);
                }
                Interleaved2DKind::MeshBatch(idx) => {
                    if active_kind != Some(1) {
                        self.mesh_batcher
                            .bind_pipeline_and_buffers(pass, self.mesh_pipeline);
                        active_kind = Some(1);
                        last_line_blend = None;
                    }
                    self.mesh_batcher
                        .render_batch(pass, idx as usize, lookup_bg);
                }
                Interleaved2DKind::LineBatch(idx) => {
                    if active_kind != Some(2) {
                        self.line_batcher.bind_shared_state(pass);
                        active_kind = Some(2);
                        last_line_blend = None;
                    }
                    self.line_batcher.render_batch(
                        pass,
                        self.line_pipeline,
                        idx as usize,
                        &mut last_line_blend,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_configure_2d_camera_sets_orthographic_axis_aligned_view() {
        let mut cam = Camera {
            position: cgmath::Point3::new(3.0, 4.0, 5.0),
            yaw: cgmath::Rad(0.0),
            pitch: cgmath::Rad(-0.5),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ProjectionMode::Perspective,
            ortho_scale: 1.0,
            target: cgmath::Point3::new(1.0, 2.0, 3.0),
        };
        configure_2d_camera(&mut cam);

        assert_eq!(cam.mode, ProjectionMode::Orthographic);
        assert!((cam.position.z - 10.0).abs() < f32::EPSILON);
        assert!((cam.ortho_scale - 10.0).abs() < f32::EPSILON);
        assert!(cam.pitch.0.abs() < 1e-6);
    }

    #[test]
    fn test_collect_world_sprites_and_skinned_meshes_skip_disabled_entities() {
        let mut world = World::new();
        world.spawn((
            Position::new(3.0, -4.0, 1.0),
            Scale::new(2.0, 3.0, 1.0),
            SpriteRenderer {
                sorting_layer: -2,
                order_in_layer: 5,
                tint: [0.25, 0.5, 0.75, 1.0],
                uv_rect: [0.0, 0.0, 0.5, 0.5],
                ..Default::default()
            },
        ));
        world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer {
                enabled: false,
                ..Default::default()
            },
        ));

        let active_skin = MeshSkin2D {
            deformed_positions: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            mesh_uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            mesh_indices: vec![0, 1, 2],
            ..Default::default()
        };
        world.spawn((
            Position::new(1.0, 2.0, 0.0),
            Scale::one(),
            SpriteRenderer {
                enabled: false,
                ..Default::default()
            },
            active_skin.clone(),
        ));
        world.spawn((
            Position::new(2.0, 2.0, 0.0),
            Scale::one(),
            SpriteRenderer::default(),
            active_skin,
        ));

        let mut quads = Vec::new();
        let quad_count = collect_world_sprites_into(&world, |k, _, i| quads.push((k, i)));
        assert_eq!(quad_count, 1);
        assert_eq!(
            quads[0].0,
            SpriteSortKey::from_layer_order_texture(-2, 5, 0)
        );
        assert_eq!(quads[0].1.tint, [0.25, 0.5, 0.75, 1.0]);
        assert!((quads[0].1.model_matrix[3][0] - 3.0).abs() < 1e-6);
        assert!((quads[0].1.model_matrix[3][1] + 4.0).abs() < 1e-6);
        assert!((quads[0].1.model_matrix[0][0] - 2.0).abs() < 1e-6);
        assert!((quads[0].1.model_matrix[1][1] - 3.0).abs() < 1e-6);

        let mut scratch = Vec::new();
        let mut meshes = 0usize;
        let submitted =
            collect_world_skinned_meshes_into(&world, &mut scratch, |_, _, verts, idx| {
                assert_eq!(verts.len(), 3);
                assert_eq!(idx.len(), 3);
                meshes += 1;
            });
        assert_eq!(submitted, 1);
        assert_eq!(meshes, 1);
    }

    #[test]
    fn test_collect_world_sprites_preserves_full_slotmap_generation_ffi() {
        let mut storage: slotmap::SlotMap<AssetHandle, u32> = slotmap::SlotMap::with_key();
        let first = storage.insert(1);
        storage.remove(first);
        let reused = storage.insert(2);
        assert_ne!(first.data().as_ffi(), reused.data().as_ffi());

        let mut world = World::new();
        world.spawn((
            Position::new(0.0, 0.0, 0.0),
            SpriteRenderer {
                texture: Some(reused),
                ..Default::default()
            },
        ));
        let mut captured_ffi = 0u64;
        assert_eq!(
            collect_world_sprites_into(&world, |_, tex_ffi, _| captured_ffi = tex_ffi),
            1
        );
        assert_eq!(captured_ffi, reused.data().as_ffi());
        let decoded = AssetHandle::from(slotmap::KeyData::from_ffi(captured_ffi));
        assert_eq!(storage.get(decoded), Some(&2));
    }

    #[test]
    fn test_skinned_mesh_predicate_and_vertex_transform_with_flip_uv_and_nan_fault() {
        let mut skin = MeshSkin2D {
            deformed_positions: vec![[1.0, 2.0], [f32::NAN, -0.5]],
            mesh_uvs: vec![[0.0, 0.5], [1.0, 1.0]],
            mesh_indices: vec![0, 1, 0],
            ..Default::default()
        };
        assert!(has_renderable_mesh_skin(&skin));

        let sprite = SpriteRenderer {
            sorting_layer: 3,
            order_in_layer: -1,
            flip_x: true,
            uv_rect: [0.25, 0.0, 0.75, 1.0],
            tint: [0.8, 0.4, 0.2, 1.0],
            ..Default::default()
        };
        let mut verts = Vec::new();
        let key = build_skinned_mesh_draw_item(
            Position::new(10.0, 5.0, 0.0),
            None,
            Scale::new(2.0, 3.0, 1.0),
            &sprite,
            &skin,
            &mut verts,
        );

        assert_eq!(key, SpriteSortKey::from_layer_order_texture(3, -1, 0));
        assert_eq!(verts.len(), 2);
        assert!((verts[0].position[0] - 8.0).abs() < 1e-5);
        assert!((verts[0].position[1] - 11.0).abs() < 1e-5);
        assert!((verts[0].uv[0] - 0.25).abs() < 1e-6);
        assert!((verts[0].uv[1] - 0.5).abs() < 1e-6);
        assert!((verts[1].position[0] - 10.0).abs() < 1e-5);
        assert!((verts[1].position[1] - 3.5).abs() < 1e-5);
        assert!((verts[1].uv[0] - 0.75).abs() < 1e-6);

        skin.mesh_uvs.pop();
        assert!(!has_renderable_mesh_skin(&skin));
    }

    #[test]
    fn test_sprites_and_skinned_meshes_render_without_explicit_scale_component() {
        let mut world = World::new();
        world.spawn((
            Position::new(-2.0, 3.0, 0.0),
            SpriteRenderer {
                size: [2.5, 1.5],
                ..Default::default()
            },
        ));
        let skin = MeshSkin2D {
            deformed_positions: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            mesh_uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            mesh_indices: vec![0, 1, 2],
            ..Default::default()
        };
        world.spawn((
            Position::new(4.0, -1.0, 0.0),
            SpriteRenderer::default(),
            skin,
        ));

        let mut quads = Vec::new();
        assert_eq!(
            collect_world_sprites_into(&world, |k, _, inst| quads.push((k, inst))),
            1
        );
        assert!((quads[0].1.model_matrix[3][0] + 2.0).abs() < 1e-6);
        assert!((quads[0].1.model_matrix[0][0] - 2.5).abs() < 1e-6);

        let mut scratch = Vec::new();
        let mut meshes = 0usize;
        assert_eq!(
            collect_world_skinned_meshes_into(&world, &mut scratch, |_, _, verts, _| {
                assert!((verts[0].position[0] - 4.0).abs() < 1e-6);
                assert!((verts[0].position[1] + 1.0).abs() < 1e-6);
                meshes += 1;
            }),
            1
        );
        assert_eq!(meshes, 1);
    }

    #[test]
    fn test_collect_world_sprites_applies_rotation_and_parent_global_transform() {
        let mut world = World::new();
        let rot_90 = Rotation {
            x: 0.0,
            y: 0.0,
            z: std::f32::consts::FRAC_1_SQRT_2,
            w: std::f32::consts::FRAC_1_SQRT_2,
        };
        let parent = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            rot_90,
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::from_scale(1.0)),
            TransformDirty,
        ));
        let child = world.spawn((
            Position::new(2.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::new(2.0, 1.0, 1.0),
            ae_plugin_api::Parent(parent),
            GlobalTransform(cgmath::Matrix4::from_scale(1.0)),
            TransformDirty,
            SpriteRenderer {
                size: [1.5, 1.0],
                ..Default::default()
            },
        ));
        let solo = world.spawn((
            Position::new(5.0, 0.0, 0.0),
            rot_90,
            Scale::new(2.0, 1.0, 1.0),
            SpriteRenderer {
                size: [1.5, 1.0],
                ..Default::default()
            },
        ));
        ae_transform::update_hierarchy_transforms(&mut world);
        let _ = world.remove_one::<TransformDirty>(child);
        let _ = world.contains(solo);

        let mut quads = Vec::new();
        assert_eq!(
            collect_world_sprites_into(&world, |k, _, inst| quads.push((k, inst))),
            2
        );
        for (_, inst) in quads {
            let m = cgmath::Matrix4::from(inst.model_matrix);
            let tip = m * cgmath::Vector4::new(0.5, 0.0, 0.0, 1.0);
            let origin = m * cgmath::Vector4::new(0.0, 0.0, 0.0, 1.0);
            assert!((tip.x - origin.x).abs() < 1e-4);
            assert!((tip.y - (origin.y + 1.5)).abs() < 1e-4);
        }
    }

    #[test]
    fn test_collect_world_skinned_meshes_applies_parent_global_transform() {
        let mut world = World::new();
        let parent = world.spawn((
            Position::new(-20.0, -100.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::from_scale(1.0)),
            TransformDirty,
        ));
        let child = world.spawn((
            Position::new(-50.0, 25.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            ae_plugin_api::Parent(parent),
            GlobalTransform(cgmath::Matrix4::from_scale(1.0)),
            TransformDirty,
            SpriteRenderer::default(),
            MeshSkin2D {
                skeleton_guid: 1,
                mesh_guid: 2,
                deformed_positions: vec![[1.0, 2.0], [3.0, 2.0], [1.0, 4.0]],
                mesh_uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                mesh_indices: vec![0, 1, 2],
                ..Default::default()
            },
        ));
        ae_transform::update_hierarchy_transforms(&mut world);
        let _ = world.remove_one::<TransformDirty>(child);

        let mut scratch = Vec::new();
        let mut drawn = 0usize;
        assert_eq!(
            collect_world_skinned_meshes_into(&world, &mut scratch, |_, _, verts, _| {
                assert!(
                    (verts[0].position[0] - (-69.0)).abs() < 1e-4
                        && (verts[0].position[1] - (-73.0)).abs() < 1e-4,
                    "parented MeshSkin2D must use GlobalTransform, got {:?}",
                    verts[0].position
                );
                drawn += 1;
            }),
            1
        );
        assert_eq!(drawn, 1);
    }
}
