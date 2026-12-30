// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive control-point sanitization for ribbon tessellation and simplification.
//!
//! Filters non-finite (`NaN`/`±Infinity`) coordinates and collapses consecutive coincident
//! samples (`dist_sq < MIN_POINT_DIST_SQ`) directly into caller-owned scratch storage.

use crate::types::LineAabb;
use ae_plugin_api::{LineAlignment, LineSpace};
use glam::{Mat4, Vec3};

/// Minimum squared distance between consecutive points before collapsing duplicates.
pub const MIN_POINT_DIST_SQ: f32 = 1e-10;

/// Returns `true` when the upper-3×3 basis columns of `m` have non-uniform scale magnitudes
/// or contain non-orthogonal shear.
///
/// Used to detect `LineSpace::Local` entities that cannot rely purely on a rigid/uniform GPU
/// `model_matrix` without distorting ribbon thickness or frame normals.
#[inline]
#[must_use]
pub fn has_non_uniform_scale(m: Mat4) -> bool {
    let cx = m.x_axis.truncate();
    let cy = m.y_axis.truncate();
    let cz = m.z_axis.truncate();
    let sx = cx.length();
    let sy = cy.length();
    let sz = cz.length();
    if !sx.is_finite()
        || !sy.is_finite()
        || !sz.is_finite()
        || sx <= 1e-6
        || sy <= 1e-6
        || sz <= 1e-6
    {
        return true;
    }
    let max_s = sx.max(sy).max(sz);
    let tol = 1e-4 * max_s;
    if (sx - sy).abs() > tol || (sy - sz).abs() > tol || (sx - sz).abs() > tol {
        return true;
    }
    // Reject equal-column-length shear matrices so ribbon width/normals never distort on GPU.
    let ux = cx / sx;
    let uy = cy / sy;
    let uz = cz / sz;
    ux.dot(uy).abs() > 1e-3 || uy.dot(uz).abs() > 1e-3 || ux.dot(uz).abs() > 1e-3
}

/// Returns `true` when a static ribbon can be tessellated once in local space and transformed
/// entirely on the GPU via `LineDrawUniform::model_matrix`.
///
/// Moving, rotating, and uniformly-scaled `LineSpace::Local` ribbons stay cache-resident with
/// `0.00 ms` CPU tessellation and `0 B` vertex/index upload. Non-uniformly scaled, sheared,
/// mirrored, or singular matrices fall back to CPU world-space baking so width, winding, and
/// handedness stay consistent between static GPU-local and dynamic/mirrored CPU paths.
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
        return false;
    }
    if has_non_uniform_scale(world_matrix) {
        return false;
    }
    if !scale_width_with_transform {
        let sx = world_matrix.x_axis.truncate().length();
        if (sx - 1.0).abs() > 1e-3 {
            return false;
        }
    }
    true
}

/// Returns `true` when a static ribbon can be tessellated once in local space and transformed
/// entirely on the GPU via `LineDrawUniform::model_matrix` while preserving world-space
/// [`LineAlignment::FixedNormal`] / [`LineAlignment::ParallelTransport`] normals.
///
/// Rotating entities using world-space fixed normals fall back to CPU world-space baking so
/// the normal never rotates erroneously with the entity.
#[inline]
#[must_use]
pub fn can_use_gpu_local_transform_aligned(
    space: LineSpace,
    alignment: LineAlignment,
    world_matrix: Mat4,
    scale_width_with_transform: bool,
) -> bool {
    if !can_use_gpu_local_transform(space, world_matrix, scale_width_with_transform) {
        return false;
    }
    if matches!(
        alignment,
        LineAlignment::FixedNormal(_) | LineAlignment::ParallelTransport { .. }
    ) {
        let sx = world_matrix.x_axis.truncate().length();
        let sy = world_matrix.y_axis.truncate().length();
        let sz = world_matrix.z_axis.truncate().length();
        let rx = world_matrix.x_axis.truncate() / sx;
        let ry = world_matrix.y_axis.truncate() / sy;
        let rz = world_matrix.z_axis.truncate() / sz;
        return (rx - Vec3::X).length_squared() < 1e-6
            && (ry - Vec3::Y).length_squared() < 1e-6
            && (rz - Vec3::Z).length_squared() < 1e-6;
    }
    true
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
    let transform = matches!(space, LineSpace::Local) && world_matrix != Mat4::IDENTITY;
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
