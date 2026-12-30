// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 3D Ramer-Douglas-Peucker simplification preview index computation and Undo-safe commit.

use ae_ecs::{Entity, World};
use ae_plugin_api::LineRenderer;

use crate::editor_state::EditorState;

fn point_to_segment_distance(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let len_sq = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len_sq > 1e-12 {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = p[0] - (a[0] + ab[0] * t);
    let dy = p[1] - (a[1] + ab[1] * t);
    let dz = p[2] - (a[2] + ab[2] * t);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn rdp_mark_keep(points: &[[f32; 3]], start: usize, end: usize, tol: f32, keep: &mut [bool]) {
    if end <= start + 1 {
        return;
    }
    let mut max_dist = -1.0_f32;
    let mut max_idx = start;
    for (idx, &p) in points.iter().enumerate().take(end).skip(start + 1) {
        let d = point_to_segment_distance(p, points[start], points[end]);
        if d > max_dist {
            max_dist = d;
            max_idx = idx;
        }
    }
    if max_dist > tol && max_idx > start && max_idx < end {
        keep[max_idx] = true;
        rdp_mark_keep(points, start, max_idx, tol, keep);
        rdp_mark_keep(points, max_idx, end, tol, keep);
    }
}

/// Computes sorted control-point indices that would be removed by 3D Ramer-Douglas-Peucker
/// simplification at `tolerance` world units.
///
/// Preserves endpoints on open lines and ensures at least 3 vertices survive on closed loops.
/// Returns an empty list for non-finite/negative tolerances or lines with `<= 2` points.
#[must_use]
pub fn compute_simplify_removed_indices(
    points: &[[f32; 3]],
    closed_loop: bool,
    tolerance: f32,
) -> Vec<usize> {
    if !tolerance.is_finite() || tolerance <= 0.0 || points.len() <= 2 {
        return Vec::new();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    rdp_mark_keep(points, 0, points.len() - 1, tolerance, &mut keep);

    if closed_loop && keep.iter().filter(|&&k| k).count() < 3 && points.len() >= 3 {
        let mid = points.len() / 2;
        keep[mid] = true;
    }
    keep.into_iter()
        .enumerate()
        .filter_map(|(i, k)| (!k).then_some(i))
        .collect()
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
        }
    }
    super::editing::commit_line_change(world, editor, entity, &old_line, new_line)
        .then_some(removed.len())
}
