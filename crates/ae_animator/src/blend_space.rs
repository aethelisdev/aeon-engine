// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compile-time 2D Delaunay triangulation and $O(1)$ runtime barycentric blend space sampling.

use crate::ids::{ClipSlotId, ParamId, SyncGroupId};
use serde::{Deserialize, Serialize};

const EPSILON: f32 = 1e-5;

/// Compiled 2D blend space sample point containing zero strings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledBlendPoint2D {
    /// Logical clip slot sampled at this point.
    pub clip_slot: ClipSlotId,
    /// Coordinates in 2D parameter space `[x, y]`.
    pub position: [f32; 2],
    /// Local playback speed multiplier.
    pub speed: f32,
}

/// Pre-triangulated 2D blend space compiled during asset load for $O(1)$ runtime evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledBlendSpace2D {
    /// Driving X-axis float parameter index.
    pub param_x: ParamId,
    /// Driving Y-axis float parameter index.
    pub param_y: ParamId,
    /// Optional synchronization group locking foot-phase across points.
    pub sync_group: Option<SyncGroupId>,
    /// Sample points in 2D parameter space.
    pub points: Vec<CompiledBlendPoint2D>,
    /// Delaunay triangles indexing into `points`.
    pub triangles: Vec<[u32; 3]>,
    /// Boundary hull edges (or collinear chain segments) for clamping out-of-hull queries.
    pub hull_edges: Vec<[u32; 2]>,
}

impl CompiledBlendSpace2D {
    /// Evaluates normalized clip weights at `(x, y)` using `triangle_hint` for $O(1)$ coherence.
    ///
    /// Points outside the convex hull are orthogonally projected onto the nearest hull edge so
    /// weights remain strictly non-negative and sum to `1.0` without extrapolation blowups.
    pub fn sample_weights(
        &self,
        pos: [f32; 2],
        triangle_hint: &mut u32,
        out: &mut Vec<(ClipSlotId, f32, f32)>,
    ) {
        out.clear();
        if self.points.is_empty() {
            return;
        }
        let q = [
            if pos[0].is_finite() { pos[0] } else { 0.0 },
            if pos[1].is_finite() { pos[1] } else { 0.0 },
        ];
        if self.points.len() == 1 {
            let p = self.points[0];
            out.push((p.clip_slot, 1.0, p.speed));
            return;
        }

        if let Some(tri_idx) = (*triangle_hint as usize)
            .lt(&self.triangles.len())
            .then_some(*triangle_hint as usize)
            && let Some(bary) = self.try_triangle_barycentric(tri_idx, q)
        {
            self.push_triangle_weights(tri_idx, bary, out);
            return;
        }

        for (tri_idx, _) in self.triangles.iter().enumerate() {
            if let Some(bary) = self.try_triangle_barycentric(tri_idx, q) {
                *triangle_hint = tri_idx as u32;
                self.push_triangle_weights(tri_idx, bary, out);
                return;
            }
        }

        self.project_onto_closest_edge(q, out);
    }

    fn try_triangle_barycentric(&self, tri_idx: usize, q: [f32; 2]) -> Option<[f32; 3]> {
        let [ia, ib, ic] = self.triangles[tri_idx];
        let a = self.points[ia as usize].position;
        let b = self.points[ib as usize].position;
        let c = self.points[ic as usize].position;
        let bary = barycentric_2d(q, a, b, c)?;
        if bary[0] >= -EPSILON && bary[1] >= -EPSILON && bary[2] >= -EPSILON {
            let u = bary[0].max(0.0);
            let v = bary[1].max(0.0);
            let w = bary[2].max(0.0);
            let sum = u + v + w;
            if sum > EPSILON {
                return Some([u / sum, v / sum, w / sum]);
            }
        }
        None
    }

    fn push_triangle_weights(
        &self,
        tri_idx: usize,
        bary: [f32; 3],
        out: &mut Vec<(ClipSlotId, f32, f32)>,
    ) {
        let tri = self.triangles[tri_idx];
        for (idx, w) in tri.into_iter().zip(bary) {
            if w > EPSILON {
                let p = self.points[idx as usize];
                out.push((p.clip_slot, w, p.speed));
            }
        }
    }

    fn project_onto_closest_edge(&self, q: [f32; 2], out: &mut Vec<(ClipSlotId, f32, f32)>) {
        let mut best_dist_sq = f32::MAX;
        let mut best_edge = [0u32, 1u32];
        let mut best_t = 0.0f32;

        for &edge in &self.hull_edges {
            let a = self.points[edge[0] as usize].position;
            let b = self.points[edge[1] as usize].position;
            let (t, dist_sq) = closest_point_on_segment_2d(q, a, b);
            if dist_sq < best_dist_sq {
                best_dist_sq = dist_sq;
                best_edge = edge;
                best_t = t;
            }
        }

        if self.hull_edges.is_empty() {
            let mut best_idx = 0usize;
            for (idx, p) in self.points.iter().enumerate() {
                let dx = q[0] - p.position[0];
                let dy = q[1] - p.position[1];
                let d2 = dx * dx + dy * dy;
                if d2 < best_dist_sq {
                    best_dist_sq = d2;
                    best_idx = idx;
                }
            }
            let p = self.points[best_idx];
            out.push((p.clip_slot, 1.0, p.speed));
            return;
        }

        let w0 = 1.0 - best_t;
        let w1 = best_t;
        if w0 > EPSILON {
            let p0 = self.points[best_edge[0] as usize];
            out.push((p0.clip_slot, w0, p0.speed));
        }
        if w1 > EPSILON {
            let p1 = self.points[best_edge[1] as usize];
            out.push((p1.clip_slot, w1, p1.speed));
        }
    }
}

/// Computes deterministic Bowyer-Watson Delaunay triangles and boundary hull edges for `points`.
///
/// Returns `(triangles, hull_edges, is_degenerate)` without panicking on collinear or duplicate
/// coordinates.
#[must_use]
pub fn triangulate_blend_space_2d(
    points: &[CompiledBlendPoint2D],
) -> (Vec<[u32; 3]>, Vec<[u32; 2]>, bool) {
    if points.len() < 2 {
        return (Vec::new(), Vec::new(), points.is_empty());
    }
    if points.len() == 2 {
        return (Vec::new(), vec![[0, 1]], false);
    }

    let (min_xy, max_xy) = compute_bounds(points);
    let span = (max_xy[0] - min_xy[0]).max(max_xy[1] - min_xy[1]).max(1.0);
    let cx = 0.5 * (min_xy[0] + max_xy[0]);
    let cy = 0.5 * (min_xy[1] + max_xy[1]);

    // Super-triangle vertices appended virtually at indices [n, n+1, n+2].
    let n = points.len();
    let mut coords: Vec<[f64; 2]> = points
        .iter()
        .map(|p| [f64::from(p.position[0]), f64::from(p.position[1])])
        .collect();
    let d = f64::from(span) * 32.0;
    coords.push([f64::from(cx) - d, f64::from(cy) - d]);
    coords.push([f64::from(cx), f64::from(cy) + 2.0 * d]);
    coords.push([f64::from(cx) + 2.0 * d, f64::from(cy) - d]);

    let mut tris: Vec<[usize; 3]> = vec![[n, n + 1, n + 2]];
    let mut edge_buf: Vec<[usize; 2]> = Vec::new();
    let mut bad_tris: Vec<bool> = Vec::new();

    for (p_idx, &p) in coords[..n].iter().enumerate() {
        // Skip near-duplicate points deterministically.
        if coords[..p_idx]
            .iter()
            .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6)
        {
            continue;
        }
        bad_tris.clear();
        bad_tris.resize(tris.len(), false);
        for (t_idx, &tri) in tris.iter().enumerate() {
            if point_in_circumcircle(p, coords[tri[0]], coords[tri[1]], coords[tri[2]]) {
                bad_tris[t_idx] = true;
            }
        }

        edge_buf.clear();
        for (t_idx, &tri) in tris.iter().enumerate() {
            if !bad_tris[t_idx] {
                continue;
            }
            for e in [[tri[0], tri[1]], [tri[1], tri[2]], [tri[2], tri[0]]] {
                let shared = tris.iter().enumerate().any(|(other_idx, &other)| {
                    other_idx != t_idx
                        && bad_tris[other_idx]
                        && triangle_has_undirected_edge(other, e[0], e[1])
                });
                if !shared {
                    edge_buf.push(e);
                }
            }
        }

        let mut write = 0usize;
        for read in 0..tris.len() {
            if !bad_tris[read] {
                tris[write] = tris[read];
                write += 1;
            }
        }
        tris.truncate(write);

        for &[ea, eb] in &edge_buf {
            let mut new_tri = [ea, eb, p_idx];
            if signed_area_2(coords[new_tri[0]], coords[new_tri[1]], coords[new_tri[2]]) < 0.0 {
                new_tri.swap(0, 1);
            }
            tris.push(new_tri);
        }
    }

    let final_tris: Vec<[u32; 3]> = tris
        .into_iter()
        .filter(|t| t[0] < n && t[1] < n && t[2] < n)
        .filter(|t| signed_area_2(coords[t[0]], coords[t[1]], coords[t[2]]).abs() > 1e-8)
        .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
        .collect();

    if final_tris.is_empty() {
        let chain = build_collinear_chain(points);
        return (Vec::new(), chain, true);
    }

    let hull_edges = extract_boundary_edges(&final_tris);
    (final_tris, hull_edges, false)
}

fn build_collinear_chain(points: &[CompiledBlendPoint2D]) -> Vec<[u32; 2]> {
    let mut indexed: Vec<(usize, [f32; 2])> = points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, p.position))
        .collect();
    let dx_span = indexed
        .iter()
        .map(|(_, p)| p[0])
        .fold(f32::NEG_INFINITY, f32::max)
        - indexed
            .iter()
            .map(|(_, p)| p[0])
            .fold(f32::INFINITY, f32::min);
    let dy_span = indexed
        .iter()
        .map(|(_, p)| p[1])
        .fold(f32::NEG_INFINITY, f32::max)
        - indexed
            .iter()
            .map(|(_, p)| p[1])
            .fold(f32::INFINITY, f32::min);

    if dx_span >= dy_span {
        indexed.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]).then_with(|| a.0.cmp(&b.0)));
    } else {
        indexed.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]).then_with(|| a.0.cmp(&b.0)));
    }

    indexed
        .windows(2)
        .map(|w| [w[0].0 as u32, w[1].0 as u32])
        .collect()
}

fn extract_boundary_edges(tris: &[[u32; 3]]) -> Vec<[u32; 2]> {
    let mut hull = Vec::new();
    for (t_idx, &tri) in tris.iter().enumerate() {
        for e in [[tri[0], tri[1]], [tri[1], tri[2]], [tri[2], tri[0]]] {
            let mut count = 0usize;
            for (other_idx, &other) in tris.iter().enumerate() {
                if other_idx != t_idx
                    && ((other[0] == e[0] && other[1] == e[1])
                        || (other[1] == e[0] && other[2] == e[1])
                        || (other[2] == e[0] && other[0] == e[1])
                        || (other[0] == e[1] && other[1] == e[0])
                        || (other[1] == e[1] && other[2] == e[0])
                        || (other[2] == e[1] && other[0] == e[0]))
                {
                    count += 1;
                }
            }
            if count == 0 {
                hull.push(e);
            }
        }
    }
    hull
}

fn compute_bounds(points: &[CompiledBlendPoint2D]) -> ([f32; 2], [f32; 2]) {
    let mut min_xy = [f32::INFINITY, f32::INFINITY];
    let mut max_xy = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    for p in points {
        min_xy[0] = min_xy[0].min(p.position[0]);
        min_xy[1] = min_xy[1].min(p.position[1]);
        max_xy[0] = max_xy[0].max(p.position[0]);
        max_xy[1] = max_xy[1].max(p.position[1]);
    }
    (min_xy, max_xy)
}

fn triangle_has_undirected_edge(tri: [usize; 3], a: usize, b: usize) -> bool {
    (tri[0] == a && tri[1] == b)
        || (tri[1] == a && tri[2] == b)
        || (tri[2] == a && tri[0] == b)
        || (tri[0] == b && tri[1] == a)
        || (tri[1] == b && tri[2] == a)
        || (tri[2] == b && tri[0] == a)
}

fn signed_area_2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn point_in_circumcircle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let (a, b, c) = if signed_area_2(a, b, c) >= 0.0 {
        (a, b, c)
    } else {
        (a, c, b)
    };
    let ax = a[0] - p[0];
    let ay = a[1] - p[1];
    let bx = b[0] - p[0];
    let by = b[1] - p[1];
    let cx = c[0] - p[0];
    let cy = c[1] - p[1];
    let det = (ax * ax + ay * ay) * (bx * cy - cx * by) - (bx * bx + by * by) * (ax * cy - cx * ay)
        + (cx * cx + cy * cy) * (ax * by - bx * ay);
    det > 1e-10
}

fn barycentric_2d(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<[f32; 3]> {
    let v0 = [b[0] - a[0], b[1] - a[1]];
    let v1 = [c[0] - a[0], c[1] - a[1]];
    let v2 = [p[0] - a[0], p[1] - a[1]];
    let denom = v0[0] * v1[1] - v1[0] * v0[1];
    if denom.abs() <= 1e-8 {
        return None;
    }
    let inv = 1.0 / denom;
    let v = (v2[0] * v1[1] - v1[0] * v2[1]) * inv;
    let w = (v0[0] * v2[1] - v2[0] * v0[1]) * inv;
    let u = 1.0 - v - w;
    Some([u, v, w])
}

fn closest_point_on_segment_2d(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-10 {
        let dx = p[0] - a[0];
        let dy = p[1] - a[1];
        return (0.0, dx * dx + dy * dy);
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len_sq).clamp(0.0, 1.0);
    let proj_x = a[0] + abx * t;
    let proj_y = a[1] + aby * t;
    let dx = p[0] - proj_x;
    let dy = p[1] - proj_y;
    (t, dx * dx + dy * dy)
}
