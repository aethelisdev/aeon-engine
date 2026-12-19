// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic ear-clipping fill triangulation for closed simple polygons (convex and concave)
//! and miter-clamped polyline stroke expansion into colored triangles.

use ae_plugin_api::{UiVectorCanvas, UiVectorShape};

use super::flatten::{UiSubpath, flatten_vector_commands};
use super::svg_parse::{UiVectorParseError, parse_svg_path};

const MAX_MITER_RATIO: f32 = 4.0;

/// Single solid-colored triangle emitted by the CPU vector tessellator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiVectorTriangle {
    /// Triangle corner positions in element-local logical coordinates.
    pub positions: [[f32; 2]; 3],
    /// Linear RGBA triangle color.
    pub color: [f32; 4],
}

/// Complete triangulated fill + stroke geometry generated from a [`UiVectorCanvas`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiVectorMesh {
    /// Ordered triangle list ready for painter-order GPU submission.
    pub triangles: Vec<UiVectorTriangle>,
}

/// Tessellates all typed Bezier shapes and optional inline SVG path inside `canvas`,
/// returning any SVG syntax error without discarding valid typed shapes.
#[must_use]
pub fn tessellate_vector_canvas_checked(
    canvas: &UiVectorCanvas,
) -> (UiVectorMesh, Option<UiVectorParseError>) {
    let mut mesh = UiVectorMesh::default();
    let mut svg_error = None;
    for shape in &canvas.shapes {
        tessellate_vector_shape(shape, canvas.tolerance_px, &mut mesh);
    }
    if let Some(svg) = canvas.svg_path.as_deref() {
        match parse_svg_path(svg) {
            Ok(cmds) => {
                let svg_shape = UiVectorShape {
                    commands: cmds,
                    fill_color: canvas.svg_fill,
                    stroke_color: canvas.svg_stroke,
                    stroke_width: canvas.svg_stroke_width,
                };
                tessellate_vector_shape(&svg_shape, canvas.tolerance_px, &mut mesh);
            }
            Err(err) => svg_error = Some(err),
        }
    }
    (mesh, svg_error)
}

/// Tessellates all typed Bezier shapes and optional inline SVG path inside `canvas`.
///
/// Invalid SVG strings are skipped without panicking; call [`tessellate_vector_canvas_checked`]
/// to inspect parse diagnostics.
#[must_use]
pub fn tessellate_vector_canvas(canvas: &UiVectorCanvas) -> UiVectorMesh {
    tessellate_vector_canvas_checked(canvas).0
}

/// Tessellates a single [`UiVectorShape`]'s closed fills and strokes into `out_mesh`.
pub fn tessellate_vector_shape(
    shape: &UiVectorShape,
    tolerance_px: f32,
    out_mesh: &mut UiVectorMesh,
) {
    let subpaths = flatten_vector_commands(&shape.commands, tolerance_px);
    if let Some(fill) = shape.fill_color
        && fill[3] > 0.0005
    {
        for sp in &subpaths {
            if sp.closed && sp.points.len() >= 3 {
                triangulate_closed_subpath(&sp.points, fill, out_mesh);
            }
        }
    }
    if let Some(stroke) = shape.stroke_color
        && stroke[3] > 0.0005
        && shape.stroke_width.is_finite()
        && shape.stroke_width > 0.0
    {
        for sp in &subpaths {
            expand_subpath_stroke(sp, shape.stroke_width, stroke, out_mesh);
        }
    }
}

/// Triangulates a closed simple polygon via deterministic ear-clipping (supports concave contours).
pub fn triangulate_closed_subpath(
    raw_points: &[[f32; 2]],
    color: [f32; 4],
    out_mesh: &mut UiVectorMesh,
) {
    if raw_points.len() < 3 {
        return;
    }
    let mut ring: Vec<[f32; 2]> = raw_points.to_vec();
    let area = signed_area(&ring);
    if area.abs() <= 1e-5 {
        return;
    }
    // Normalize winding to CCW (positive signed area in standard math coords).
    if area < 0.0 {
        ring.reverse();
    }

    let mut guard_steps = ring.len().saturating_mul(ring.len()).max(16);
    while ring.len() > 3 && guard_steps > 0 {
        guard_steps -= 1;
        let len = ring.len();
        let mut clipped = false;
        for i in 0..len {
            let prev = ring[(i + len - 1) % len];
            let curr = ring[i];
            let next = ring[(i + 1) % len];
            if cross(prev, curr, next) <= 1e-6 {
                continue;
            }
            let any_inside = (0..len).any(|j| {
                j != (i + len - 1) % len
                    && j != i
                    && j != (i + 1) % len
                    && point_blocks_ear(ring[j], prev, curr, next)
            });
            if any_inside {
                continue;
            }
            out_mesh.triangles.push(UiVectorTriangle {
                positions: [prev, curr, next],
                color,
            });
            ring.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if ring.len() == 3 && cross(ring[0], ring[1], ring[2]).abs() > 1e-6 {
        out_mesh.triangles.push(UiVectorTriangle {
            positions: [ring[0], ring[1], ring[2]],
            color,
        });
    }
}

/// Extrudes a flattened polyline subpath into solid miter-clamped stroke quads (two triangles each).
pub fn expand_subpath_stroke(
    subpath: &UiSubpath,
    stroke_width: f32,
    color: [f32; 4],
    out_mesh: &mut UiVectorMesh,
) {
    let n = subpath.points.len();
    if n < 2 || !stroke_width.is_finite() || stroke_width <= 0.0 {
        return;
    }
    let half = stroke_width * 0.5;
    let seg_count = if subpath.closed { n } else { n - 1 };

    let mut emit_miter = vec![true; n];
    let mut left_pts = Vec::with_capacity(n);
    let mut right_pts = Vec::with_capacity(n);
    for (i, miter_flag) in emit_miter.iter_mut().enumerate() {
        let p = subpath.points[i];
        let prev = if i > 0 {
            Some(subpath.points[i - 1])
        } else if subpath.closed {
            Some(subpath.points[n - 1])
        } else {
            None
        };
        let next = if i + 1 < n {
            Some(subpath.points[i + 1])
        } else if subpath.closed {
            Some(subpath.points[0])
        } else {
            None
        };
        let (offset, is_reversal) = compute_miter_offset(prev, p, next, half);
        *miter_flag = !is_reversal;
        left_pts.push([p[0] + offset[0], p[1] + offset[1]]);
        right_pts.push([p[0] - offset[0], p[1] - offset[1]]);
    }

    for s in 0..seg_count {
        let a = s;
        let b = (s + 1) % n;
        let pa = subpath.points[a];
        let pb = subpath.points[b];
        let seg_n = unit_normal(pa, pb).unwrap_or([0.0, 0.0]);
        let (la, ra) = if emit_miter[a] {
            (left_pts[a], right_pts[a])
        } else {
            (
                [pa[0] + seg_n[0] * half, pa[1] + seg_n[1] * half],
                [pa[0] - seg_n[0] * half, pa[1] - seg_n[1] * half],
            )
        };
        let (lb, rb) = if emit_miter[b] {
            (left_pts[b], right_pts[b])
        } else {
            (
                [pb[0] + seg_n[0] * half, pb[1] + seg_n[1] * half],
                [pb[0] - seg_n[0] * half, pb[1] - seg_n[1] * half],
            )
        };
        out_mesh.triangles.push(UiVectorTriangle {
            positions: [la, lb, rb],
            color,
        });
        out_mesh.triangles.push(UiVectorTriangle {
            positions: [la, rb, ra],
            color,
        });
    }
}

fn compute_miter_offset(
    prev: Option<[f32; 2]>,
    curr: [f32; 2],
    next: Option<[f32; 2]>,
    half: f32,
) -> ([f32; 2], bool) {
    let n_prev = prev.and_then(|p| unit_normal(p, curr));
    let n_next = next.and_then(|q| unit_normal(curr, q));
    match (n_prev, n_next) {
        (Some(a), Some(b)) => {
            if a[0] * b[0] + a[1] * b[1] < -0.95 {
                // Sharp 180-degree reversal: split segments cleanly instead of twisting into a bowtie.
                return ([0.0, 0.0], true);
            }
            let bx = a[0] + b[0];
            let by = a[1] + b[1];
            let blen = (bx * bx + by * by).sqrt();
            if blen <= 1e-4 {
                return ([0.0, 0.0], true);
            }
            let mx = bx / blen;
            let my = by / blen;
            let denom = (mx * b[0] + my * b[1]).max(1.0 / MAX_MITER_RATIO);
            let scale = (half / denom).min(half * MAX_MITER_RATIO);
            ([mx * scale, my * scale], false)
        }
        (Some(n), None) | (None, Some(n)) => ([n[0] * half, n[1] * half], false),
        (None, None) => ([0.0, 0.0], false),
    }
}

fn unit_normal(a: [f32; 2], b: [f32; 2]) -> Option<[f32; 2]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-6 {
        None
    } else {
        Some([-dy / len, dx / len])
    }
}

fn signed_area(pts: &[[f32; 2]]) -> f32 {
    let mut sum = 0.0_f32;
    let n = pts.len();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    sum * 0.5
}

#[inline]
fn cross(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn point_blocks_ear(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    if pts_near(p, a) || pts_near(p, b) || pts_near(p, c) {
        return false;
    }
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    // Ignore points collinear with outer edges (a,b) or (b,c); only interior points or
    // points strictly intersecting the diagonal (c,a) invalidate the ear candidate.
    if d1 < -1e-6 || d2 < -1e-6 || d3 < -1e-6 {
        return false;
    }
    d1 > 1e-6 && d2 > 1e-6
}

#[inline]
fn pts_near(a: [f32; 2], b: [f32; 2]) -> bool {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy <= 1e-8
}
