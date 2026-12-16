// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exact CPU quad generators for `PreserveAspect`, proportional `NineSlice`, and cropped `Tiled` images.

use super::types::{UiQuadGeometry, rect_bounds_and_uv_valid};
use ae_plugin_api::UiRect;

/// Hard cap guarding against degenerate microscopic tile sizes causing excessive quad emission.
pub const MAX_TILED_QUADS_PER_ELEMENT: usize = 4096;

#[inline]
fn clean_pos(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// Generates a single aspect-preserving centered quad fitted completely inside `bounds`.
///
/// Returns `None` if `bounds` or `texture_size` has non-finite or non-positive extents.
#[must_use]
pub fn generate_preserve_aspect_quad(
    bounds: UiRect,
    texture_size: [f32; 2],
    uv_rect: UiRect,
    color: [f32; 4],
) -> Option<UiQuadGeometry> {
    if !rect_bounds_and_uv_valid(bounds, uv_rect) {
        return None;
    }
    let bw = bounds.width();
    let bh = bounds.height();
    let tw = clean_pos(texture_size[0]);
    let th = clean_pos(texture_size[1]);
    if tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let scale = (bw / tw).min(bh / th);
    let draw_w = tw * scale;
    let draw_h = th * scale;
    let x0 = bounds.min_x + (bw - draw_w) * 0.5;
    let y0 = bounds.min_y + (bh - draw_h) * 0.5;
    Some(UiQuadGeometry {
        rect: UiRect::new(x0, y0, x0 + draw_w, y0 + draw_h),
        uv: uv_rect,
        color,
    })
}

/// Emits up to 9 sliced quads inside `bounds` keeping corner borders `[left, top, right, bottom]`
/// unstretched when possible and scaling margins down proportionally if `bounds` is smaller than
/// `left + right` or `top + bottom`.
pub fn generate_nine_slice_quads(
    bounds: UiRect,
    texture_size: [f32; 2],
    borders_px: [f32; 4],
    uv_rect: UiRect,
    color: [f32; 4],
    out: &mut Vec<UiQuadGeometry>,
) {
    out.clear();
    if !rect_bounds_and_uv_valid(bounds, uv_rect) {
        return;
    }
    let bw = bounds.width();
    let bh = bounds.height();
    let tw = clean_pos(texture_size[0]);
    let th = clean_pos(texture_size[1]);
    if tw <= 0.0 || th <= 0.0 {
        return;
    }

    let raw_l = clean_pos(borders_px[0]).min(tw);
    let raw_t = clean_pos(borders_px[1]).min(th);
    let raw_r = clean_pos(borders_px[2]).min((tw - raw_l).max(0.0));
    let raw_b = clean_pos(borders_px[3]).min((th - raw_t).max(0.0));

    let h_sum = raw_l + raw_r;
    let v_sum = raw_t + raw_b;
    let h_scale = if h_sum > bw && h_sum > 0.0 {
        bw / h_sum
    } else {
        1.0
    };
    let v_scale = if v_sum > bh && v_sum > 0.0 {
        bh / v_sum
    } else {
        1.0
    };
    let dl = raw_l * h_scale;
    let dr = raw_r * h_scale;
    let dt = raw_t * v_scale;
    let db = raw_b * v_scale;

    let xs = [
        bounds.min_x,
        bounds.min_x + dl,
        (bounds.max_x - dr).max(bounds.min_x + dl),
        bounds.max_x,
    ];
    let ys = [
        bounds.min_y,
        bounds.min_y + dt,
        (bounds.max_y - db).max(bounds.min_y + dt),
        bounds.max_y,
    ];

    let u_w = uv_rect.max_x - uv_rect.min_x;
    let u_h = uv_rect.max_y - uv_rect.min_y;
    let us = [
        uv_rect.min_x,
        uv_rect.min_x + (raw_l / tw) * u_w,
        uv_rect.max_x - (raw_r / tw) * u_w,
        uv_rect.max_x,
    ];
    let vs = [
        uv_rect.min_y,
        uv_rect.min_y + (raw_t / th) * u_h,
        uv_rect.max_y - (raw_b / th) * u_h,
        uv_rect.max_y,
    ];

    for row in 0..3 {
        if ys[row + 1] <= ys[row] + 1e-5 {
            continue;
        }
        for col in 0..3 {
            if xs[col + 1] <= xs[col] + 1e-5 {
                continue;
            }
            out.push(UiQuadGeometry {
                rect: UiRect::new(xs[col], ys[row], xs[col + 1], ys[row + 1]),
                uv: UiRect::new(us[col], vs[row], us[col + 1], vs[row + 1]),
                color,
            });
        }
    }
}

/// Emits tiled quads repeating `tile_size` across `bounds` with partial trailing edge UV clipping.
///
/// Caps emission strictly at [`MAX_TILED_QUADS_PER_ELEMENT`] to prevent OOM on degenerate tiny tiles.
pub fn generate_tiled_quads(
    bounds: UiRect,
    tile_size: [f32; 2],
    uv_rect: UiRect,
    color: [f32; 4],
    out: &mut Vec<UiQuadGeometry>,
) {
    out.clear();
    if !rect_bounds_and_uv_valid(bounds, uv_rect) {
        return;
    }
    let tw = clean_pos(tile_size[0]);
    let th = clean_pos(tile_size[1]);
    if tw <= 0.0 || th <= 0.0 {
        return;
    }

    let u_span = uv_rect.max_x - uv_rect.min_x;
    let v_span = uv_rect.max_y - uv_rect.min_y;

    let mut y = bounds.min_y;
    while y < bounds.max_y - 1e-5 {
        let cell_h = (bounds.max_y - y).min(th);
        let frac_v = cell_h / th;
        let v1 = uv_rect.min_y + v_span * frac_v;

        let mut x = bounds.min_x;
        while x < bounds.max_x - 1e-5 {
            if out.len() >= MAX_TILED_QUADS_PER_ELEMENT {
                return;
            }
            let cell_w = (bounds.max_x - x).min(tw);
            let frac_u = cell_w / tw;
            let u1 = uv_rect.min_x + u_span * frac_u;
            out.push(UiQuadGeometry {
                rect: UiRect::new(x, y, x + cell_w, y + cell_h),
                uv: UiRect::new(uv_rect.min_x, uv_rect.min_y, u1, v1),
                color,
            });
            x += tw;
        }
        y += th;
    }
}
