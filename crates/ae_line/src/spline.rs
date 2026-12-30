// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Centripetal Catmull-Rom curve subdivision and Ramer-Douglas-Peucker polyline simplification.

use glam::Vec3;

/// Subdivides a sanitized polyline using centripetal Catmull-Rom interpolation (`alpha = 0.5`).
///
/// When `closed_loop` is `true`, appends a duplicated closing endpoint matching `out[0]` so
/// downstream tessellation can assign distinct seam UVs (`u = total_arc_len`) without backward
/// texture wrapping. Falls back to copying input points when `pts.len() < 3` (open) or
/// `pts.len() < 3` (closed).
pub fn catmull_rom_subdivide(
    pts: &[Vec3],
    subdivisions_per_segment: u8,
    alpha: f32,
    closed_loop: bool,
    out: &mut Vec<Vec3>,
) {
    out.clear();
    let n = pts.len();
    if n < 2 {
        out.extend_from_slice(pts);
        return;
    }

    let steps = subdivisions_per_segment.clamp(1, 32) as usize;
    let a = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let span_count = if closed_loop && n >= 3 { n } else { n - 1 };

    for i in 0..span_count {
        let (p0, p1, p2, p3) = if closed_loop && n >= 3 {
            (
                pts[(i + n - 1) % n],
                pts[i],
                pts[(i + 1) % n],
                pts[(i + 2) % n],
            )
        } else {
            let p1 = pts[i];
            let p2 = pts[i + 1];
            let p0 = if i == 0 { p1 + (p1 - p2) } else { pts[i - 1] };
            let p3 = if i + 2 >= n {
                p2 + (p2 - p1)
            } else {
                pts[i + 2]
            };
            (p0, p1, p2, p3)
        };

        out.push(p1);
        for s in 1..steps {
            let u = s as f32 / steps as f32;
            out.push(eval_catmull_rom(p0, p1, p2, p3, u, a));
        }
    }

    // Push explicit final endpoint (and seam duplicate when closed).
    if closed_loop && n >= 3 {
        out.push(pts[0]);
    } else {
        out.push(pts[n - 1]);
    }
}

/// Evaluates one point along a parameterized Catmull-Rom span `[p1, p2]` using Barry-Goldman.
pub(crate) fn eval_catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, u: f32, alpha: f32) -> Vec3 {
    let t0 = 0.0_f32;
    let t1 = t0 + knot_delta(p0, p1, alpha);
    let t2 = t1 + knot_delta(p1, p2, alpha);
    let t3 = t2 + knot_delta(p2, p3, alpha);
    let t = t1 + (t2 - t1) * u;

    let a1 = lerp_vec3(p0, p1, t0, t1, t);
    let a2 = lerp_vec3(p1, p2, t1, t2, t);
    let a3 = lerp_vec3(p2, p3, t2, t3, t);

    let b1 = lerp_vec3(a1, a2, t0, t2, t);
    let b2 = lerp_vec3(a2, a3, t1, t3, t);

    lerp_vec3(b1, b2, t1, t2, t)
}

#[inline]
fn knot_delta(a: Vec3, b: Vec3, alpha: f32) -> f32 {
    let dist_sq = a.distance_squared(b);
    if dist_sq <= 1e-12 {
        return 1e-3;
    }
    dist_sq.powf(0.5 * alpha).max(1e-3)
}

#[inline]
fn lerp_vec3(a: Vec3, b: Vec3, ta: f32, tb: f32, t: f32) -> Vec3 {
    let denom = tb - ta;
    if denom.abs() <= 1e-6 {
        return a;
    }
    a + (b - a) * ((t - ta) / denom)
}

/// Simplifies a 3D polyline using iterative Ramer-Douglas-Peucker perpendicular error tolerance.
///
/// Always preserves the first and last point when `points.len() >= 2`. Non-finite or negative
/// tolerances safely fall back to returning finite points without collapsing valid geometry.
#[must_use]
pub fn simplify_polyline(points: &[[f32; 3]], tolerance: f32) -> Vec<[f32; 3]> {
    let finite: Vec<Vec3> = points
        .iter()
        .copied()
        .map(Vec3::from_array)
        .filter(|v| v.is_finite())
        .collect();
    let n = finite.len();
    if n <= 2 || !tolerance.is_finite() || tolerance <= 0.0 {
        return finite.into_iter().map(|v| v.to_array()).collect();
    }

    let tol_sq = tolerance * tolerance;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;

    let mut stack = Vec::with_capacity(64);
    stack.push((0usize, n - 1));

    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = finite[start];
        let b = finite[end];
        let mut max_dist_sq = -1.0_f32;
        let mut max_idx = start;

        for (offset, p) in finite[(start + 1)..end].iter().enumerate() {
            let d_sq = point_segment_distance_sq(*p, a, b);
            if d_sq > max_dist_sq {
                max_dist_sq = d_sq;
                max_idx = start + 1 + offset;
            }
        }

        if max_dist_sq > tol_sq {
            keep[max_idx] = true;
            stack.push((start, max_idx));
            stack.push((max_idx, end));
        }
    }

    finite
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p.to_array()))
        .collect()
}

fn mark_rdp_keep(pts: &[Vec3], start: usize, end: usize, tol_sq: f32, keep: &mut [bool]) {
    let mut stack = Vec::with_capacity(64);
    stack.push((start, end));
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let a = pts[lo];
        let b = pts[hi];
        let mut max_dist_sq = -1.0_f32;
        let mut max_idx = lo;
        for (offset, p) in pts[(lo + 1)..hi].iter().enumerate() {
            if !p.is_finite() {
                continue;
            }
            let d_sq = point_segment_distance_sq(*p, a, b);
            if d_sq > max_dist_sq {
                max_dist_sq = d_sq;
                max_idx = lo + 1 + offset;
            }
        }
        if max_dist_sq > tol_sq && max_idx > lo && max_idx < hi {
            keep[max_idx] = true;
            stack.push((lo, max_idx));
            stack.push((max_idx, hi));
        }
    }
}

/// Computes sorted original indices that iterative 3D Ramer-Douglas-Peucker simplification removes
/// at `tolerance` world units.
///
/// Always filters non-finite vertices safely (flagging them for removal instead of corrupting
/// neighbor distances). For `closed_loop == true`, seeds the split at the farthest finite pair
/// relative to index `0` to eliminate endpoint seam bias and guarantees at least 3 finite
/// vertices survive when available.
#[must_use]
pub fn simplify_polyline_removed_indices(
    points: &[[f32; 3]],
    closed_loop: bool,
    tolerance: f32,
) -> Vec<usize> {
    if !tolerance.is_finite() || tolerance <= 0.0 || points.len() <= 2 {
        return Vec::new();
    }
    let finite_indices: Vec<usize> = points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Vec3::from_array(*p).is_finite().then_some(i))
        .collect();
    let m = finite_indices.len();
    if m <= 2 {
        return points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (!Vec3::from_array(*p).is_finite()).then_some(i))
            .collect();
    }
    let finite_pts: Vec<Vec3> = finite_indices
        .iter()
        .map(|&i| Vec3::from_array(points[i]))
        .collect();
    let tol_sq = tolerance * tolerance;
    let mut keep_compact = vec![false; m];

    if closed_loop && m >= 3 {
        let mut far_idx = 1usize;
        let mut far_sq = -1.0_f32;
        for (idx, p) in finite_pts.iter().enumerate().skip(1) {
            let d = finite_pts[0].distance_squared(*p);
            if d > far_sq {
                far_sq = d;
                far_idx = idx;
            }
        }
        // Append closing vertex `finite_pts[0]` so the second RDP half tests `far_idx -> 0`
        // against vertex `m - 1` and the real closing edge instead of dropping corner `m - 1`.
        let mut closed_pts = Vec::with_capacity(m + 1);
        closed_pts.extend_from_slice(&finite_pts);
        closed_pts.push(finite_pts[0]);
        let mut keep_closed = vec![false; m + 1];
        keep_closed[0] = true;
        keep_closed[far_idx] = true;
        keep_closed[m] = true;
        mark_rdp_keep(&closed_pts, 0, far_idx, tol_sq, &mut keep_closed);
        mark_rdp_keep(&closed_pts, far_idx, m, tol_sq, &mut keep_closed);
        keep_compact.copy_from_slice(&keep_closed[..m]);

        if keep_compact.iter().filter(|&&k| k).count() < 3 {
            let mut best_third = None;
            let mut best_sq = -1.0_f32;
            for (idx, p) in finite_pts.iter().enumerate() {
                if keep_compact[idx] {
                    continue;
                }
                let d_sq = point_segment_distance_sq(*p, finite_pts[0], finite_pts[far_idx]);
                if d_sq > best_sq {
                    best_sq = d_sq;
                    best_third = Some(idx);
                }
            }
            if let Some(third) = best_third {
                keep_compact[third] = true;
            }
        }
    } else {
        keep_compact[0] = true;
        keep_compact[m - 1] = true;
        mark_rdp_keep(&finite_pts, 0, m - 1, tol_sq, &mut keep_compact);
    }

    let mut keep_orig = vec![false; points.len()];
    for (compact_i, &kept) in keep_compact.iter().enumerate() {
        if kept {
            keep_orig[finite_indices[compact_i]] = true;
        }
    }
    keep_orig
        .into_iter()
        .enumerate()
        .filter_map(|(i, k)| (!k).then_some(i))
        .collect()
}

#[inline]
fn point_segment_distance_sq(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-12 {
        return p.distance_squared(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let closest = a + ab * t;
    p.distance_squared(closest)
}
