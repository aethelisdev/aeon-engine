// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive control-point sanitization for ribbon tessellation and simplification.
//!
//! Filters non-finite (`NaN`/`±Infinity`) coordinates and collapses consecutive coincident
//! samples (`dist_sq < MIN_POINT_DIST_SQ`) directly into caller-owned scratch storage.

use crate::types::LineAabb;
use ae_plugin_api::LineSpace;
use glam::{Mat4, Vec3};

/// Minimum squared distance between consecutive points before collapsing duplicates.
pub const MIN_POINT_DIST_SQ: f32 = 1e-10;

/// Returns `true` when the upper-3×3 basis columns of `m` have non-uniform scale magnitudes.
///
/// Used to detect `LineSpace::Local` entities with `!scale_width_with_transform` that cannot
/// rely purely on a rigid/uniform GPU `model_matrix` without distorting ribbon thickness.
#[inline]
#[must_use]
pub fn has_non_uniform_scale(m: Mat4) -> bool {
    let sx = m.x_axis.truncate().length();
    let sy = m.y_axis.truncate().length();
    let sz = m.z_axis.truncate().length();
    if !sx.is_finite() || !sy.is_finite() || !sz.is_finite() {
        return true;
    }
    let max_s = sx.max(sy).max(sz).max(1e-6);
    let tol = 1e-4 * max_s;
    (sx - sy).abs() > tol || (sy - sz).abs() > tol || (sx - sz).abs() > tol
}

/// Returns `true` when a static ribbon can be tessellated once in local space and transformed
/// entirely on the GPU via `LineDrawUniform::model_matrix`.
///
/// Moving, rotating, and uniformly-scaled `LineSpace::Local` ribbons stay cache-resident with
/// `0.00 ms` CPU tessellation and `0 B` vertex/index upload. Only non-uniformly scaled `Local`
/// ribbons with `scale_width_with_transform == false` fall back to world-space CPU baking so
/// thickness remains physically uniform.
#[inline]
#[must_use]
pub fn can_use_gpu_local_transform(
    space: LineSpace,
    world_matrix: Mat4,
    scale_width_with_transform: bool,
) -> bool {
    if !matches!(space, LineSpace::Local) {
        return false;
    }
    let det = glam::Mat3::from_mat4(world_matrix).determinant();
    if !det.is_finite() || det <= 0.0 {
        // Mirrored (det < 0) or singular matrices fall back to CPU world-space baking so
        // ribbon winding, normals, and tangent handedness stay exact.
        return false;
    }
    scale_width_with_transform || !has_non_uniform_scale(world_matrix)
}

/// Transforms a local-space [`LineAabb`] into a conservative world-space bounding box by
/// projecting all 8 corners through `world_matrix` (zero allocations, constant time).
#[must_use]
pub fn transform_aabb(aabb: LineAabb, world_matrix: Mat4) -> LineAabb {
    if !aabb.is_valid() {
        return LineAabb::EMPTY;
    }
    let mut out = LineAabb::EMPTY;
    let xs = [aabb.min.x, aabb.max.x];
    let ys = [aabb.min.y, aabb.max.y];
    let zs = [aabb.min.z, aabb.max.z];
    for x in xs {
        for y in ys {
            for z in zs {
                let p = world_matrix.transform_point3(Vec3::new(x, y, z));
                if p.is_finite() {
                    out.include_sphere(p, 0.0);
                }
            }
        }
    }
    out
}

/// Transforms, filters non-finite entries, and deduplicates consecutive control points into `out`.
///
/// When `closed_loop` is `true`, a trailing point coincident with the first point is also
/// removed so closing-loop subdivision and UV-seam duplication operate on unique vertices.
pub fn sanitize_control_points(
    raw: &[[f32; 3]],
    space: LineSpace,
    world_matrix: Mat4,
    closed_loop: bool,
    out: &mut Vec<Vec3>,
) {
    let mut ignored = Vec::new();
    sanitize_control_points_with_indices(raw, space, world_matrix, closed_loop, out, &mut ignored);
}

/// Same as [`sanitize_control_points`] but also records the original `raw` index for each
/// surviving point so parallel `point_attributes` never shift after dropping `NaN` or duplicates.
pub fn sanitize_control_points_with_indices(
    raw: &[[f32; 3]],
    space: LineSpace,
    world_matrix: Mat4,
    closed_loop: bool,
    out: &mut Vec<Vec3>,
    out_src_indices: &mut Vec<usize>,
) {
    out.clear();
    out_src_indices.clear();
    let transform = matches!(space, LineSpace::Local);
    for (orig_idx, p) in raw.iter().enumerate() {
        let local = Vec3::new(p[0], p[1], p[2]);
        if !local.is_finite() {
            continue;
        }
        let world = if transform {
            world_matrix.transform_point3(local)
        } else {
            local
        };
        if !world.is_finite() {
            continue;
        }
        if out
            .last()
            .is_some_and(|prev| prev.distance_squared(world) < MIN_POINT_DIST_SQ)
        {
            continue;
        }
        out.push(world);
        out_src_indices.push(orig_idx);
    }

    if closed_loop {
        while out.len() > 2 && out[0].distance_squared(out[out.len() - 1]) < MIN_POINT_DIST_SQ {
            out.pop();
            out_src_indices.pop();
        }
    }
}
