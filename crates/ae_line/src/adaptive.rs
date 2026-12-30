// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Iterative adaptive Catmull-Rom spline subdivision driven by tangent-angle deviation and
//! screen-space chord error.
//!
//! Reuses [`crate::spline::eval_catmull_rom`] so uniform and adaptive curves share identical
//! Barry-Goldman knot evaluation.

use crate::spline::eval_catmull_rom;
use crate::types::LineViewParams;
use glam::Vec3;

/// Controls angle/pixel splitting tolerances for [`adaptive_subdivide`].
#[derive(Debug, Clone, Copy)]
pub struct AdaptiveSubdivideConfig {
    /// Maximum allowed bend angle (degrees) between split half-chords (`0.5..=90.0`).
    pub max_angle_deg: f32,
    /// Maximum allowed midpoint deviation in screen pixels (`0.0` disables camera-error split).
    pub max_screen_error_px: f32,
    /// Maximum binary subdivision depth per span (`1..=8`).
    pub max_depth: u8,
}

/// Subdivides `pts` adaptively into `out` while writing normalized source-point indices `[0..n-1]`
/// into `out_src_param` for smooth per-point attribute interpolation.
///
/// Uses an explicit caller-provided `stack` buffer so steady-state frames perform zero heap
/// allocations and deep curves never risk stack overflow.
pub fn adaptive_subdivide(
    pts: &[Vec3],
    config: AdaptiveSubdivideConfig,
    closed_loop: bool,
    view: &LineViewParams,
    stack: &mut Vec<(f32, f32, u8)>,
    out: &mut Vec<Vec3>,
    out_src_param: &mut Vec<f32>,
) {
    out.clear();
    out_src_param.clear();
    let n = pts.len();
    if n < 2 {
        out.extend_from_slice(pts);
        for i in 0..n {
            out_src_param.push(i as f32);
        }
        return;
    }

    let safe_angle_deg = if config.max_angle_deg.is_finite() {
        config.max_angle_deg.clamp(0.5, 90.0)
    } else {
        12.0
    };
    let cos_threshold = safe_angle_deg.to_radians().cos();
    let max_px_err = if config.max_screen_error_px.is_finite() && config.max_screen_error_px > 0.0 {
        config.max_screen_error_px
    } else {
        0.0
    };
    let max_depth = config.max_depth.clamp(1, 8);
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
        out_src_param.push(i as f32);

        stack.clear();
        stack.push((0.0, 1.0, 0));
        while let Some((u0, u1, depth)) = stack.pop() {
            if depth >= max_depth {
                if u1 < 1.0 {
                    out.push(eval_catmull_rom(p0, p1, p2, p3, u1, 0.5));
                    out_src_param.push(i as f32 + u1);
                }
                continue;
            }
            let um = 0.5 * (u0 + u1);
            let a = eval_catmull_rom(p0, p1, p2, p3, u0, 0.5);
            let b = eval_catmull_rom(p0, p1, p2, p3, u1, 0.5);
            let m = eval_catmull_rom(p0, p1, p2, p3, um, 0.5);
            let chord_mid = 0.5 * (a + b);
            let dev_world = m.distance(chord_mid);

            let d0 = (m - a).normalize_or_zero();
            let d1 = (b - m).normalize_or_zero();
            let angle_split = d0.length_squared() > 0.5
                && d1.length_squared() > 0.5
                && d0.dot(d1) < cos_threshold;
            let in_front_of_cam =
                !matches!(
                    view.projection,
                    crate::types::LineProjection::Perspective { .. }
                ) || (m - view.camera_pos).dot(view.camera_forward.normalize_or(Vec3::NEG_Z)) > 0.0;
            let px_split = max_px_err > 0.0
                && in_front_of_cam
                && dev_world * view.pixels_per_world_unit(m) > max_px_err;

            if angle_split || px_split {
                stack.push((um, u1, depth + 1));
                stack.push((u0, um, depth + 1));
                continue;
            }
            if u1 < 1.0 {
                out.push(b);
                out_src_param.push(i as f32 + u1);
            }
        }
    }

    if closed_loop && n >= 3 {
        out.push(pts[0]);
        out_src_param.push(n as f32);
    } else {
        out.push(pts[n - 1]);
        out_src_param.push((n - 1) as f32);
    }
}
