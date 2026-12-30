// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure ECS cache population, FIFO [`LineScriptCommand`] flush, and async fire-and-forget
//! `ModelId` / `Collider2D` bake executors.

use ae_ecs::{Entity, World};
use ae_line::{LineProjection, LineViewParams, bake_to_model_data};
use ae_plugin_api::{LineRenderer, ModelId};
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scene::{bake_line_to_collider_2d_component, baked_line_to_cooked_mesh};
use ae_scripting::{LineReadCache, LineScriptCommand, LineSnapshot};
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

fn cgmath_to_glam(m: cgmath::Matrix4<f32>) -> Mat4 {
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

/// Applies drained [`LineScriptCommand`] packets in exact FIFO order onto ECS [`LineRenderer`],
/// executing `BakeToCollider2D` immediately and queuing `BakeToModel` into `pending_bakes`.
pub fn apply_line_commands(
    world: &mut World,
    cmds: &[LineScriptCommand],
    pending_bakes: &mut Vec<PendingLineBake>,
) -> usize {
    let mut applied = 0usize;
    for cmd in cmds {
        match cmd {
            LineScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.enabled = *enabled)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetPoints {
                entity_bits,
                points,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_points(points.clone()))
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetPoints2D {
                entity_bits,
                points,
                z,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            let expanded: Vec<[f32; 3]> =
                                points.iter().map(|p| [p[0], p[1], *z]).collect();
                            l.set_points(expanded);
                        })
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetPoint {
                entity_bits,
                index,
                point,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            let _ = l.set_point(*index, *point);
                        })
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetWidthMultiplier { entity_bits, width } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_width_multiplier(*width))
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetUvScroll {
                entity_bits,
                scroll,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.uv_scroll = *scroll)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetEmissiveIntensity {
                entity_bits,
                intensity,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.emissive_intensity = *intensity)
                        .is_ok()
                {
                    applied += 1;
                }
            }
            LineScriptCommand::SetClosedLoop {
                entity_bits,
                closed,
            } => {
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| l.set_closed_loop(*closed))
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
                if let Some(e) = Entity::from_bits(*entity_bits)
                    && world
                        .mutate::<LineRenderer, _>(e, |l| {
                            if let Some(layer) = sorting_layer {
                                l.sorting_layer = *layer;
                            }
                            if let Some(order) = order_in_layer {
                                l.order_in_layer = *order;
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
                    Entity::from_bits(*entity_bits),
                    Entity::from_bits(*target_entity_bits),
                ) {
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
                let Some(e) = Entity::from_bits(*entity_bits) else {
                    continue;
                };
                let line_snap = world.get_cloned::<LineRenderer>(e).ok();
                if let Some(line) = line_snap {
                    let wm = cgmath_to_glam(get_world_matrix(world, e));
                    if let Some(col) = bake_line_to_collider_2d_component(&line, wm, *tolerance) {
                        let _ = world.insert_one(e, col);
                        applied += 1;
                    }
                }
            }
        }
    }
    applied
}

fn default_bake_view(camera: &ae_camera::Camera) -> LineViewParams {
    let pos = Vec3::new(camera.position.x, camera.position.y, camera.position.z);
    let tgt = Vec3::new(camera.target.x, camera.target.y, camera.target.z);
    let forward = (tgt - pos).normalize_or(Vec3::NEG_Z);
    LineViewParams {
        camera_pos: pos,
        camera_forward: forward,
        camera_up: Vec3::Y,
        viewport_height_px: 1080.0,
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

/// Executes all queued fire-and-forget `BakeToModel` jobs against GPU `AssetManager::models`,
/// attaching `ModelId(handle)` onto each target entity.
pub fn flush_pending_line_model_bakes(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    camera: &ae_camera::Camera,
    pending: &mut Vec<PendingLineBake>,
) -> usize {
    if pending.is_empty() {
        return 0;
    }
    let view = default_bake_view(camera);
    let mut baked_count = 0usize;
    for job in pending.drain(..) {
        if !world.contains(job.source_entity) || !world.contains(job.target_entity) {
            continue;
        }
        let Ok(line) = world.get_cloned::<LineRenderer>(job.source_entity) else {
            continue;
        };
        let wm = cgmath_to_glam(get_world_matrix(world, job.source_entity));
        let baked = bake_to_model_data(&line, wm, &view);
        let Some(cooked) = baked_line_to_cooked_mesh(&baked) else {
            continue;
        };
        let vpath = format!(
            "BakedLines/runtime_{:x}.aemesh",
            job.target_entity.to_bits().get()
        );
        let canon = std::path::PathBuf::from(&vpath);
        if let Some(prev) = asset_manager.model_path_map.remove(&canon) {
            asset_manager.models.remove(prev);
        }
        if let Ok((handle, _, _)) =
            render_state.upload_cooked_mesh(asset_manager, canon, &vpath, &cooked)
        {
            let _ = world.insert_one(job.target_entity, ModelId(handle));
            baked_count += 1;
        }
    }
    baked_count
}
