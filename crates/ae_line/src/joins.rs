// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Ribbon corner join builders (`Miter`, `Bevel`, `Round`) and end-cap builders (`Flat`, `Square`, `Round`).
//!
//! All rounded fans expand outer arc vertices radially by `1 / cos(step / 2)` (with automatic
//! subdivision ensuring `step <= PI / 2`) so the smooth SDF unit circle `dist == 1.0` sits
//! strictly inside the rasterized triangle fan even at low segment counts.

use crate::half::{pack_hdr_rgba_f16, pack_sdf_edge};
use crate::types::{LineAabb, LineScratchBuffer};
use crate::vertex::{LineLightingVertex, LineUv1Vertex, LineVertex};
use ae_plugin_api::{LineCapStyle, LineCornerStyle};
use core::f32::consts::{FRAC_PI_2, PI};
use glam::Vec3;

/// Per-vertex styling and orientation attributes shared while emitting join/cap vertices.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CapVertexParams {
    pub center: Vec3,
    pub tangent: Vec3,
    pub side: Vec3,
    pub normal: Vec3,
    pub half_width: f32,
    pub color: [f32; 4],
    pub u: f32,
    pub emit_lighting: bool,
}

/// Pre-packed IEEE-754 `f16` representation of `0.0`.
pub(crate) const SDF_ZERO_F16: [u16; 2] = [0x0000, 0x0000];
/// Pre-packed IEEE-754 `f16` representation of `[-1.0, 0.0]`.
pub(crate) const SDF_LEFT_F16: [u16; 2] = [0xBC00, 0x0000];
/// Pre-packed IEEE-754 `f16` representation of `[+1.0, 0.0]`.
pub(crate) const SDF_RIGHT_F16: [u16; 2] = [0x3C00, 0x0000];

/// Pushes one ribbon vertex using pre-packed `f16` color and SDF edge coordinates.
#[inline]
pub(crate) fn push_vertex_packed(
    scratch: &mut LineScratchBuffer,
    aabb: &mut LineAabb,
    pos: Vec3,
    color_hdr_f16: [u16; 4],
    uv: [f32; 2],
    sdf_edge: [u16; 2],
    lighting: Option<(Vec3, Vec3)>,
) {
    aabb.include_sphere(pos, 0.0);
    scratch.vertices.push(LineVertex {
        position: pos.to_array(),
        color_hdr_f16,
        uv,
        sdf_edge,
    });
    scratch.uv1_vertices.push(LineUv1Vertex {
        uv1: [scratch.current_u1, uv[1]],
    });
    if let Some((normal, tangent)) = lighting {
        scratch.lighting_vertices.push(LineLightingVertex {
            normal_f16: pack_hdr_rgba_f16([normal.x, normal.y, normal.z, 0.0]),
            tangent_f16: pack_hdr_rgba_f16([tangent.x, tangent.y, tangent.z, 1.0]),
        });
    }
}

/// Pushes one ribbon vertex (and optional lighting vertex when `emit_lighting` is `true`).
#[inline]
pub(crate) fn push_vertex(
    scratch: &mut LineScratchBuffer,
    aabb: &mut LineAabb,
    pos: Vec3,
    color: [f32; 4],
    uv: [f32; 2],
    sdf_edge: [f32; 2],
    lighting: Option<(Vec3, Vec3)>,
) {
    push_vertex_packed(
        scratch,
        aabb,
        pos,
        pack_hdr_rgba_f16(color),
        uv,
        pack_sdf_edge(sdf_edge),
        lighting,
    );
}

/// Geometric inputs for computing a clamped corner miter vector via [`compute_corner_miter`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct CornerMiterInput {
    pub t_prev: Vec3,
    pub t_next: Vec3,
    pub side_prev: Vec3,
    pub side_next: Vec3,
    pub half_width: f32,
    pub prev_seg_len: f32,
    pub next_seg_len: f32,
    pub miter_limit: f32,
}

/// Computes the true inner-edge projection (`half_w * tan(turn_angle / 2)`) and safe miter
/// offset for a corner between incoming tangent `t_prev` and outgoing tangent `t_next`.
///
/// Uses `tan(turn / 2)` for inner bow-tie detection so gently curving subdivided splines
/// (`seg_len < half_w`) never spuriously fall back to bevel joins. Returns `(offset_vec, clipped)`.
#[must_use]
pub(crate) fn compute_corner_miter(input: CornerMiterInput) -> (Vec3, bool) {
    let CornerMiterInput {
        t_prev,
        t_next,
        side_prev,
        side_next,
        half_width,
        prev_seg_len,
        next_seg_len,
        miter_limit,
    } = input;
    let turn_dot = t_prev.dot(t_next).clamp(-1.0, 1.0);
    if turn_dot < -0.999 {
        return (side_prev * half_width, true);
    }
    let avg_side = side_prev + side_next;
    let avg_len_sq = avg_side.length_squared();
    if avg_len_sq <= 1e-8 {
        return (side_prev * half_width, true);
    }
    let miter_dir = avg_side / avg_len_sq.sqrt();
    let cos_half = miter_dir.dot(side_prev).abs();
    if cos_half <= 1e-4 {
        return (side_prev * half_width, true);
    }
    let raw_len = half_width / cos_half;
    let max_outer = half_width * miter_limit.max(1.0);
    let max_inner_seg = prev_seg_len.min(next_seg_len) * 0.999;
    // True projection of the inner corner along each adjacent segment is half_w * tan(turn / 2).
    let inner_proj = half_width * ((1.0 - turn_dot) / (1.0 + turn_dot).max(1e-6)).sqrt();
    let exceeds_outer = raw_len > max_outer;
    let exceeds_inner = half_width > 0.0 && inner_proj > max_inner_seg;
    if exceeds_outer || exceeds_inner {
        let clamped_len = if exceeds_inner {
            raw_len.min(max_outer).min(max_inner_seg)
        } else {
            raw_len.min(max_outer)
        };
        return (miter_dir * clamped_len, true);
    }
    (miter_dir * raw_len, false)
}

/// Computes the exact circumscribing outer radius scale `1 / cos(step / 2)` for an angular fan.
///
/// Automatically subdivides whenever `step > PI / 2` so corner expansion stays compact (`<= √2`)
/// and exact in `Float16x2` `sdf_edge` attributes without clamping.
#[inline]
#[must_use]
pub(crate) fn round_fan_steps_and_scale(arc_angle: f32, requested_segments: u8) -> (usize, f32) {
    let abs_arc = arc_angle.abs().min(PI);
    let min_for_pack_limit = (abs_arc / FRAC_PI_2).ceil() as usize;
    let segments = min_for_pack_limit
        .max(requested_segments.clamp(1, 16) as usize)
        .clamp(2, 32);
    let step = abs_arc / segments as f32;
    let half_cos = (step * 0.5).cos().max(0.707_106_77);
    (segments, 1.0 / half_cos)
}

/// Emits an open-endpoint cap (`Flat` is a no-op; `Square` extends outward; `Round` emits a
/// circumscribing SDF semicircle fan).
///
/// `outward_sign` must be `-1.0` for the start endpoint and `+1.0` for the end endpoint.
pub(crate) fn emit_end_cap(
    scratch: &mut LineScratchBuffer,
    aabb: &mut LineAabb,
    cap: LineCapStyle,
    params: CapVertexParams,
    left_idx: u32,
    right_idx: u32,
    outward_sign: f32,
) {
    if params.half_width <= 0.0 {
        return;
    }
    let out_dir = params.tangent * outward_sign;
    let lighting = params
        .emit_lighting
        .then_some((params.normal, params.tangent));
    match cap {
        LineCapStyle::Flat => {}
        LineCapStyle::Square => {
            let ext = out_dir * params.half_width;
            let base = scratch.vertices.len() as u32;
            // Use transverse-only sdf_edge [±1.0, 0.0] matching body quads so Square cap corners
            // stay crisp instead of being rounded by length(vec2(±1, ±1)) = sqrt(2).
            push_vertex(
                scratch,
                aabb,
                params.center - params.side * params.half_width + ext,
                params.color,
                [params.u, 0.0],
                [-1.0, 0.0],
                lighting,
            );
            push_vertex(
                scratch,
                aabb,
                params.center + params.side * params.half_width + ext,
                params.color,
                [params.u, 1.0],
                [1.0, 0.0],
                lighting,
            );
            if outward_sign < 0.0 {
                scratch.indices.extend_from_slice(&[
                    base,
                    base + 1,
                    left_idx,
                    base + 1,
                    right_idx,
                    left_idx,
                ]);
            } else {
                scratch.indices.extend_from_slice(&[
                    left_idx,
                    right_idx,
                    base,
                    right_idx,
                    base + 1,
                    base,
                ]);
            }
        }
        LineCapStyle::Round { segments } => {
            let (seg_count, r_outer) = round_fan_steps_and_scale(PI, segments);
            let center_idx = scratch.vertices.len() as u32;
            push_vertex(
                scratch,
                aabb,
                params.center,
                params.color,
                [params.u, 0.5],
                [0.0, 0.0],
                lighting,
            );
            let first_arc_idx = scratch.vertices.len() as u32;
            for step_i in 0..=seg_count {
                let theta = PI * (step_i as f32 / seg_count as f32);
                let cos_t = theta.cos();
                let sin_t = theta.sin();
                // Push arc vertices outward by r_outer = 1 / cos(step / 2) so SDF dist == 1 stays inside.
                let dir_world = params.side * cos_t + out_dir * sin_t;
                let pos = params.center + dir_world * (params.half_width * r_outer);
                let sdf = [cos_t * r_outer, sin_t * r_outer];
                // Map angular cosine directly onto [0.0, 1.0] so low-segment fans span full V range.
                let v_coord = (0.5 + 0.5 * cos_t).clamp(0.0, 1.0);
                push_vertex(
                    scratch,
                    aabb,
                    pos,
                    params.color,
                    [params.u, v_coord],
                    sdf,
                    lighting,
                );
            }
            for step_i in 0..seg_count as u32 {
                let a = first_arc_idx + step_i;
                let b = a + 1;
                if outward_sign < 0.0 {
                    scratch.indices.extend_from_slice(&[center_idx, b, a]);
                } else {
                    scratch.indices.extend_from_slice(&[center_idx, a, b]);
                }
            }
        }
    }
}

/// Emits an outer corner join (`Bevel` or `Round`) across the gap between incoming and outgoing
/// segment edges when miter extension is unavailable or explicitly disabled.
///
/// Returns the pivot vertex index (`params.center`) when a join was emitted so the caller can
/// stitch the adjacent inner/outer quad edges to `center` without leaving triangular corner holes.
pub(crate) fn emit_corner_join(
    scratch: &mut LineScratchBuffer,
    aabb: &mut LineAabb,
    corner_style: LineCornerStyle,
    params: CapVertexParams,
    side_prev: Vec3,
    side_next: Vec3,
    outer_sign: f32,
) -> Option<u32> {
    if params.half_width <= 0.0 {
        return None;
    }
    let dir0 = side_prev * outer_sign;
    let dir1 = side_next * outer_sign;
    let dot = dir0.dot(dir1).clamp(-1.0, 1.0);
    let arc_angle = dot.acos();
    if arc_angle < 1e-3 {
        return None;
    }
    let lighting = params
        .emit_lighting
        .then_some((params.normal, params.tangent));
    let center_idx = scratch.vertices.len() as u32;
    push_vertex(
        scratch,
        aabb,
        params.center,
        params.color,
        [params.u, 0.5],
        [0.0, 0.0],
        lighting,
    );

    match corner_style {
        LineCornerStyle::Miter { .. } | LineCornerStyle::Bevel => {
            let i0 = scratch.vertices.len() as u32;
            push_vertex(
                scratch,
                aabb,
                params.center + dir0 * params.half_width,
                params.color,
                [params.u, if outer_sign < 0.0 { 0.0 } else { 1.0 }],
                [outer_sign, 0.0],
                lighting,
            );
            push_vertex(
                scratch,
                aabb,
                params.center + dir1 * params.half_width,
                params.color,
                [params.u, if outer_sign < 0.0 { 0.0 } else { 1.0 }],
                [outer_sign, 0.0],
                lighting,
            );
            if outer_sign > 0.0 {
                scratch.indices.extend_from_slice(&[center_idx, i0, i0 + 1]);
            } else {
                scratch.indices.extend_from_slice(&[center_idx, i0 + 1, i0]);
            }
        }
        LineCornerStyle::Round { segments } => {
            let (seg_count, r_outer) = round_fan_steps_and_scale(arc_angle, segments);
            let axis_x = dir0.normalize_or(params.side);
            let ortho_raw = dir1 - axis_x * dir1.dot(axis_x);
            // Fall back to incoming tangent on 180° hairpins so the arc sweeps outward.
            let axis_y = ortho_raw.normalize_or(params.tangent);
            let first = scratch.vertices.len() as u32;
            for step_i in 0..=seg_count {
                let theta = arc_angle * (step_i as f32 / seg_count as f32);
                let cos_t = theta.cos();
                let sin_t = theta.sin();
                let dir_world = (axis_x * cos_t + axis_y * sin_t).normalize_or(axis_x);
                let pos = params.center + dir_world * (params.half_width * r_outer);
                let sdf = [cos_t * r_outer, sin_t * r_outer];
                push_vertex(
                    scratch,
                    aabb,
                    pos,
                    params.color,
                    [params.u, if outer_sign < 0.0 { 0.0 } else { 1.0 }],
                    sdf,
                    lighting,
                );
            }
            for step_i in 0..seg_count as u32 {
                let a = first + step_i;
                let b = a + 1;
                if outer_sign > 0.0 {
                    scratch.indices.extend_from_slice(&[center_idx, a, b]);
                } else {
                    scratch.indices.extend_from_slice(&[center_idx, b, a]);
                }
            }
        }
    }
    Some(center_idx)
}
