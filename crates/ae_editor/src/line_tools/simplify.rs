// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 3D Ramer-Douglas-Peucker simplification preview index computation (delegating to
//! [`ae_line::spline::simplify_polyline_removed_indices`]) and Undo-safe commit.

use ae_ecs::{Entity, World};
use ae_plugin_api::LineRenderer;

use crate::editor_state::EditorState;

/// Computes sorted control-point indices that would be removed by iterative 3D
/// Ramer-Douglas-Peucker simplification at `tolerance` units.
///
/// Reuses [`ae_line::spline::simplify_polyline_removed_indices`] as the single source of truth.
#[inline]
#[must_use]
pub fn compute_simplify_removed_indices(
    points: &[[f32; 3]],
    closed_loop: bool,
    tolerance: f32,
) -> Vec<usize> {
    ae_line::spline::simplify_polyline_removed_indices(points, closed_loop, tolerance)
}

/// Commits 3D line simplification onto `entity` with a full `Property::Component` Undo record.
///
/// Returns `Some(removed_count)` when at least one control point was removed, or `None` when
/// no points qualified or the entity lacks a `LineRenderer`.
pub fn apply_simplify_with_undo(
    world: &mut World,
    editor: &mut EditorState,
    entity: Entity,
    tolerance: f32,
) -> Option<usize> {
    let old_line = world.get_cloned::<LineRenderer>(entity).ok()?;
    let removed =
        compute_simplify_removed_indices(&old_line.points, old_line.closed_loop, tolerance);
    if removed.is_empty() {
        return None;
    }
    let mut new_line = old_line.clone();
    for &idx in removed.iter().rev() {
        if idx < new_line.points.len() {
            new_line.points.remove(idx);
            if idx < new_line.point_attributes.len() {
                new_line.point_attributes.remove(idx);
            }
        }
    }
    super::editing::commit_line_change(world, editor, entity, &old_line, new_line)
        .then_some(removed.len())
}
