// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Adaptive De Casteljau Bezier flattening converting [`UiVectorPathCmd`] sequences into
//! piecewise-linear subpaths.

use ae_plugin_api::UiVectorPathCmd;

const MAX_SUBDIVISION_DEPTH: u32 = 10;
const MIN_TOLERANCE_PX: f32 = 0.1;

/// Flattened piecewise-linear contour extracted from a vector command stream.
#[derive(Debug, Clone, PartialEq)]
pub struct UiSubpath {
    /// Ordered vertex coordinates in local logical pixels.
    pub points: Vec<[f32; 2]>,
    /// `true` when terminated by [`UiVectorPathCmd::Close`].
    pub closed: bool,
}

/// Flattens quadratic and cubic Bezier segments into bounded-error polylines.
///
/// Non-finite coordinates are rejected cleanly without panicking; `tolerance_px` clamps to
/// `>= 0.1` logical pixels and subdivision caps at depth `10`.
#[must_use]
pub fn flatten_vector_commands(commands: &[UiVectorPathCmd], tolerance_px: f32) -> Vec<UiSubpath> {
    let tol = if tolerance_px.is_finite() {
        tolerance_px.max(MIN_TOLERANCE_PX)
    } else {
        0.5
    };
    let tol_sq = tol * tol;

    let mut subpaths = Vec::new();
    let mut current: Option<UiSubpath> = None;
    let mut cursor = [0.0_f32, 0.0_f32];
    let mut start = [0.0_f32, 0.0_f32];

    for &cmd in commands {
        match cmd {
            UiVectorPathCmd::MoveTo(p) => {
                if !is_finite_pt(p) {
                    continue;
                }
                if let Some(sp) = current.take()
                    && !sp.points.is_empty()
                {
                    subpaths.push(sp);
                }
                current = Some(UiSubpath {
                    points: vec![p],
                    closed: false,
                });
                cursor = p;
                start = p;
            }
            UiVectorPathCmd::LineTo(p) => {
                if !is_finite_pt(p) {
                    continue;
                }
                let sp = current.get_or_insert_with(|| UiSubpath {
                    points: vec![cursor],
                    closed: false,
                });
                push_distinct(&mut sp.points, p);
                cursor = p;
            }
            UiVectorPathCmd::QuadTo { ctrl, to } => {
                if !is_finite_pt(ctrl) || !is_finite_pt(to) {
                    continue;
                }
                let sp = current.get_or_insert_with(|| UiSubpath {
                    points: vec![cursor],
                    closed: false,
                });
                flatten_quad(cursor, ctrl, to, tol_sq, 0, &mut sp.points);
                cursor = to;
            }
            UiVectorPathCmd::CubicTo { ctrl1, ctrl2, to } => {
                if !is_finite_pt(ctrl1) || !is_finite_pt(ctrl2) || !is_finite_pt(to) {
                    continue;
                }
                let sp = current.get_or_insert_with(|| UiSubpath {
                    points: vec![cursor],
                    closed: false,
                });
                flatten_cubic(cursor, ctrl1, ctrl2, to, tol_sq, 0, &mut sp.points);
                cursor = to;
            }
            UiVectorPathCmd::Close => {
                if let Some(mut sp) = current.take() {
                    sp.closed = true;
                    trim_closing_duplicate(&mut sp.points);
                    if !sp.points.is_empty() {
                        subpaths.push(sp);
                    }
                }
                cursor = start;
            }
        }
    }

    if let Some(sp) = current
        && !sp.points.is_empty()
    {
        subpaths.push(sp);
    }
    subpaths
}

fn flatten_quad(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    tol_sq: f32,
    depth: u32,
    out: &mut Vec<[f32; 2]>,
) {
    if depth >= MAX_SUBDIVISION_DEPTH || point_line_dist_sq(p1, p0, p2) <= tol_sq {
        push_distinct(out, p2);
        return;
    }
    let m01 = midpoint(p0, p1);
    let m12 = midpoint(p1, p2);
    let m012 = midpoint(m01, m12);
    flatten_quad(p0, m01, m012, tol_sq, depth + 1, out);
    flatten_quad(m012, m12, p2, tol_sq, depth + 1, out);
}

fn flatten_cubic(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    tol_sq: f32,
    depth: u32,
    out: &mut Vec<[f32; 2]>,
) {
    let d1 = point_line_dist_sq(p1, p0, p3);
    let d2 = point_line_dist_sq(p2, p0, p3);
    if depth >= MAX_SUBDIVISION_DEPTH || d1.max(d2) <= tol_sq {
        push_distinct(out, p3);
        return;
    }
    let m01 = midpoint(p0, p1);
    let m12 = midpoint(p1, p2);
    let m23 = midpoint(p2, p3);
    let m012 = midpoint(m01, m12);
    let m123 = midpoint(m12, m23);
    let m0123 = midpoint(m012, m123);
    flatten_cubic(p0, m01, m012, m0123, tol_sq, depth + 1, out);
    flatten_cubic(m0123, m123, m23, p3, tol_sq, depth + 1, out);
}

#[inline]
fn midpoint(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

fn point_line_dist_sq(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-8 {
        return apx * apx + apy * apy;
    }
    let cross = apx * aby - apy * abx;
    (cross * cross) / len_sq
}

fn push_distinct(points: &mut Vec<[f32; 2]>, pt: [f32; 2]) {
    if let Some(&last) = points.last() {
        let dx = pt[0] - last[0];
        let dy = pt[1] - last[1];
        if dx * dx + dy * dy <= 1e-6 {
            return;
        }
    }
    points.push(pt);
}

fn trim_closing_duplicate(points: &mut Vec<[f32; 2]>) {
    while points.len() >= 2 {
        let first = points[0];
        let last = points[points.len() - 1];
        let dx = first[0] - last[0];
        let dy = first[1] - last[1];
        if dx * dx + dy * dy <= 1e-6 {
            let _ = points.pop();
        } else {
            break;
        }
    }
}

#[inline]
fn is_finite_pt(p: [f32; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}
