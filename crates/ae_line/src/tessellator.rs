// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Main CPU ribbon tessellator converting polyline control points into compact GPU buffers.
//!
//! Guarantees zero steady-state heap allocations via [`LineScratchBuffer`], exact `closed_loop`
//! UV seam duplication, inner bow-tie clamping, scale-independent width in `Local` space,
//! sub-pixel anti-aliasing width floors, and optional `LineLightingVertex` output.

use crate::adaptive::{AdaptiveSubdivideConfig, adaptive_subdivide};
use crate::cross_section::{
    apply_frame_twist, emit_custom_profile_geometry, emit_multi_plane_geometry, emit_tube_geometry,
};
use crate::frame::{RibbonFrameInput, RibbonFrameOutputs, build_ribbon_frames};
use crate::joins::{
    CapVertexParams, CornerMiterInput, compute_corner_miter, emit_corner_join, emit_end_cap,
    push_vertex,
};
use crate::sanitize::sanitize_control_points_with_indices;
use crate::spline::catmull_rom_subdivide;
use crate::types::{
    LineAabb, LineRibbonInput, LineScratchBuffer, LineTessellationStats, LineViewParams,
};
use ae_plugin_api::{
    LineCornerStyle, LineCrossSection, LineLightingMode, LinePointAttributes, LineRenderer,
    LineSpace, LineSubdivision, LineTextureMode, LineWidthMode,
};
use glam::Mat4;

/// Builds a borrowed [`LineRibbonInput`] directly from an ECS [`LineRenderer`] component and
/// `world_matrix`, optionally overriding `lighting_mode` (e.g. forcing `Lit` during model baking).
#[inline]
#[must_use]
pub fn ribbon_input_from_component(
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
        uv1_mode: line.uv1.texture_mode,
        subdivision: line.subdivision,
        cross_section: &line.cross_section,
        point_attributes: &line.point_attributes,
        twist_curve: &line.twist_curve,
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
    sanitize_control_points_with_indices(
        input.points,
        input.space,
        input.world_matrix,
        input.closed_loop,
        &mut scratch.sanitized_pts,
        &mut scratch.sanitized_src_indices,
    );
    if scratch.sanitized_pts.len() < 2 {
        return empty_stats();
    }

    let closed_seam = input.closed_loop && scratch.sanitized_pts.len() >= 3;
    build_spine(input, view, closed_seam, scratch);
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

    populate_widths_colors_and_twist(input, view, total_len, scratch);
    // On closed loops, redistribute any non-2pi twist mismatch linearly across arc length so the
    // seam normal closes continuously without ripping `Planar`, `MultiPlane`, or `Tube` geometry.
    if closed_seam && scratch.twist_rads.len() >= 2 && total_len > 1e-6 {
        let t0 = scratch.twist_rads[0];
        let t_end = scratch.twist_rads[scratch.twist_rads.len() - 1];
        let tau = core::f32::consts::TAU;
        let rem = (t_end - t0) - ((t_end - t0) / tau).round() * tau;
        if rem.abs() > 1e-5 {
            for (tw, &arc) in scratch
                .twist_rads
                .iter_mut()
                .zip(scratch.arc_lengths.iter())
            {
                *tw -= rem * (arc / total_len);
            }
        }
    }
    apply_frame_twist(
        &scratch.tangents,
        &mut scratch.normals,
        &mut scratch.sides,
        &scratch.twist_rads,
    );

    let emit_lighting = matches!(input.lighting_mode, LineLightingMode::Lit);
    let mut aabb = LineAabb::EMPTY;
    match input.cross_section {
        LineCrossSection::Planar => {
            emit_ribbon_geometry(input, closed_seam, emit_lighting, &mut aabb, scratch);
        }
        LineCrossSection::MultiPlane { planes } => {
            emit_multi_plane_geometry(*planes, closed_seam, emit_lighting, &mut aabb, scratch);
        }
        LineCrossSection::Tube { sides } => {
            emit_tube_geometry(*sides, closed_seam, emit_lighting, &mut aabb, scratch);
        }
        LineCrossSection::CustomProfile(profile) => {
            if !emit_custom_profile_geometry(
                profile,
                closed_seam,
                emit_lighting,
                &mut aabb,
                scratch,
            ) {
                emit_ribbon_geometry(input, closed_seam, emit_lighting, &mut aabb, scratch);
            }
        }
    }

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

/// Shared spine builder appending sanitized points (with optional Catmull-Rom subdivision
/// and explicit closed-loop seam duplicate) into `out`.
pub(crate) fn build_spine_points(
    sanitized_pts: &[glam::Vec3],
    subdivision: LineSubdivision,
    closed_seam: bool,
    out: &mut Vec<glam::Vec3>,
) {
    out.clear();
    match subdivision {
        LineSubdivision::None => {
            out.extend_from_slice(sanitized_pts);
            if closed_seam {
                // Explicit seam duplicate so the final vertex carries u = total_arc_len.
                out.push(sanitized_pts[0]);
            }
        }
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => {
            catmull_rom_subdivide(
                sanitized_pts,
                subdivisions_per_segment,
                alpha,
                closed_seam,
                out,
            );
        }
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px: _,
            max_depth,
        } => {
            let mut stack = Vec::new();
            let mut src_t = Vec::new();
            adaptive_subdivide(
                sanitized_pts,
                AdaptiveSubdivideConfig {
                    max_angle_deg,
                    max_screen_error_px: 0.0,
                    max_depth,
                },
                closed_seam,
                &LineViewParams::default(),
                &mut stack,
                out,
                &mut src_t,
            );
        }
    }
}

fn build_spine(
    input: &LineRibbonInput<'_>,
    view: &LineViewParams,
    closed_seam: bool,
    scratch: &mut LineScratchBuffer,
) {
    scratch.spine_src_t.clear();
    match input.subdivision {
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px,
            max_depth,
        } => {
            adaptive_subdivide(
                &scratch.sanitized_pts,
                AdaptiveSubdivideConfig {
                    max_angle_deg,
                    max_screen_error_px,
                    max_depth,
                },
                closed_seam,
                view,
                &mut scratch.adaptive_stack,
                &mut scratch.spine_pts,
                &mut scratch.spine_src_t,
            );
        }
        LineSubdivision::None => {
            build_spine_points(
                &scratch.sanitized_pts,
                input.subdivision,
                closed_seam,
                &mut scratch.spine_pts,
            );
            for i in 0..scratch.spine_pts.len() {
                scratch.spine_src_t.push(i as f32);
            }
        }
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            ..
        } => {
            build_spine_points(
                &scratch.sanitized_pts,
                input.subdivision,
                closed_seam,
                &mut scratch.spine_pts,
            );
            let steps = subdivisions_per_segment.clamp(1, 32) as f32;
            for i in 0..scratch.spine_pts.len() {
                scratch.spine_src_t.push(i as f32 / steps);
            }
        }
    }
}

fn eval_longitudinal_u(
    mode: LineTextureMode,
    arc: f32,
    total_len: f32,
    i: usize,
    seg_count: f32,
) -> f32 {
    match mode {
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
        scratch.u_coords.push(eval_longitudinal_u(
            input.texture_mode,
            arc,
            total_len,
            i,
            seg_count,
        ));
        scratch.uv1_coords.push(eval_longitudinal_u(
            input.uv1_mode,
            arc,
            total_len,
            i,
            seg_count,
        ));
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

fn populate_widths_colors_and_twist(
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

    for (idx, (pt, &arc)) in scratch
        .spine_pts
        .iter()
        .zip(scratch.arc_lengths.iter())
        .enumerate()
    {
        let t = (arc / total_len).clamp(0.0, 1.0);
        let src_p = scratch.spine_src_t.get(idx).copied().unwrap_or(idx as f32);
        let attr = sample_point_attributes(
            input.point_attributes,
            &scratch.sanitized_src_indices,
            src_p,
            closed_seam,
            src_count,
        );
        let curve_w = input.width_curve.sample(t) * attr.width_scale * width_mul * transform_scale;
        let base_c = input.color_gradient.sample(t);
        let mut color = [
            base_c[0] * attr.color[0],
            base_c[1] * attr.color[1],
            base_c[2] * attr.color[2],
            (base_c[3] * attr.color[3]).clamp(0.0, 1.0),
        ];
        let twist = input.twist_curve.sample(t) + attr.twist_rad;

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
        scratch.twist_rads.push(twist);
    }
}

struct CornerJoinSpec {
    outer_sign: f32,
    side_prev: glam::Vec3,
    side_next: glam::Vec3,
    incoming_tangent: glam::Vec3,
    outer_out: glam::Vec3,
    inner_pt: glam::Vec3,
}

struct CornerEval {
    left_pos: glam::Vec3,
    right_pos: glam::Vec3,
    join: Option<CornerJoinSpec>,
}

#[inline]
fn miter_dir_sign(miter_offset: glam::Vec3, inner_side: glam::Vec3) -> f32 {
    if miter_offset.dot(inner_side) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

fn evaluate_corner_at(
    input: &LineRibbonInput<'_>,
    scratch: &LineScratchBuffer,
    i: usize,
    closed_seam: bool,
) -> CornerEval {
    let n = scratch.spine_pts.len();
    let pos = scratch.spine_pts[i];
    let half_w = scratch.half_widths[i];
    let side = scratch.sides[i];
    let normal = scratch.normals[i];
    let tangent = scratch.tangents[i];

    let is_interior = i > 0 && i + 1 < n;
    let (p_prev, p_next) = if is_interior {
        (scratch.spine_pts[i - 1], scratch.spine_pts[i + 1])
    } else if closed_seam && n >= 3 {
        (scratch.spine_pts[n - 2], scratch.spine_pts[1])
    } else {
        return CornerEval {
            left_pos: pos - side * half_w,
            right_pos: pos + side * half_w,
            join: None,
        };
    };

    let prev_len = pos.distance(p_prev);
    let next_len = p_next.distance(pos);
    let t_prev = (pos - p_prev).normalize_or(tangent);
    let t_next = (p_next - pos).normalize_or(tangent);
    let s_prev = t_prev.cross(normal).normalize_or(side);
    let s_next = t_next.cross(normal).normalize_or(side);
    let outer_sign = if s_prev.dot(t_next) > 0.0 { -1.0 } else { 1.0 };
    let miter_limit = match input.corner_style {
        LineCornerStyle::Miter { limit } => limit,
        LineCornerStyle::Bevel | LineCornerStyle::Round { .. } => 4.0,
    };
    let (miter_offset, clipped) = compute_corner_miter(CornerMiterInput {
        t_prev,
        t_next,
        side_prev: s_prev,
        side_next: s_next,
        half_width: half_w,
        prev_seg_len: prev_len,
        next_seg_len: next_len,
        miter_limit,
    });

    if matches!(input.corner_style, LineCornerStyle::Miter { .. }) && !clipped {
        return CornerEval {
            left_pos: pos - miter_offset,
            right_pos: pos + miter_offset,
            join: None,
        };
    }

    // Separate incoming/outgoing outer edges strictly perpendicular to s_prev / s_next
    // so Bevel, Round, and clipped Miter corners have zero protrusion spikes and zero overlap.
    let is_hairpin = s_prev.dot(s_next) < -0.999;
    let inner_in = if is_hairpin {
        pos + s_prev * (-outer_sign * half_w)
    } else {
        pos + miter_offset * miter_dir_sign(miter_offset, s_prev * (-outer_sign))
    };
    let inner_out = if is_hairpin {
        pos + s_next * (-outer_sign * half_w)
    } else {
        inner_in
    };
    let outer_in = pos + s_prev * (outer_sign * half_w);
    let outer_out = pos + s_next * (outer_sign * half_w);
    CornerEval {
        left_pos: if outer_sign < 0.0 { outer_in } else { inner_in },
        right_pos: if outer_sign > 0.0 { outer_in } else { inner_in },
        join: Some(CornerJoinSpec {
            outer_sign,
            side_prev: s_prev,
            side_next: s_next,
            incoming_tangent: t_prev,
            outer_out,
            inner_pt: inner_out,
        }),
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
        scratch.current_u1 = scratch.uv1_coords[i];
        let side = scratch.sides[i];
        let normal = scratch.normals[i];
        let tangent = scratch.tangents[i];
        let lighting = emit_lighting.then_some((normal, tangent));

        let corner = evaluate_corner_at(input, scratch, i, closed_seam);

        let left_idx = scratch.vertices.len() as u32;
        push_vertex(
            scratch,
            aabb,
            corner.left_pos,
            color,
            [u, 0.0],
            [-1.0, 0.0],
            lighting,
        );
        let right_idx = scratch.vertices.len() as u32;
        push_vertex(
            scratch,
            aabb,
            corner.right_pos,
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

        if let Some(join) = corner.join {
            // Emit outer join fan once per corner (skip i=0 when closed because i=n-1 emits it).
            if i > 0 || !closed_seam {
                emit_corner_join(
                    scratch,
                    aabb,
                    input.corner_style,
                    CapVertexParams {
                        center: pos,
                        tangent: join.incoming_tangent,
                        side,
                        normal,
                        half_width: half_w,
                        color,
                        u,
                        emit_lighting,
                    },
                    join.side_prev,
                    join.side_next,
                    join.outer_sign,
                );
            }
            if i + 1 < n {
                let next_outer_idx = scratch.vertices.len() as u32;
                let outer_v = if join.outer_sign < 0.0 { 0.0 } else { 1.0 };
                push_vertex(
                    scratch,
                    aabb,
                    join.outer_out,
                    color,
                    [u, outer_v],
                    [join.outer_sign, 0.0],
                    lighting,
                );
                let next_inner_idx = scratch.vertices.len() as u32;
                push_vertex(
                    scratch,
                    aabb,
                    join.inner_pt,
                    color,
                    [u, 1.0 - outer_v],
                    [-join.outer_sign, 0.0],
                    lighting,
                );
                prev_l = if join.outer_sign < 0.0 {
                    next_outer_idx
                } else {
                    next_inner_idx
                };
                prev_r = if join.outer_sign > 0.0 {
                    next_outer_idx
                } else {
                    next_inner_idx
                };
            } else {
                prev_l = left_idx;
                prev_r = right_idx;
            }
        } else {
            prev_l = left_idx;
            prev_r = right_idx;
        }
    }

    if !closed_seam {
        scratch.current_u1 = scratch.uv1_coords[0];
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
        scratch.current_u1 = scratch.uv1_coords[n - 1];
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
