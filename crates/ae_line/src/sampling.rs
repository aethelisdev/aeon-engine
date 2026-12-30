// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-station attribute sampling (`width_curve`, `color_gradient`, `twist_curve`, and
//! `LinePointAttributes`) with index-aligned `NaN` sanitization and sub-pixel AA width clamping.

use crate::types::{LineRibbonInput, LineScratchBuffer, LineViewParams};
use ae_plugin_api::{LinePointAttributes, LineSpace, LineTextureMode, LineWidthMode};

/// Evaluates longitudinal `u` texture coordinate according to `mode`.
#[inline]
#[must_use]
pub(crate) fn eval_longitudinal_u(
    mode: LineTextureMode,
    arc: f32,
    total_len: f32,
    vertex_idx: usize,
    seg_count: f32,
) -> f32 {
    match mode {
        LineTextureMode::Stretch => (arc / total_len).clamp(0.0, 1.0),
        LineTextureMode::Tile { units_per_repeat } => {
            let unit = if units_per_repeat.is_finite() && units_per_repeat > 1e-4 {
                units_per_repeat
            } else {
                1.0
            };
            arc / unit
        }
        LineTextureMode::DistributePerSegment => (vertex_idx as f32) / seg_count,
        LineTextureMode::RepeatPerSegment { repeats } => {
            let r = if repeats.is_finite() && repeats > 0.0 {
                repeats
            } else {
                1.0
            };
            (vertex_idx as f32) * r
        }
    }
}

/// Computes cumulative arc lengths and dual longitudinal UV coordinates (`u0`, `uv1`).
pub(crate) fn compute_arc_lengths_and_uvs(
    input: &LineRibbonInput<'_>,
    scratch: &mut LineScratchBuffer,
) {
    let n = scratch.spine_pts.len();
    let mut accum = 0.0_f32;
    scratch.arc_lengths.push(0.0);
    for i in 1..n {
        accum += scratch.spine_pts[i - 1].distance(scratch.spine_pts[i]);
        scratch.arc_lengths.push(accum);
    }
    let total_len = accum.max(1e-6);
    let seg_count = (n - 1).max(1) as f32;
    let same_uv_mode = input.uv1_mode == input.texture_mode;

    for (i, &arc) in scratch.arc_lengths.iter().enumerate() {
        scratch.u_coords.push(eval_longitudinal_u(
            input.texture_mode,
            arc,
            total_len,
            i,
            seg_count,
        ));
    }
    if same_uv_mode {
        scratch.uv1_coords.extend_from_slice(&scratch.u_coords);
    } else {
        for (i, &arc) in scratch.arc_lengths.iter().enumerate() {
            scratch.uv1_coords.push(eval_longitudinal_u(
                input.uv1_mode,
                arc,
                total_len,
                i,
                seg_count,
            ));
        }
    }
}

fn sample_point_attributes(
    attrs: &[LinePointAttributes],
    src_indices: &[usize],
    src_param: f32,
    closed_seam: bool,
    src_count: usize,
) -> LinePointAttributes {
    if attrs.is_empty() || !src_param.is_finite() || src_count == 0 {
        return LinePointAttributes::default();
    }
    let get = |compact_idx: usize| -> LinePointAttributes {
        let orig_idx = src_indices.get(compact_idx).copied().unwrap_or(compact_idx);
        let mut a = attrs.get(orig_idx).copied().unwrap_or_default();
        a.sanitize();
        a
    };
    let max_idx = if closed_seam && src_count >= 3 {
        src_count
    } else {
        src_count.saturating_sub(1)
    };
    let p = src_param.clamp(0.0, max_idx as f32);
    let i0 = p.floor() as usize;
    let frac = p - (i0 as f32);
    let a0 = get(if closed_seam { i0 % src_count } else { i0 });
    let i1 = i0 + 1;
    let a1 = get(if closed_seam {
        i1 % src_count
    } else {
        i1.min(src_count.saturating_sub(1))
    });
    LinePointAttributes {
        width_scale: a0.width_scale + (a1.width_scale - a0.width_scale) * frac,
        color: [
            a0.color[0] + (a1.color[0] - a0.color[0]) * frac,
            a0.color[1] + (a1.color[1] - a0.color[1]) * frac,
            a0.color[2] + (a1.color[2] - a0.color[2]) * frac,
            a0.color[3] + (a1.color[3] - a0.color[3]) * frac,
        ],
        twist_rad: a0.twist_rad + (a1.twist_rad - a0.twist_rad) * frac,
    }
}

/// Evaluates `half_widths`, `colors`, and `twist_rads` for every spine station.
///
/// Fast-paths away per-point attribute interpolation and twist curve lookup when empty.
pub(crate) fn populate_widths_colors_and_twist(
    input: &LineRibbonInput<'_>,
    view: &LineViewParams,
    total_len: f32,
    scratch: &mut LineScratchBuffer,
) {
    let width_mul = if input.width_multiplier.is_finite() && input.width_multiplier > 0.0 {
        input.width_multiplier
    } else {
        0.0
    };
    let transform_scale =
        if matches!(input.space, LineSpace::Local) && input.scale_width_with_transform {
            let sx = input.world_matrix.x_axis.truncate().length();
            let sy = input.world_matrix.y_axis.truncate().length();
            let sz = input.world_matrix.z_axis.truncate().length();
            let avg = (sx + sy + sz) / 3.0;
            if avg.is_finite() && avg > 0.0 {
                avg
            } else {
                1.0
            }
        } else {
            1.0
        };
    let min_px = if input.min_screen_width_px.is_finite() && input.min_screen_width_px > 0.0 {
        input.min_screen_width_px
    } else {
        0.0
    };
    let closed_seam = input.closed_loop && scratch.sanitized_pts.len() >= 3;
    let src_count = scratch.sanitized_pts.len();
    let has_attrs = !input.point_attributes.is_empty();
    let has_twist_curve = !input.twist_curve.keys.is_empty();
    let const_width = {
        let keys = &input.width_curve.keys;
        if keys.len() <= 1 {
            Some(input.width_curve.sample(0.0) * width_mul * transform_scale)
        } else if keys.len() == 2
            && keys[0].value.is_finite()
            && keys[1].value.is_finite()
            && keys[0].value == keys[1].value
            && keys[0].out_tangent == 0.0
            && keys[1].in_tangent == 0.0
        {
            Some(keys[0].value.max(0.0) * width_mul * transform_scale)
        } else {
            None
        }
    };
    let const_color = {
        let stops = &input.color_gradient.stops;
        if stops.len() <= 1 {
            Some(input.color_gradient.sample(0.0))
        } else if stops.len() == 2
            && stops[0].color == stops[1].color
            && stops[0].color.iter().all(|c| c.is_finite() && *c >= 0.0)
        {
            Some(stops[0].color)
        } else {
            None
        }
    };
    let inv_total_len = 1.0 / total_len.max(1e-6);

    let push_twist = has_attrs || has_twist_curve;
    for (idx, (pt, &arc)) in scratch
        .spine_pts
        .iter()
        .zip(scratch.arc_lengths.iter())
        .enumerate()
    {
        let t = (arc * inv_total_len).clamp(0.0, 1.0);
        let curve_w_base = const_width
            .unwrap_or_else(|| input.width_curve.sample(t) * width_mul * transform_scale);
        let base_c = const_color.unwrap_or_else(|| input.color_gradient.sample(t));
        let (curve_w, mut color, twist) = if push_twist {
            let src_p = scratch.spine_src_t.get(idx).copied().unwrap_or(idx as f32);
            let attr = if has_attrs {
                sample_point_attributes(
                    input.point_attributes,
                    &scratch.sanitized_src_indices,
                    src_p,
                    closed_seam,
                    src_count,
                )
            } else {
                LinePointAttributes::default()
            };
            let twist_c = if has_twist_curve {
                input.twist_curve.sample(t)
            } else {
                0.0
            };
            (
                curve_w_base * attr.width_scale,
                [
                    base_c[0] * attr.color[0],
                    base_c[1] * attr.color[1],
                    base_c[2] * attr.color[2],
                    (base_c[3] * attr.color[3]).clamp(0.0, 1.0),
                ],
                twist_c + attr.twist_rad,
            )
        } else {
            (
                curve_w_base,
                [base_c[0], base_c[1], base_c[2], base_c[3].clamp(0.0, 1.0)],
                0.0,
            )
        };

        let world_w = match input.width_mode {
            LineWidthMode::World => {
                if min_px > 0.0 {
                    let px_per_unit = view.pixels_per_world_unit(*pt);
                    let raw_px = curve_w * px_per_unit;
                    if raw_px < min_px {
                        color[3] *= (raw_px / min_px).clamp(0.0, 1.0);
                        min_px / px_per_unit
                    } else {
                        curve_w
                    }
                } else {
                    curve_w
                }
            }
            LineWidthMode::ScreenPixels => {
                let px_per_unit = view.pixels_per_world_unit(*pt);
                let clamped_px = curve_w.max(min_px);
                if curve_w < min_px && min_px > 0.0 {
                    color[3] *= (curve_w / min_px).clamp(0.0, 1.0);
                }
                clamped_px / px_per_unit
            }
        };

        scratch.half_widths.push(world_w.max(0.0) * 0.5);
        scratch.colors.push(color);
        if push_twist {
            scratch.twist_rads.push(twist);
        }
    }
}
