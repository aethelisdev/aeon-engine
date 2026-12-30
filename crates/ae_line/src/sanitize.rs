// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive control-point sanitization for ribbon tessellation and simplification.
//!
//! Filters non-finite (`NaN`/`±Infinity`) coordinates and collapses consecutive coincident
//! samples (`dist_sq < MIN_POINT_DIST_SQ`) directly into caller-owned scratch storage.

use ae_plugin_api::LineSpace;
use glam::{Mat4, Vec3};

/// Minimum squared distance between consecutive points before collapsing duplicates.
pub const MIN_POINT_DIST_SQ: f32 = 1e-10;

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
    out.clear();
    let transform = matches!(space, LineSpace::Local);
    for p in raw {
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
    }

    if closed_loop {
        while out.len() > 2 && out[0].distance_squared(out[out.len() - 1]) < MIN_POINT_DIST_SQ {
            out.pop();
        }
    }
}
