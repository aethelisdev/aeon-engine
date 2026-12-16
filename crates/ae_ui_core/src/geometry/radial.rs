// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exact analytical `Radial360` quad-fan geometry generator for circular meters, cooldown
//! overlays, and radial gauges.

use super::types::{UiTriangleGeometry, rect_bounds_and_uv_valid};
use ae_plugin_api::UiRect;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Starting spoke orientation (`0.0` sweep angle) for [`generate_radial_360_triangles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiRadialOrigin {
    /// 12 o'clock top spoke `(0.5, 0.0)`.
    #[default]
    Top,
    /// 3 o'clock right spoke `(1.0, 0.5)`.
    Right,
    /// 6 o'clock bottom spoke `(0.5, 1.0)`.
    Bottom,
    /// 9 o'clock left spoke `(0.0, 0.5)`.
    Left,
}

/// Sweep angular direction around the rectangle center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiRadialFillDirection {
    /// Sweeps clockwise in screen coordinates (Y down).
    #[default]
    Clockwise,
    /// Sweeps counter-clockwise in screen coordinates (Y down).
    CounterClockwise,
}

/// Generates analytical fan triangles representing a normalized `fill_fraction` (`[0.0..1.0]`)
/// swept around `bounds` with interpolated `uv_rect` coordinates.
///
/// Emits `0` triangles for `fill_fraction <= 0.0`, `NaN`, or collapsed `bounds`.
pub fn generate_radial_360_triangles(
    bounds: UiRect,
    fill_fraction: f32,
    origin: UiRadialOrigin,
    dir: UiRadialFillDirection,
    uv_rect: UiRect,
    color: [f32; 4],
    out: &mut Vec<UiTriangleGeometry>,
) {
    out.clear();
    if !rect_bounds_and_uv_valid(bounds, uv_rect)
        || !fill_fraction.is_finite()
        || fill_fraction <= 0.0
    {
        return;
    }
    let frac = fill_fraction.clamp(0.0, 1.0);

    // Ordered perimeter milestones clockwise in normalized [0..1]^2 screen space (origin top, Y down):
    // 0: TopMid (0.5, 0), 1: TopRight (1, 0), 2: RightMid (1, 0.5), 3: BottomRight (1, 1),
    // 4: BottomMid (0.5, 1), 5: BottomLeft (0, 1), 6: LeftMid (0, 0.5), 7: TopLeft (0, 0)
    const RING_CW: [[f32; 2]; 8] = [
        [0.5, 0.0],
        [1.0, 0.0],
        [1.0, 0.5],
        [1.0, 1.0],
        [0.5, 1.0],
        [0.0, 1.0],
        [0.0, 0.5],
        [0.0, 0.0],
    ];
    // Angles clockwise from +X (Right = 0, Bottom = PI/2, Left = PI, Top = -PI/2)
    let start_idx: usize = match origin {
        UiRadialOrigin::Top => 0,
        UiRadialOrigin::Right => 2,
        UiRadialOrigin::Bottom => 4,
        UiRadialOrigin::Left => 6,
    };

    if frac >= 1.0 - 1e-6 {
        // Full 360 fill as 2 clean triangles covering the entire rect.
        let tl = [0.0, 0.0];
        let tr = [1.0, 0.0];
        let br = [1.0, 1.0];
        let bl = [0.0, 1.0];
        out.push(make_norm_triangle(bounds, uv_rect, color, tl, tr, br));
        out.push(make_norm_triangle(bounds, uv_rect, color, tl, br, bl));
        return;
    }

    let step_sign: isize = match dir {
        UiRadialFillDirection::Clockwise => 1,
        UiRadialFillDirection::CounterClockwise => -1,
    };
    let start_angle_rad = match origin {
        UiRadialOrigin::Top => -FRAC_PI_2,
        UiRadialOrigin::Right => 0.0,
        UiRadialOrigin::Bottom => FRAC_PI_2,
        UiRadialOrigin::Left => std::f32::consts::PI,
    };

    let end_angle = start_angle_rad + (step_sign as f32) * frac * TAU;
    let end_edge_point = intersect_unit_square_ray(end_angle);

    // Subdivide sweep into consecutive octant corners strictly passed before `end_angle`
    // (there are 8 octant milestones of 45° = 1/8 turn each around the normalized square).
    let full_octants = ((frac * 8.0) - 1e-6).floor().max(0.0) as usize;
    let center = [0.5, 0.5];
    let mut prev_pt = RING_CW[start_idx];

    for step in 1..=full_octants.min(8) {
        let idx = ((start_idx as isize) + step_sign * (step as isize)).rem_euclid(8) as usize;
        let corner_pt = RING_CW[idx];
        out.push(make_norm_triangle(
            bounds, uv_rect, color, center, prev_pt, corner_pt,
        ));
        prev_pt = corner_pt;
    }

    if (prev_pt[0] - end_edge_point[0]).abs() > 1e-5
        || (prev_pt[1] - end_edge_point[1]).abs() > 1e-5
    {
        out.push(make_norm_triangle(
            bounds,
            uv_rect,
            color,
            center,
            prev_pt,
            end_edge_point,
        ));
    }
}

#[inline]
fn intersect_unit_square_ray(angle_rad: f32) -> [f32; 2] {
    let dx = angle_rad.cos();
    let dy = angle_rad.sin();
    let max_comp = dx.abs().max(dy.abs()).max(1e-6);
    [0.5 + 0.5 * (dx / max_comp), 0.5 + 0.5 * (dy / max_comp)]
}

#[inline]
fn make_norm_triangle(
    bounds: UiRect,
    uv_rect: UiRect,
    color: [f32; 4],
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
) -> UiTriangleGeometry {
    let bw = bounds.max_x - bounds.min_x;
    let bh = bounds.max_y - bounds.min_y;
    let uw = uv_rect.max_x - uv_rect.min_x;
    let vh = uv_rect.max_y - uv_rect.min_y;

    let map_pos = |n: [f32; 2]| [bounds.min_x + n[0] * bw, bounds.min_y + n[1] * bh];
    let map_uv = |n: [f32; 2]| [uv_rect.min_x + n[0] * uw, uv_rect.min_y + n[1] * vh];

    UiTriangleGeometry {
        positions: [map_pos(a), map_pos(b), map_pos(c)],
        uvs: [map_uv(a), map_uv(b), map_uv(c)],
        color,
    }
}
