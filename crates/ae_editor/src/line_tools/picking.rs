// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Ray-segment distance picking, `LineRenderer` entity selection, control-point picking, and
//! screen-space marquee box selection.

use ae_ecs::{Entity, World};
use ae_plugin_api::{GlobalTransform, Hidden, LineRenderer, LineSpace, Position, Rotation, Scale};
use cgmath::{Matrix4, Point3, Vector3, Vector4};

use crate::picking::Ray;

/// Transforms a point by a `cgmath::Matrix4<f32>`.
#[inline]
pub(crate) fn transform_point(m: &Matrix4<f32>, p: [f32; 3]) -> [f32; 3] {
    let v = *m * Vector4::new(p[0], p[1], p[2], 1.0);
    [v.x, v.y, v.z]
}

/// Computes world-space coordinates for all control points of `line` on `entity`.
#[must_use]
pub fn world_points_for_line(world: &World, entity: Entity, line: &LineRenderer) -> Vec<[f32; 3]> {
    if line.space == LineSpace::World {
        return line.points.clone();
    }
    let m = ae_transform::resolve_world_matrix(
        world.get_copied::<GlobalTransform>(entity).ok().as_ref(),
        world.get_copied::<Position>(entity).ok().as_ref(),
        world.get_copied::<Rotation>(entity).ok().as_ref(),
        world.get_copied::<Scale>(entity).ok().as_ref(),
    );
    line.points
        .iter()
        .map(|&p| transform_point(&m, p))
        .collect()
}

/// Computes the closest approach between `ray` (`t ∈ [0, max_dist]`) and segment `[a, b]`.
///
/// Returns `Some((ray_t, distance))`, handling parallel rays and degenerate zero-length segments
/// safely without `NaN` or division by zero.
#[must_use]
pub fn ray_segment_distance(ray: &Ray, a: [f32; 3], b: [f32; 3]) -> Option<(f32, f32)> {
    let ro = Vector3::new(ray.origin.x, ray.origin.y, ray.origin.z);
    let rd = ray.direction;
    let va = Vector3::new(a[0], a[1], a[2]);
    let vb = Vector3::new(b[0], b[1], b[2]);
    let ab = vb - va;
    if !ro.x.is_finite()
        || !rd.x.is_finite()
        || !va.x.is_finite()
        || !vb.x.is_finite()
        || !ray.max_dist.is_finite()
    {
        return None;
    }

    let r = ro - va;
    let seg_len_sq = ab.x * ab.x + ab.y * ab.y + ab.z * ab.z;
    let rd_len_sq = rd.x * rd.x + rd.y * rd.y + rd.z * rd.z;
    if rd_len_sq <= 1e-12 {
        return None;
    }
    let f = ab.x * r.x + ab.y * r.y + ab.z * r.z;
    let (ray_t, seg_s) = if seg_len_sq <= 1e-12 {
        let c = rd.x * r.x + rd.y * r.y + rd.z * r.z;
        ((-c / rd_len_sq).clamp(0.0, ray.max_dist), 0.0)
    } else {
        let c = rd.x * r.x + rd.y * r.y + rd.z * r.z;
        let b_dot = rd.x * ab.x + rd.y * ab.y + rd.z * ab.z;
        let denom = rd_len_sq * seg_len_sq - b_dot * b_dot;
        let s = if denom.abs() > 1e-12 {
            ((b_dot * c - f * rd_len_sq) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let t = ((b_dot * s - c) / rd_len_sq).clamp(0.0, ray.max_dist);
        let s_ref = ((b_dot * t + f) / seg_len_sq).clamp(0.0, 1.0);
        let t_ref = ((b_dot * s_ref - c) / rd_len_sq).clamp(0.0, ray.max_dist);
        (t_ref, s_ref)
    };

    let p_ray = ro + rd * ray_t;
    let p_seg = va + ab * seg_s;
    let d = p_ray - p_seg;
    let dist = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
    if dist.is_finite() {
        Some((ray_t, dist))
    } else {
        None
    }
}

/// Picks the closest visible, enabled `LineRenderer` entity intersected by `ray`.
///
/// Considers both `world_pick_radius` and the line's `width_multiplier * 0.5`, and checks the
/// closing segment when `closed_loop` is enabled.
#[must_use]
pub fn pick_line_entity(world: &World, ray: &Ray, world_pick_radius: f32) -> Option<(Entity, f32)> {
    let base_radius = if world_pick_radius.is_finite() {
        world_pick_radius.max(0.01)
    } else {
        0.15
    };
    let mut best: Option<(Entity, f32)> = None;
    for (ent, line) in world.query::<(Entity, &LineRenderer)>().iter() {
        if !line.enabled || world.has::<Hidden>(ent) || line.points.len() < 2 {
            continue;
        }
        let radius = base_radius.max(line.width_multiplier.max(0.0) * 0.5);
        let pts = world_points_for_line(world, ent, line);
        let seg_count = if line.closed_loop && pts.len() >= 3 {
            pts.len()
        } else {
            pts.len() - 1
        };
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            if let Some((t, dist)) = ray_segment_distance(ray, a, b)
                && dist <= radius
                && best.is_none_or(|(_, best_t)| t < best_t)
            {
                best = Some((ent, t));
            }
        }
    }
    best
}

/// Picks the nearest control-point index in `world_points` within `pick_radius` of `ray`.
#[must_use]
pub fn pick_line_point(world_points: &[[f32; 3]], ray: &Ray, pick_radius: f32) -> Option<usize> {
    if !pick_radius.is_finite() || pick_radius <= 0.0 {
        return None;
    }
    let mut best: Option<(usize, f32, f32)> = None;
    for (idx, &p) in world_points.iter().enumerate() {
        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
            continue;
        }
        let center = Point3::new(p[0], p[1], p[2]);
        let oc = center - ray.origin;
        let t = (oc.x * ray.direction.x + oc.y * ray.direction.y + oc.z * ray.direction.z)
            .clamp(0.0, ray.max_dist);
        let closest = ray.origin + ray.direction * t;
        let dx = closest.x - p[0];
        let dy = closest.y - p[1];
        let dz = closest.z - p[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist <= pick_radius
            && best.is_none_or(|(_, best_dist, best_t)| {
                dist < best_dist || ((dist - best_dist).abs() < 1e-4 && t < best_t)
            })
        {
            best = Some((idx, dist, t));
        }
    }
    best.map(|(idx, _, _)| idx)
}

/// Projects a 3D world-space point into local viewport pixel coordinates `[0..w, 0..h]`.
///
/// Returns `None` for points behind the camera (`w <= 1e-6`) or degenerate viewports.
#[must_use]
pub fn project_point_to_screen(
    point: [f32; 3],
    vp: &Matrix4<f32>,
    viewport_size: (f32, f32),
) -> Option<[f32; 2]> {
    if viewport_size.0 <= 1e-4 || viewport_size.1 <= 1e-4 {
        return None;
    }
    let clip = *vp * Vector4::new(point[0], point[1], point[2], 1.0);
    if !clip.w.is_finite() || clip.w <= 1e-6 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    if !ndc_x.is_finite() || !ndc_y.is_finite() {
        return None;
    }
    Some([
        (ndc_x * 0.5 + 0.5) * viewport_size.0,
        (0.5 - ndc_y * 0.5) * viewport_size.1,
    ])
}

/// Returns sorted control-point indices projecting inside the screen-space box spanned by
/// `corner_a` and `corner_b` (order-independent / inverted-drag safe).
#[must_use]
pub fn select_points_in_screen_box(
    world_points: &[[f32; 3]],
    corner_a: [f32; 2],
    corner_b: [f32; 2],
    vp: &Matrix4<f32>,
    viewport_size: (f32, f32),
) -> Vec<usize> {
    if !corner_a[0].is_finite()
        || !corner_a[1].is_finite()
        || !corner_b[0].is_finite()
        || !corner_b[1].is_finite()
    {
        return Vec::new();
    }
    let min_x = corner_a[0].min(corner_b[0]);
    let max_x = corner_a[0].max(corner_b[0]);
    let min_y = corner_a[1].min(corner_b[1]);
    let max_y = corner_a[1].max(corner_b[1]);
    world_points
        .iter()
        .enumerate()
        .filter_map(|(idx, &p)| {
            let [sx, sy] = project_point_to_screen(p, vp, viewport_size)?;
            (sx >= min_x && sx <= max_x && sy >= min_y && sy <= max_y).then_some(idx)
        })
        .collect()
}
