// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Grid/surface snapping and Undo-safe control-point mutation helpers for `LineRenderer` editing
//! (continuous append, multi-point translate, and multi-point delete).

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    BoundingBox, Collider, Collider2D, GlobalTransform, Hidden, LineRenderer, LineSpace, ModelId,
    Position, Rotation, Scale, Shape, SpriteRenderer, TransformDirty,
};
use cgmath::{SquareMatrix, Vector4};

use super::picking::{resolve_fresh_world_matrix, transform_point};
use crate::editor_state::EditorState;
use crate::interactions::selection::intersect_model_aabb;
use crate::picking::Ray;
use crate::undo_redo::{Command, Property};

/// Snaps `point` to the nearest multiple of `grid_size` on all 3 axes.
///
/// Leaves `point` unchanged when `grid_size <= 0.0` or non-finite inputs are supplied.
#[inline]
#[must_use]
pub fn snap_point_grid(point: [f32; 3], grid_size: f32) -> [f32; 3] {
    if !grid_size.is_finite() || grid_size <= 1e-6 {
        return point;
    }
    [
        if point[0].is_finite() {
            (point[0] / grid_size).round() * grid_size
        } else {
            0.0
        },
        if point[1].is_finite() {
            (point[1] / grid_size).round() * grid_size
        } else {
            0.0
        },
        if point[2].is_finite() {
            (point[2] / grid_size).round() * grid_size
        } else {
            0.0
        },
    ]
}

type SurfaceQuery<'a> = (
    Entity,
    Option<&'a GlobalTransform>,
    Option<&'a TransformDirty>,
    Option<&'a Position>,
    Option<&'a Rotation>,
    Option<&'a Scale>,
    Option<&'a BoundingBox>,
    Option<&'a Hidden>,
    Option<&'a LineRenderer>,
);

/// Raycasts `ray` against visible geometry-carrying entities (excluding `ignore_entity`,
/// `Hidden`, `LineRenderer`, and transformless tag/settings entities) to snap a line control point
/// onto a 3D surface.
///
/// Reuses [`intersect_model_aabb`] from `interactions::selection` and ignores stale
/// `GlobalTransform` matrices when `TransformDirty` is present.
#[must_use]
pub fn raycast_surface_point(
    world: &World,
    ray: &Ray,
    ignore_entity: Option<Entity>,
) -> Option<[f32; 3]> {
    let mut best_t: Option<f32> = None;
    let mut query = world.query::<SurfaceQuery<'_>>();
    for (ent, gt, dirty, pos, rot, scale, bbox, hidden, line) in query.iter() {
        if ignore_entity == Some(ent) || hidden.is_some() || line.is_some() {
            continue;
        }
        let has_geom = bbox.is_some()
            || world.has::<ModelId>(ent)
            || world.has::<Shape>(ent)
            || world.has::<Collider>(ent)
            || world.has::<Collider2D>(ent)
            || world.has::<SpriteRenderer>(ent);
        let gt_valid = gt.filter(|_| dirty.is_none());
        if !has_geom || (pos.is_none() && gt_valid.is_none()) {
            continue;
        }
        let model = ae_transform::resolve_world_matrix(gt_valid, pos, rot, scale);
        let (min, max) = crate::interactions::selection::entity_local_bounds(
            bbox,
            world.get_copied::<Shape>(ent).ok().as_ref(),
            world.get_copied::<Collider>(ent).ok().as_ref(),
            world.get_cloned::<Collider2D>(ent).ok().as_ref(),
        );
        if let Some(t) = intersect_model_aabb(ray, model, min, max)
            && best_t.is_none_or(|cur| t < cur)
        {
            best_t = Some(t);
        }
    }
    best_t.map(|t| {
        let hit = ray.origin + ray.direction * t;
        [hit.x, hit.y, hit.z]
    })
}

fn world_to_line_space(
    world: &World,
    entity: Entity,
    line: &LineRenderer,
    world_pt: [f32; 3],
) -> Option<[f32; 3]> {
    if line.space == LineSpace::World {
        return Some(world_pt);
    }
    let model = resolve_fresh_world_matrix(world, entity);
    let inv = model.invert()?;
    let local = inv * Vector4::new(world_pt[0], world_pt[1], world_pt[2], 1.0);
    if local.x.is_finite() && local.y.is_finite() && local.z.is_finite() {
        Some([local.x, local.y, local.z])
    } else {
        None
    }
}

pub(crate) fn commit_line_change(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    old_line: &LineRenderer,
    mut new_line: LineRenderer,
) -> bool {
    new_line.bump_revision();
    let Ok(prop) = Property::from_component(old_line, &new_line) else {
        return false;
    };
    if world.insert_one(entity, new_line).is_err() {
        return false;
    }
    crate::history::push_undo(editor, Command::Modify(entity, prop));
    editor.redo_stack.clear();
    true
}

/// Appends one world-space point to `entity`'s `LineRenderer` (converting to local space if
/// `line.space == LineSpace::Local`) and pushes an Undo record.
pub fn append_point_with_undo(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    world_point: [f32; 3],
) -> bool {
    if !world_point[0].is_finite() || !world_point[1].is_finite() || !world_point[2].is_finite() {
        return false;
    }
    let Ok(old_line) = world.get_cloned::<LineRenderer>(entity) else {
        return false;
    };
    let Some(pt) = world_to_line_space(world, entity, &old_line, world_point) else {
        return false;
    };
    let mut new_line = old_line.clone();
    new_line.points.push(pt);
    commit_line_change(world, editor, entity, &old_line, new_line)
}

/// Translates all `selected_points` on `entity`'s `LineRenderer` by `world_delta`, applying
/// optional grid snapping in **world space** for both `Local` and `World` lines, and records one
/// atomic Undo entry.
pub fn move_selected_points_with_undo(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    selected_points: &[usize],
    world_delta: [f32; 3],
    grid_snap: Option<f32>,
) -> bool {
    if selected_points.is_empty()
        || !world_delta[0].is_finite()
        || !world_delta[1].is_finite()
        || !world_delta[2].is_finite()
    {
        return false;
    }
    let Ok(old_line) = world.get_cloned::<LineRenderer>(entity) else {
        return false;
    };
    let (model, inv) = if old_line.space == LineSpace::World {
        (None, None)
    } else {
        let m = resolve_fresh_world_matrix(world, entity);
        let Some(inv_m) = m.invert() else {
            return false;
        };
        (Some(m), Some(inv_m))
    };

    let mut new_line = old_line.clone();
    let mut changed = false;
    for &idx in selected_points {
        let Some(pt) = new_line.points.get_mut(idx) else {
            continue;
        };
        let world_pt = model.as_ref().map_or(*pt, |m| transform_point(m, *pt));
        let moved_world = [
            world_pt[0] + world_delta[0],
            world_pt[1] + world_delta[1],
            world_pt[2] + world_delta[2],
        ];
        let snapped_world = grid_snap.map_or(moved_world, |g| snap_point_grid(moved_world, g));
        let next = if let Some(inv_m) = inv.as_ref() {
            let v =
                *inv_m * Vector4::new(snapped_world[0], snapped_world[1], snapped_world[2], 1.0);
            if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
                continue;
            }
            [v.x, v.y, v.z]
        } else {
            snapped_world
        };
        if next != *pt {
            *pt = next;
            changed = true;
        }
    }
    if !changed {
        return false;
    }
    commit_line_change(world, editor, entity, &old_line, new_line)
}

/// Commits an already-previewed drag replacement (`old_points` → current `LineRenderer::points`)
/// as a single atomic Undo entry.
pub fn commit_drag_points_with_undo(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    original_points: &[[f32; 3]],
) -> bool {
    let Ok(new_line) = world.get_cloned::<LineRenderer>(entity) else {
        return false;
    };
    if new_line.points == original_points {
        return false;
    }
    let mut old_line = new_line.clone();
    old_line.points = original_points.to_vec();
    commit_line_change(world, editor, entity, &old_line, new_line)
}

/// Deletes selected control points (in descending order) and records one atomic Undo entry.
///
/// Enforces a minimum of 3 remaining vertices when `closed_loop` is enabled so closed ribbons
/// never collapse into degenerate geometry.
pub fn delete_selected_points_with_undo(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    selected_points: &[usize],
) -> usize {
    if selected_points.is_empty() {
        return 0;
    }
    let Ok(old_line) = world.get_cloned::<LineRenderer>(entity) else {
        return 0;
    };
    let min_keep = if old_line.closed_loop { 3 } else { 0 };
    let mut sorted = selected_points.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut new_line = old_line.clone();
    let mut removed = 0usize;
    for idx in sorted.into_iter().rev() {
        if new_line.points.len() <= min_keep {
            break;
        }
        if idx < new_line.points.len() {
            new_line.points.remove(idx);
            if idx < new_line.point_attributes.len() {
                new_line.point_attributes.remove(idx);
            }
            removed += 1;
        }
    }
    if removed == 0 {
        return 0;
    }
    if commit_line_change(world, editor, entity, &old_line, new_line) {
        removed
    } else {
        0
    }
}
