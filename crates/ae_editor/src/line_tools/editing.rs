// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Grid/surface snapping and Undo-safe control-point mutation helpers for `LineRenderer` editing
//! (continuous append, multi-point translate, and multi-point delete).

use ae_ecs::{Entity, World};
use ae_plugin_api::{GlobalTransform, LineRenderer, LineSpace, Position, Rotation, Scale};
use cgmath::{SquareMatrix, Vector4};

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

/// Raycasts `ray` against scene entity bounding boxes (excluding `ignore_entity`) to snap a line
/// control point onto a 3D surface.
///
/// Reuses [`intersect_model_aabb`] from `interactions::selection` to avoid duplicating OBB math.
#[must_use]
pub fn raycast_surface_point(
    world: &World,
    ray: &Ray,
    ignore_entity: Option<Entity>,
) -> Option<[f32; 3]> {
    let mut best_t: Option<f32> = None;
    let mut query = world.query::<(
        Entity,
        Option<&GlobalTransform>,
        Option<&Position>,
        Option<&Rotation>,
        Option<&Scale>,
        Option<&ae_plugin_api::BoundingBox>,
    )>();
    for (ent, gt, pos, rot, scale, bbox) in query.iter() {
        if ignore_entity == Some(ent) {
            continue;
        }
        let model = ae_transform::resolve_world_matrix(gt, pos, rot, scale);
        let (min, max) = bbox.map_or(([-0.5; 3], [0.5; 3]), |b| (b.min, b.max));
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
    let model = ae_transform::resolve_world_matrix(
        world.get_copied::<GlobalTransform>(entity).ok().as_ref(),
        world.get_copied::<Position>(entity).ok().as_ref(),
        world.get_copied::<Rotation>(entity).ok().as_ref(),
        world.get_copied::<Scale>(entity).ok().as_ref(),
    );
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
    editor.undo_stack.push(Command::Modify(entity, prop));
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

/// Translates all `selected_points` on `entity`'s `LineRenderer` by `world_delta` (with optional
/// grid snapping) and records one atomic Undo entry.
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
    let delta = if old_line.space == LineSpace::World {
        world_delta
    } else {
        let model = ae_transform::resolve_world_matrix(
            world.get_copied::<GlobalTransform>(entity).ok().as_ref(),
            world.get_copied::<Position>(entity).ok().as_ref(),
            world.get_copied::<Rotation>(entity).ok().as_ref(),
            world.get_copied::<Scale>(entity).ok().as_ref(),
        );
        let Some(inv) = model.invert() else {
            return false;
        };
        let d = inv * Vector4::new(world_delta[0], world_delta[1], world_delta[2], 0.0);
        [d.x, d.y, d.z]
    };
    let mut new_line = old_line.clone();
    let mut changed = false;
    for &idx in selected_points {
        if let Some(pt) = new_line.points.get_mut(idx) {
            let moved = [pt[0] + delta[0], pt[1] + delta[1], pt[2] + delta[2]];
            let next = grid_snap.map_or(moved, |g| snap_point_grid(moved, g));
            if next != *pt {
                *pt = next;
                changed = true;
            }
        }
    }
    if !changed {
        return false;
    }
    commit_line_change(world, editor, entity, &old_line, new_line)
}

/// Deletes all selected control points (in descending order) and records one atomic Undo entry.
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
    let mut sorted = selected_points.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut new_line = old_line.clone();
    let mut removed = 0usize;
    for idx in sorted.into_iter().rev() {
        if idx < new_line.points.len() {
            new_line.points.remove(idx);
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
