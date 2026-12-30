// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Main CPU ribbon tessellator converting polyline control points into compact GPU buffers.
//!
//! Guarantees zero steady-state heap allocations via [`LineScratchBuffer`], exact `closed_loop`
//! UV seam duplication, inner bow-tie clamping, scale-independent width in `Local` space,
//! sub-pixel anti-aliasing width floors, and optional `LineLightingVertex` output.

use crate::frame::{RibbonFrameInput, RibbonFrameOutputs, build_ribbon_frames};
use crate::joins::{
    CapVertexParams, CornerMiterInput, compute_corner_miter, emit_corner_join, emit_end_cap,
    push_vertex,
};
use crate::sanitize::sanitize_control_points;
use crate::spline::catmull_rom_subdivide;
use crate::types::{
    LineAabb, LineRibbonInput, LineScratchBuffer, LineTessellationStats, LineViewParams,
};
use ae_plugin_api::{
    LineCornerStyle, LineLightingMode, LineRenderer, LineSpace, LineSubdivision, LineTextureMode,
    LineWidthMode,
};
use glam::Mat4;

/// Builds a borrowed [`LineRibbonInput`] from an ECS [`LineRenderer`] with optional lighting override.
#[inline]
pub(crate) fn ribbon_input_from_component(
    line: &LineRenderer,
    world_matrix: Mat4,
    lighting_override: Option<LineLightingMode>,
) -> LineRibbonInput<'_> {
    LineRibbonInput {
        points: &line.points,
        world_matrix,
        space: line.space,
        scale_width_with_transform: line.scale_width_with_transform,
        closed_loop: line.closed_loop,
        alignment: line.alignment,
        width_mode: line.width_mode,
        width_multiplier: line.width_multiplier,
        min_screen_width_px: line.min_screen_width_px,
        width_curve: &line.width_curve,
        color_gradient: &line.color_gradient,
        lighting_mode: lighting_override.unwrap_or(line.lighting_mode),
        corner_style: line.corner_style,
        cap_style: line.cap_style,
        texture_mode: line.texture_mode,
        subdivision: line.subdivision,
    }
}

/// Tessellates an ECS [`LineRenderer`] component into `scratch`.
pub fn tessellate_line_renderer(
    line: &LineRenderer,
    world_matrix: Mat4,
    view: &LineViewParams,
    scratch: &mut LineScratchBuffer,
) -> LineTessellationStats {
    if !line.enabled {
        scratch.clear();
        return empty_stats();
    }
    tessellate_ribbon(
        &ribbon_input_from_component(line, world_matrix, None),
        view,
        scratch,
    )
}

/// Tessellates a component-agnostic [`LineRibbonInput`] into `scratch`.
///
/// Reuses all internal/output allocations inside `scratch` so steady-state frames allocate
/// zero bytes on the heap.
pub fn tessellate_ribbon(
    input: &LineRibbonInput<'_>,
    view: &LineViewParams,
    scratch: &mut LineScratchBuffer,
) -> LineTessellationStats {
    scratch.clear();
    sanitize_control_points(
        input.points,
        input.space,
        input.world_matrix,
        input.closed_loop,
        &mut scratch.sanitized_pts,
    );
    if scratch.sanitized_pts.len() < 2 {
        return empty_stats();
    }

    let closed_seam = input.closed_loop && scratch.sanitized_pts.len() >= 3;
    build_spine(input, closed_seam, scratch);
    if scratch.spine_pts.len() < 2 {
        return empty_stats();
    }

    compute_arc_lengths_and_uvs(input, scratch);
    let total_len = scratch.arc_lengths.last().copied().unwrap_or(0.0);
    if total_len <= 1e-8 {
        return empty_stats();
    }

    build_ribbon_frames(
        RibbonFrameInput {
            spine: &scratch.spine_pts,
            arc_lengths: &scratch.arc_lengths,
            alignment: input.alignment,
            world_matrix: input.world_matrix,
            view,
            closed_seam,
        },
        RibbonFrameOutputs {
            tangents: &mut scratch.tangents,
            normals: &mut scratch.normals,
            sides: &mut scratch.sides,
        },
    );

    populate_widths_and_colors(input, view, total_len, scratch);

    let emit_lighting = matches!(input.lighting_mode, LineLightingMode::Lit);
    let mut aabb = LineAabb::EMPTY;
    emit_ribbon_geometry(input, closed_seam, emit_lighting, &mut aabb, scratch);

    LineTessellationStats {
        aabb,
        total_arc_length: total_len,
        vertex_count: scratch.vertices.len(),
        index_count: scratch.indices.len(),
    }
}

fn empty_stats() -> LineTessellationStats {
    LineTessellationStats {
        aabb: LineAabb::EMPTY,
        total_arc_length: 0.0,
        vertex_count: 0,
        index_count: 0,
    }
}

fn build_spine(input: &LineRibbonInput<'_>, closed_seam: bool, scratch: &mut LineScratchBuffer) {
    match input.subdivision {
        LineSubdivision::None => {
            scratch.spine_pts.extend_from_slice(&scratch.sanitized_pts);
            if closed_seam {
                // Explicit seam duplicate so the final vertex carries u = total_arc_len.
                let first = scratch.sanitized_pts[0];
                scratch.spine_pts.push(first);
            }
        }
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => {
            catmull_rom_subdivide(
                &scratch.sanitized_pts,
                subdivisions_per_segment,
                alpha,
                closed_seam,
                &mut scratch.spine_pts,
            );
        }
    }
}

fn compute_arc_lengths_and_uvs(input: &LineRibbonInput<'_>, scratch: &mut LineScratchBuffer) {
    let n = scratch.spine_pts.len();
    let mut accum = 0.0_f32;
    scratch.arc_lengths.push(0.0);
    for i in 1..n {
        accum += scratch.spine_pts[i - 1].distance(scratch.spine_pts[i]);
        scratch.arc_lengths.push(accum);
    }
    let total_len = accum.max(1e-6);
    let seg_count = (n - 1).max(1) as f32;

    for (i, &arc) in scratch.arc_lengths.iter().enumerate() {
        let u = match input.texture_mode {
            LineTextureMode::Stretch => arc / total_len,
            LineTextureMode::Tile { units_per_repeat } => {
                let period = if units_per_repeat.is_finite() && units_per_repeat > 1e-6 {
                    units_per_repeat
                } else {
                    1.0
                };
                arc / period
            }
            LineTextureMode::DistributePerSegment => i as f32 / seg_count,
            LineTextureMode::RepeatPerSegment { repeats } => {
                let r = if repeats.is_finite() && repeats > 1e-6 {
                    repeats
                } else {
                    1.0
                };
                i as f32 * r
            }
        };
        scratch.u_coords.push(u);
    }
}

fn populate_widths_and_colors(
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

    for (pt, &arc) in scratch.spine_pts.iter().zip(scratch.arc_lengths.iter()) {
        let t = (arc / total_len).clamp(0.0, 1.0);
        let curve_w = input.width_curve.sample(t) * width_mul * transform_scale;
        let mut color = input.color_gradient.sample(t);

        let world_w = match input.width_mode {
            LineWidthMode::World => {
                if min_px > 0.0 {
                    let px_per_unit = view.pixels_per_world_unit(*pt);
                    let raw_px = curve_w * px_per_unit;
                    if raw_px < min_px {
                        let alpha_scale = (raw_px / min_px).clamp(0.0, 1.0);
                        color[3] *= alpha_scale;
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
    }
}

fn emit_ribbon_geometry(
    input: &LineRibbonInput<'_>,
    closed_seam: bool,
    emit_lighting: bool,
    aabb: &mut LineAabb,
    scratch: &mut LineScratchBuffer,
) {
    let n = scratch.spine_pts.len();
    let mut left_indices_start = 0u32;
    let mut right_indices_start = 1u32;
    let mut prev_l = 0u32;
    let mut prev_r = 0u32;

    for i in 0..n {
        let pos = scratch.spine_pts[i];
        let half_w = scratch.half_widths[i];
        let color = scratch.colors[i];
        let u = scratch.u_coords[i];
        let side = scratch.sides[i];
        let normal = scratch.normals[i];
        let tangent = scratch.tangents[i];
        let lighting = emit_lighting.then_some((normal, tangent));

        let is_interior = i > 0 && i + 1 < n;
        let (offset_vec, needs_join, outer_sign, side_prev, side_next) = if is_interior {
            let p_prev = scratch.spine_pts[i - 1];
            let p_next = scratch.spine_pts[i + 1];
            let prev_len = pos.distance(p_prev);
            let next_len = p_next.distance(pos);
            let t_prev = (pos - p_prev).normalize_or(tangent);
            let t_next = (p_next - pos).normalize_or(tangent);
            let s_prev = t_prev.cross(normal).normalize_or(side);
            let s_next = t_next.cross(normal).normalize_or(side);
            let outer_sign = if s_prev.dot(t_next) > 0.0 { -1.0 } else { 1.0 };

            match input.corner_style {
                LineCornerStyle::Miter { limit } => {
                    let (miter, clipped) = compute_corner_miter(CornerMiterInput {
                        t_prev,
                        t_next,
                        side_prev: s_prev,
                        side_next: s_next,
                        half_width: half_w,
                        prev_seg_len: prev_len,
                        next_seg_len: next_len,
                        miter_limit: limit,
                    });
                    if clipped {
                        (side * half_w, true, outer_sign, s_prev, s_next)
                    } else {
                        (miter * half_w, false, outer_sign, s_prev, s_next)
                    }
                }
                LineCornerStyle::Bevel | LineCornerStyle::Round { .. } => {
                    (side * half_w, true, outer_sign, s_prev, s_next)
                }
            }
        } else {
            (side * half_w, false, 1.0, side, side)
        };

        let left_idx = scratch.vertices.len() as u32;
        push_vertex(
            scratch,
            aabb,
            pos - offset_vec,
            color,
            [u, 0.0],
            [-1.0, 0.0],
            lighting,
        );
        let right_idx = scratch.vertices.len() as u32;
        push_vertex(
            scratch,
            aabb,
            pos + offset_vec,
            color,
            [u, 1.0],
            [1.0, 0.0],
            lighting,
        );

        if i == 0 {
            left_indices_start = left_idx;
            right_indices_start = right_idx;
        } else {
            scratch
                .indices
                .extend_from_slice(&[prev_l, prev_r, left_idx, prev_r, right_idx, left_idx]);
        }

        if needs_join {
            emit_corner_join(
                scratch,
                aabb,
                input.corner_style,
                CapVertexParams {
                    center: pos,
                    tangent,
                    side,
                    normal,
                    half_width: half_w,
                    color,
                    u,
                    emit_lighting,
                },
                side_prev,
                side_next,
                outer_sign,
            );
        }

        prev_l = left_idx;
        prev_r = right_idx;
    }

    if closed_seam {
        // Emit closing corner join at the seam (u = total_arc_len side stays separate from u = 0).
        let pos0 = scratch.spine_pts[0];
        let p_prev = scratch.spine_pts[n - 2];
        let p_next = scratch.spine_pts[1];
        let t_prev = (pos0 - p_prev).normalize_or(scratch.tangents[0]);
        let t_next = (p_next - pos0).normalize_or(scratch.tangents[0]);
        let normal0 = scratch.normals[0];
        let s_prev = t_prev.cross(normal0).normalize_or(scratch.sides[0]);
        let s_next = t_next.cross(normal0).normalize_or(scratch.sides[0]);
        let outer_sign = if s_prev.dot(t_next) > 0.0 { -1.0 } else { 1.0 };
        emit_corner_join(
            scratch,
            aabb,
            input.corner_style,
            CapVertexParams {
                center: pos0,
                tangent: scratch.tangents[0],
                side: scratch.sides[0],
                normal: normal0,
                half_width: scratch.half_widths[n - 1],
                color: scratch.colors[n - 1],
                u: scratch.u_coords[n - 1],
                emit_lighting,
            },
            s_prev,
            s_next,
            outer_sign,
        );
    } else {
        emit_end_cap(
            scratch,
            aabb,
            input.cap_style,
            CapVertexParams {
                center: scratch.spine_pts[0],
                tangent: scratch.tangents[0],
                side: scratch.sides[0],
                normal: scratch.normals[0],
                half_width: scratch.half_widths[0],
                color: scratch.colors[0],
                u: scratch.u_coords[0],
                emit_lighting,
            },
            left_indices_start,
            right_indices_start,
            -1.0,
        );
        emit_end_cap(
            scratch,
            aabb,
            input.cap_style,
            CapVertexParams {
                center: scratch.spine_pts[n - 1],
                tangent: scratch.tangents[n - 1],
                side: scratch.sides[n - 1],
                normal: scratch.normals[n - 1],
                half_width: scratch.half_widths[n - 1],
                color: scratch.colors[n - 1],
                u: scratch.u_coords[n - 1],
                emit_lighting,
            },
            prev_l,
            prev_r,
            1.0,
        );
    }
}
