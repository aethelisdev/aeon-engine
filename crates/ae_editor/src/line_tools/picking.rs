// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Ray-segment distance picking, `LineRenderer` entity selection, control-point picking,
//! screen-space unprojection, and marquee box selection.

use ae_ecs::{Entity, World};
use ae_line::spline::catmull_rom_subdivide;
use ae_plugin_api::{
    GlobalTransform, Hidden, LineRenderer, LineSpace, LineSubdivision, Position, Rotation, Scale,
    TransformDirty,
};
use ae_transform::glam::Vec3 as GlamVec3;
use cgmath::{Matrix4, Point3, SquareMatrix, Vector3, Vector4};

use crate::picking::Ray;

#[inline]
fn vec3_finite(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

/// Resolves an entity's world matrix while ignoring stale `GlobalTransform` when `TransformDirty`
/// is present, walking the ancestor `Parent` chain so child lines retain parent transforms.
#[inline]
#[must_use]
pub fn resolve_fresh_world_matrix(world: &World, entity: Entity) -> Matrix4<f32> {
    let dirty = world.has::<TransformDirty>(entity);
    if !dirty && let Ok(gt) = world.get_copied::<GlobalTransform>(entity) {
        return gt.0;
    }
    let mut local_chain = [entity; 32];
    let mut depth = 0usize;
    let mut cur = Some(entity);
    let mut root_base: Option<Matrix4<f32>> = None;
    while let Some(node) = cur {
        if depth >= local_chain.len() {
            break;
        }
        if node != entity
            && !world.has::<TransformDirty>(node)
            && let Ok(gt) = world.get_copied::<GlobalTransform>(node)
        {
            root_base = Some(gt.0);
            break;
        }
        local_chain[depth] = node;
        depth += 1;
        cur = world
            .get_copied::<ae_plugin_api::Parent>(node)
            .ok()
            .map(|p| p.0);
    }
    let mut acc = root_base.unwrap_or_else(cgmath::SquareMatrix::identity);
    for &node in local_chain[..depth].iter().rev() {
        let local = ae_transform::resolve_world_matrix(
            None,
            world.get_copied::<Position>(node).ok().as_ref(),
            world.get_copied::<Rotation>(node).ok().as_ref(),
            world.get_copied::<Scale>(node).ok().as_ref(),
        );
        acc = acc * local;
    }
    acc
}

/// Transforms a point by a `cgmath::Matrix4<f32>`.
#[inline]
pub(crate) fn transform_point(m: &Matrix4<f32>, p: [f32; 3]) -> [f32; 3] {
    let v = *m * Vector4::new(p[0], p[1], p[2], 1.0);
    [v.x, v.y, v.z]
}

/// Writes world-space coordinates for all control points of `line` into `out` without allocating
/// once `out` has capacity. Ignores stale `GlobalTransform` when `TransformDirty` is set.
pub fn world_points_into(
    world: &World,
    entity: Entity,
    line: &LineRenderer,
    out: &mut Vec<[f32; 3]>,
) {
    out.clear();
    if line.space == LineSpace::World {
        out.extend_from_slice(&line.points);
        return;
    }
    let m = resolve_fresh_world_matrix(world, entity);
    out.extend(line.points.iter().map(|&p| transform_point(&m, p)));
}

/// Computes world-space coordinates for all control points of `line` on `entity`.
#[must_use]
pub fn world_points_for_line(world: &World, entity: Entity, line: &LineRenderer) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity(line.points.len());
    world_points_into(world, entity, line, &mut out);
    out
}

/// Computes the closest approach between `ray` (`t ∈ [0, max_dist]`) and segment `[a, b]`.
///
/// Returns `Some((ray_t, distance))`, handling parallel rays, degenerate zero-length segments,
/// and non-finite inputs safely across all three axes.
#[must_use]
pub fn ray_segment_distance(ray: &Ray, a: [f32; 3], b: [f32; 3]) -> Option<(f32, f32)> {
    let ro = Vector3::new(ray.origin.x, ray.origin.y, ray.origin.z);
    let rd = ray.direction;
    let va = Vector3::new(a[0], a[1], a[2]);
    let vb = Vector3::new(b[0], b[1], b[2]);
    let ab = vb - va;
    if !vec3_finite([ro.x, ro.y, ro.z])
        || !vec3_finite([rd.x, rd.y, rd.z])
        || !vec3_finite(a)
        || !vec3_finite(b)
        || !ray.max_dist.is_finite()
        || ray.max_dist < 0.0
    {
        return None;
    }

    let r = ro - va;
    let seg_len_sq = ab.x * ab.x + ab.y * ab.y + ab.z * ab.z;
    let rd_len_sq = rd.x * rd.x + rd.y * rd.y + rd.z * rd.z;
    if !seg_len_sq.is_finite() || !rd_len_sq.is_finite() || rd_len_sq <= 1e-12 {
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
    dist.is_finite().then_some((ray_t, dist))
}

pub(crate) fn line_effective_pick_radius(
    world: &World,
    entity: Entity,
    line: &LineRenderer,
    base_radius: f32,
) -> f32 {
    if line.width_mode == ae_plugin_api::LineWidthMode::ScreenPixels {
        return base_radius;
    }
    let scale_factor = if line.space == LineSpace::Local && line.scale_width_with_transform {
        world
            .get_copied::<Scale>(entity)
            .ok()
            .map_or(1.0, |s| s.x.abs().max(s.y.abs()).max(s.z.abs()))
    } else {
        1.0
    };
    let width_half = line.width_multiplier.max(0.0) * 0.5 * scale_factor;
    if width_half.is_finite() {
        base_radius.max(width_half)
    } else {
        base_radius
    }
}

/// Evaluates picking polyline vertices (subdividing `CatmullRom` splines when active) into `out`.
/// Returns `true` when the caller must wrap the final vertex back to index `0`.
pub(crate) fn line_pick_polyline_into(
    world_pts: &[[f32; 3]],
    line: &LineRenderer,
    raw_scratch: &mut Vec<GlamVec3>,
    spine_scratch: &mut Vec<GlamVec3>,
    out: &mut Vec<[f32; 3]>,
) -> bool {
    out.clear();
    match line.subdivision {
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } if world_pts.len() >= 2 => {
            raw_scratch.clear();
            raw_scratch.extend(world_pts.iter().copied().map(GlamVec3::from_array));
            catmull_rom_subdivide(
                raw_scratch,
                subdivisions_per_segment,
                alpha,
                line.closed_loop,
                spine_scratch,
            );
            out.extend(spine_scratch.iter().map(|v| v.to_array()));
            // `catmull_rom_subdivide` already appends the closing duplicate vertex.
            false
        }
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px: _,
            max_depth,
        } if world_pts.len() >= 2 => {
            raw_scratch.clear();
            raw_scratch.extend(world_pts.iter().copied().map(GlamVec3::from_array));
            let mut stack = Vec::new();
            let mut src_t = Vec::new();
            ae_line::adaptive::adaptive_subdivide(
                raw_scratch,
                ae_line::AdaptiveSubdivideConfig {
                    max_angle_deg,
                    max_screen_error_px: 0.0,
                    max_depth,
                },
                line.closed_loop,
                &ae_line::LineViewParams::default(),
                &mut stack,
                spine_scratch,
                &mut src_t,
            );
            out.extend(spine_scratch.iter().map(|v| v.to_array()));
            false
        }
        _ => {
            out.extend_from_slice(world_pts);
            line.closed_loop && world_pts.len() >= 3
        }
    }
}

/// Picks the closest visible, enabled `LineRenderer` entity intersected by `ray`.
///
/// Considers `CatmullRom` subdivision, `scale_width_with_transform`, `width_multiplier * 0.5`,
/// and the closing segment when `closed_loop` is enabled.
#[must_use]
pub fn pick_line_entity(world: &World, ray: &Ray, world_pick_radius: f32) -> Option<(Entity, f32)> {
    let base_radius = if world_pick_radius.is_finite() {
        world_pick_radius.max(0.01)
    } else {
        0.15
    };
    let mut best: Option<(Entity, f32)> = None;
    let mut world_pts = Vec::new();
    let mut raw_scratch = Vec::new();
    let mut spine_scratch = Vec::new();
    let mut pick_pts = Vec::new();

    for (ent, line) in world.query::<(Entity, &LineRenderer)>().iter() {
        if !line.enabled || world.has::<Hidden>(ent) || line.points.len() < 2 {
            continue;
        }
        let radius = line_effective_pick_radius(world, ent, line, base_radius);
        world_points_into(world, ent, line, &mut world_pts);
        let needs_close_wrap = line_pick_polyline_into(
            &world_pts,
            line,
            &mut raw_scratch,
            &mut spine_scratch,
            &mut pick_pts,
        );
        if pick_pts.len() < 2 {
            continue;
        }
        let seg_count = if needs_close_wrap {
            pick_pts.len()
        } else {
            pick_pts.len() - 1
        };
        for i in 0..seg_count {
            let a = pick_pts[i];
            let b = pick_pts[(i + 1) % pick_pts.len()];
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
///
/// Normalizes projection by `|ray.direction|^2` and rejects non-finite ray inputs cleanly.
#[must_use]
pub fn pick_line_point(world_points: &[[f32; 3]], ray: &Ray, pick_radius: f32) -> Option<usize> {
    if !pick_radius.is_finite()
        || pick_radius <= 0.0
        || !ray.max_dist.is_finite()
        || ray.max_dist < 0.0
        || !vec3_finite([ray.origin.x, ray.origin.y, ray.origin.z])
        || !vec3_finite([ray.direction.x, ray.direction.y, ray.direction.z])
    {
        return None;
    }
    let rd_len_sq = ray.direction.x * ray.direction.x
        + ray.direction.y * ray.direction.y
        + ray.direction.z * ray.direction.z;
    if !rd_len_sq.is_finite() || rd_len_sq <= 1e-12 {
        return None;
    }

    let mut best: Option<(usize, f32, f32)> = None;
    for (idx, &p) in world_points.iter().enumerate() {
        if !vec3_finite(p) {
            continue;
        }
        let center = Point3::new(p[0], p[1], p[2]);
        let oc = center - ray.origin;
        let t = ((oc.x * ray.direction.x + oc.y * ray.direction.y + oc.z * ray.direction.z)
            / rd_len_sq)
            .clamp(0.0, ray.max_dist);
        let closest = ray.origin + ray.direction * t;
        let dx = closest.x - p[0];
        let dy = closest.y - p[1];
        let dz = closest.z - p[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist.is_finite()
            && dist <= pick_radius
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
/// Rejects non-finite inputs, degenerate viewports, points behind the camera (`clip.w <= 1e-6`),
/// and orthographic points outside clip depth `[0.0, clip.w]`.
#[must_use]
pub fn project_point_to_screen(
    point: [f32; 3],
    vp: &Matrix4<f32>,
    viewport_size: (f32, f32),
) -> Option<[f32; 2]> {
    if !vec3_finite(point)
        || !viewport_size.0.is_finite()
        || !viewport_size.1.is_finite()
        || viewport_size.0 <= 1e-4
        || viewport_size.1 <= 1e-4
    {
        return None;
    }
    let clip = *vp * Vector4::new(point[0], point[1], point[2], 1.0);
    if !clip.x.is_finite()
        || !clip.y.is_finite()
        || !clip.z.is_finite()
        || !clip.w.is_finite()
        || clip.w <= 1e-6
    {
        return None;
    }
    // Reject points behind near plane or beyond far plane (essential for orthographic cameras).
    if clip.z < 0.0 || clip.z > clip.w {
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

/// Unprojects a local viewport pixel coordinate at clip depth `ndc_z` back into world space.
#[must_use]
pub fn unproject_screen_to_world(
    screen_xy: [f32; 2],
    ndc_z: f32,
    vp: &Matrix4<f32>,
    viewport_size: (f32, f32),
) -> Option<[f32; 3]> {
    if !screen_xy[0].is_finite()
        || !screen_xy[1].is_finite()
        || !ndc_z.is_finite()
        || !viewport_size.0.is_finite()
        || !viewport_size.1.is_finite()
        || viewport_size.0 <= 1e-4
        || viewport_size.1 <= 1e-4
    {
        return None;
    }
    let inv_vp = vp.invert()?;
    let ndc_x = (screen_xy[0] / viewport_size.0) * 2.0 - 1.0;
    let ndc_y = 1.0 - (screen_xy[1] / viewport_size.1) * 2.0;
    let world = inv_vp * Vector4::new(ndc_x, ndc_y, ndc_z, 1.0);
    if !world.w.is_finite() || world.w.abs() <= 1e-6 {
        return None;
    }
    let p = [world.x / world.w, world.y / world.w, world.z / world.w];
    vec3_finite(p).then_some(p)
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
