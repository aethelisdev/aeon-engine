// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure ECS cache population, zero-clone owned FIFO [`LineScriptCommand`] flush, and
//! refcount-safe fire-and-forget `ModelId` / `Collider2D` bake executors.

use ae_ecs::{Entity, World};
use ae_line::{LineProjection, LineViewParams, bake_to_model_data_in_space};
use ae_plugin_api::LineRenderer;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scene::{
    bake_line_to_collider_2d_component, baked_line_to_cooked_mesh_with_mode,
    line_cooked_alpha_mode, replace_entity_model_refcounted,
};
use ae_scripting::{
    ExtensionCommandQueue, LineReadCache, LineScriptCommand, LineSnapshot,
    MAX_RECYCLED_LINE_POINT_BUFFERS,
};
use ae_transform::get_world_matrix;
use glam::{Mat4, Vec3};

/// Deferred end-of-frame GPU model bake queued by [`LineScriptCommand::BakeToModel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingLineBake {
    /// Source entity carrying `LineRenderer`.
    pub source_entity: Entity,
    /// Target entity receiving the baked `ModelId`.
    pub target_entity: Entity,
}

/// Converts a `cgmath::Matrix4<f32>` into a column-major `glam::Mat4`.
#[inline]
#[must_use]
pub fn cgmath_to_glam(m: cgmath::Matrix4<f32>) -> Mat4 {
    let cols: [[f32; 4]; 4] = m.into();
    Mat4::from_cols_array_2d(&cols)
}

/// Refreshes `cache` cleanly from all ECS entities carrying [`LineRenderer`].
pub fn populate_line_read_cache(world: &World, cache: &mut LineReadCache) {
    cache.clear_lines();
    for (ent, line) in world.query::<(Entity, &LineRenderer)>().iter() {
        cache.push_snapshot_unsorted(ent.to_bits().get(), LineSnapshot::from_component(line));
    }
    cache.finish_populate();
}

fn recycle_points<T: 'static + Send>(pool: &mut ExtensionCommandQueue, mut buf: Vec<T>) {
    if buf.capacity() > 0 {
        buf.clear();
        pool.recycle_buffer(buf, MAX_RECYCLED_LINE_POINT_BUFFERS);
    }
}

/// Applies owned drained [`LineScriptCommand`] packets in exact FIFO order onto ECS
/// [`LineRenderer`], avoiding `Vec` clones on `SetPoints`, reusing `LineRenderer::points`
/// capacity on `SetPoints2D`, returning consumed backing `Vec`s into `recycle_pool` for
/// steady-state host reuse, executing `BakeToCollider2D` immediately, and queuing valid
/// `BakeToModel` jobs into `pending_bakes`.
pub fn apply_line_commands(
    world: &mut World,
    cmds: Vec<LineScriptCommand>,
    pending_bakes: &mut Vec<PendingLineBake>,
    recycle_pool: &mut ExtensionCommandQueue,
) -> usize {
    let mut applied = 0usize;
    for cmd in cmds {
        match cmd {
            LineScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.enabled = enabled)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetPoints {
                entity_bits,
                mut points,
            } => {
                let mut returned = None;
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            let incoming = std::mem::take(&mut points);
                            let old = std::mem::replace(&mut l.points, incoming);
                            if l.point_attributes.len() != l.points.len() {
                                l.point_attributes.clear();
                            }
                            l.bump_revision();
                            returned = Some(old);
                        })
                        .is_ok()
                {
                    applied += 1;
                }
                if let Some(old) = returned {
                    recycle_points(recycle_pool, old);
                } else {
                    recycle_points(recycle_pool, points);
                }
            }
            LineScriptCommand::SetPoints2D {
                entity_bits,
                points,
                z,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            l.points.clear();
                            l.points.reserve(points.len());
                            for &[x, y] in &points {
                                l.points.push([x, y, z]);
                            }
                            if l.point_attributes.len() != l.points.len() {
                                l.point_attributes.clear();
                            }
                            l.bump_revision();
                        })
                        .is_ok()
                {
                    applied += 1;
                }
                recycle_points(recycle_pool, points);
            }
            LineScriptCommand::SetPoint {
                entity_bits,
                index,
                point,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_point(index, point))
                        .ok()
                        .unwrap_or(false)
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetWidthMultiplier { entity_bits, width } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_width_multiplier(width))
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetUvScroll {
                entity_bits,
                scroll,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.uv_scroll = scroll)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetEmissiveIntensity {
                entity_bits,
                intensity,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.emissive_intensity = intensity)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetClosedLoop {
                entity_bits,
                closed,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_closed_loop(closed))
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetSorting {
                entity_bits,
                sorting_layer,
                order_in_layer,
            } => {
                if let Some(e) = Entity::from_bits(entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            if let Some(layer) = sorting_layer {
                                l.sorting_layer = layer;
                            }
                            if let Some(order) = order_in_layer {
                                l.order_in_layer = order;
                            }
                        })
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::BakeToModel {
                entity_bits,
                target_entity_bits,
            } => {
                if let (Some(source_entity), Some(target_entity)) = (
                    Entity::from_bits(entity_bits),
                    Entity::from_bits(target_entity_bits),
                ) && world.has::<LineRenderer>(source_entity)
                    && world.contains(target_entity)
                {
                    pending_bakes.push(PendingLineBake {
                        source_entity,
                        target_entity,
                    });
                    applied += 1;
                }
            }
            LineScriptCommand::BakeToCollider2D {
                entity_bits,
                tolerance,
            } => {
                let Some(e) = Entity::from_bits(entity_bits) else {
                    continue;
                };
                if let Ok(line) = world.get_cloned::<LineRenderer>(e) {
                    let wm = cgmath_to_glam(get_world_matrix(world, e));
                    if let Some(col) = bake_line_to_collider_2d_component(&line, wm, tolerance) {
                        let _ = world.insert_one(e, col);
                        applied += 1;
                    }
                }
            }
        }
    }
    applied
}

/// Builds a [`LineViewParams`] snapshot from `camera` and `viewport_height_px` for baking
/// `LineAlignment::View` ribbons without degenerating near vertical pitch angles.
#[must_use]
pub fn default_bake_view(camera: &ae_camera::Camera, viewport_height_px: u32) -> LineViewParams {
    let pos = Vec3::new(camera.position.x, camera.position.y, camera.position.z);
    let tgt = Vec3::new(camera.target.x, camera.target.y, camera.target.z);
    let forward = (tgt - pos).normalize_or(Vec3::NEG_Z);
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
        projection: match camera.mode {
            ae_camera::ProjectionMode::Orthographic => LineProjection::Orthographic {
                ortho_height: camera.ortho_scale.max(0.0001),
            },
            ae_camera::ProjectionMode::Perspective => LineProjection::Perspective {
                fov_y_rad: camera.fovy.to_radians().clamp(0.05, 3.0),
            },
        },
        directional_billboard: matches!(camera.mode, ae_camera::ProjectionMode::Orthographic),
    }
}

/// Executes all queued fire-and-forget `BakeToModel` jobs in target-local space against GPU
/// `AssetManager::models`, attaching refcounted `ModelId(handle)` and `BoundingRadius`.
///
/// Uses an empty `source_path` so ephemeral runtime-baked models never serialize dangling file
/// references into `.aeworld` saves; persistent disk baking uses
/// [`ae_scene::bake_line_to_model_persistent`].
pub fn flush_pending_line_model_bakes(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    camera: &ae_camera::Camera,
    viewport_height_px: u32,
    pending: &mut Vec<PendingLineBake>,
) -> usize {
    if pending.is_empty() {
        return 0;
    }
    let view = default_bake_view(camera, viewport_height_px);
    let mut baked_count = 0usize;
    for job in pending.drain(..) {
        if !world.contains(job.source_entity) || !world.contains(job.target_entity) {
            continue;
        }
        let Ok(line) = world.get_cloned::<LineRenderer>(job.source_entity) else {
            continue;
        };
        let src_wm = cgmath_to_glam(get_world_matrix(world, job.source_entity));
        let dst_wm = cgmath_to_glam(get_world_matrix(world, job.target_entity));
        let baked = bake_to_model_data_in_space(&line, src_wm, dst_wm, &view);
        let (alpha_mode, cutoff) = line_cooked_alpha_mode(&line);
        let Some(cooked) = baked_line_to_cooked_mesh_with_mode(&baked, alpha_mode, cutoff) else {
            continue;
        };
        let key = std::path::PathBuf::from(format!(
            "__runtime_baked_line_{:x}",
            job.target_entity.to_bits().get()
        ));
        asset_manager.model_path_map.remove(&key);
        if let Ok((handle, min, max)) =
            render_state.upload_cooked_mesh(asset_manager, key, "", &cooked)
        {
            replace_entity_model_refcounted(
                world,
                asset_manager,
                job.target_entity,
                handle,
                (min, max),
            );
            baked_count += 1;
        }
    }
    baked_count
}
