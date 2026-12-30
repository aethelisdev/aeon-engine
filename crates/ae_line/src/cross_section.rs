// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Twist frame rotation and swept 3D cross-section geometry emitters (`MultiPlane`, `Tube`,
//! and `CustomProfile`) with real outward normals, dual UVs (`uv0`/`uv1`), and optional end caps.

use crate::half::pack_hdr_rgba_f16;
use crate::joins::{SDF_LEFT_F16, SDF_RIGHT_F16, SDF_ZERO_F16, push_vertex_packed};
use crate::types::{LineAabb, LineScratchBuffer};
use core::f32::consts::PI;
use glam::Vec3;

/// Rotates every `(normal, side)` frame around its unit `tangent` by `twist_rads[i]` radians.
pub fn apply_frame_twist(
    tangents: &[Vec3],
    normals: &mut [Vec3],
    sides: &mut [Vec3],
    twist_rads: &[f32],
) {
    for i in 0..tangents
        .len()
        .min(normals.len())
        .min(sides.len())
        .min(twist_rads.len())
    {
        let angle = twist_rads[i];
        if !angle.is_finite() || angle.abs() <= 1e-6 {
            continue;
        }
        let (s, c) = angle.sin_cos();
        let n0 = normals[i];
        let side0 = sides[i];
        let t = tangents[i];
        // Right-handed rotation around `t` where `side = t x n`.
        let n1 = (n0 * c + side0 * s).normalize_or(n0);
        let side1 = t.cross(n1).normalize_or(side0 * c - n0 * s);
        normals[i] = n1;
        sides[i] = side1;
    }
}

/// Emits `planes` (`2..=4`) intersecting flat ribbons rotated evenly around the spine tangent.
pub fn emit_multi_plane_geometry(
    planes: u8,
    closed_seam: bool,
    emit_lighting: bool,
    aabb: &mut LineAabb,
    scratch: &mut LineScratchBuffer,
) {
    let plane_count = planes.clamp(2, 4) as usize;
    let n = scratch.spine_pts.len();
    for p_idx in 0..plane_count {
        let angle = (p_idx as f32 / plane_count as f32) * PI;
        let (sin_a, cos_a) = angle.sin_cos();
        let mut prev_l = 0u32;
        let mut prev_r = 0u32;

        for i in 0..n {
            let pos = scratch.spine_pts[i];
            let half_w = scratch.half_widths[i];
            let color = scratch.colors[i];
            let u0 = scratch.u_coords[i];
            scratch.current_u1 = scratch.uv1_coords[i];
            let t = scratch.tangents[i];
            let n_rot = (scratch.normals[i] * cos_a + scratch.sides[i] * sin_a)
                .normalize_or(scratch.normals[i]);
            let s_rot = t.cross(n_rot).normalize_or(scratch.sides[i]);
            let lighting = emit_lighting.then_some((n_rot, t));
            let packed_color = pack_hdr_rgba_f16(color);

            let l_idx = scratch.vertices.len() as u32;
            push_vertex_packed(
                scratch,
                aabb,
                pos - s_rot * half_w,
                packed_color,
                [u0, 0.0],
                SDF_LEFT_F16,
                lighting,
            );
            let r_idx = scratch.vertices.len() as u32;
            push_vertex_packed(
                scratch,
                aabb,
                pos + s_rot * half_w,
                packed_color,
                [u0, 1.0],
                SDF_RIGHT_F16,
                lighting,
            );
            if i > 0 {
                scratch
                    .indices
                    .extend_from_slice(&[prev_l, prev_r, l_idx, prev_r, r_idx, l_idx]);
            }
            prev_l = l_idx;
            prev_r = r_idx;
        }
        let _ = closed_seam;
    }
}

/// Emits a closed cylindrical 3D tube with `sides` (`3..=32`) faces, duplicated seam vertex
/// for smooth `v ∈ [0.0, 1.0]` UV wrapping, real outward radial vertex normals, and end caps.
pub fn emit_tube_geometry(
    sides: u8,
    closed_seam: bool,
    emit_lighting: bool,
    aabb: &mut LineAabb,
    scratch: &mut LineScratchBuffer,
) {
    let segs = sides.clamp(3, 32) as usize;
    scratch.profile_scratch.clear();
    let step = (2.0 * PI) / segs as f32;
    for k in 0..segs {
        let (sin_t, cos_t) = (k as f32 * step).sin_cos();
        scratch.profile_scratch.push([cos_t, sin_t]);
    }
    emit_swept_profile(true, true, closed_seam, emit_lighting, aabb, scratch);
}

/// Emits a custom 2D `[side, normal]` cross-section swept along the spine frame.
///
/// Profiles with `>= 3` finite vertices automatically close into a solid ring; profiles with
/// `2` vertices emit an open swept strip. Returns `false` when fewer than 2 finite points exist.
pub fn emit_custom_profile_geometry(
    profile: &[[f32; 2]],
    closed_seam: bool,
    emit_lighting: bool,
    aabb: &mut LineAabb,
    scratch: &mut LineScratchBuffer,
) -> bool {
    scratch.profile_scratch.clear();
    for &pt in profile {
        if pt[0].is_finite() && pt[1].is_finite() {
            scratch.profile_scratch.push(pt);
        }
    }
    if scratch.profile_scratch.len() < 2 {
        return false;
    }
    let closed_profile = scratch.profile_scratch.len() >= 3;
    emit_swept_profile(
        closed_profile,
        false,
        closed_seam,
        emit_lighting,
        aabb,
        scratch,
    );
    true
}

fn emit_swept_profile(
    closed_profile: bool,
    is_unit_circle: bool,
    closed_seam: bool,
    emit_lighting: bool,
    aabb: &mut LineAabb,
    scratch: &mut LineScratchBuffer,
) {
    let m = scratch.profile_scratch.len();
    let ring_verts = if closed_profile { m + 1 } else { m };
    let n = scratch.spine_pts.len();

    // Normalize closed custom profiles to CCW winding via shoelace signed area before computing
    // cumulative perimeter V coordinates so reversed asymmetric profiles stay UV-aligned.
    if closed_profile && !is_unit_circle {
        let mut area2 = 0.0_f32;
        for k in 0..m {
            let a = scratch.profile_scratch[k];
            let b = scratch.profile_scratch[(k + 1) % m];
            area2 += a[0] * b[1] - b[0] * a[1];
        }
        if area2 < 0.0 {
            scratch.profile_scratch.reverse();
        }
    }

    // Compute perimeter cumulative arc length for distortion-free V coordinates (zero-alloc reuse).
    scratch.profile_v_coords.clear();
    let mut perim = 0.0_f32;
    scratch.profile_v_coords.push(0.0);
    for k in 1..ring_verts {
        let a = scratch.profile_scratch[(k - 1) % m];
        let b = scratch.profile_scratch[k % m];
        perim += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        scratch.profile_v_coords.push(perim);
    }
    let inv_perim = if perim > 1e-6 { 1.0 / perim } else { 1.0 };

    let base_vertex = scratch.vertices.len() as u32;
    scratch.vertices.reserve(n * ring_verts);
    scratch.uv1_vertices.reserve(n * ring_verts);
    scratch
        .indices
        .reserve(n.saturating_sub(1) * ring_verts.saturating_sub(1) * 6);
    if emit_lighting {
        scratch.lighting_vertices.reserve(n * ring_verts);
    }
    for i in 0..n {
        let pos = scratch.spine_pts[i];
        let half_w = scratch.half_widths[i];
        let packed_color = pack_hdr_rgba_f16(scratch.colors[i]);
        let u0 = scratch.u_coords[i];
        scratch.current_u1 = scratch.uv1_coords[i];
        let side = scratch.sides[i];
        let normal = scratch.normals[i];
        let tangent = scratch.tangents[i];
        let tangent_f16 =
            emit_lighting.then(|| pack_hdr_rgba_f16([tangent.x, tangent.y, tangent.z, 1.0]));

        for k in 0..ring_verts {
            let p_idx = if k == m { 0 } else { k };
            let p2 = scratch.profile_scratch[p_idx];
            let v_coord = scratch.profile_v_coords[k] * inv_perim;
            let radial = side * p2[0] + normal * p2[1];
            let world_offset = radial * half_w;
            let pos_v = pos + world_offset;
            aabb.include_sphere(pos_v, 0.0);
            scratch.vertices.push(crate::vertex::LineVertex {
                position: pos_v.to_array(),
                color_hdr_f16: packed_color,
                uv: [u0, v_coord],
                sdf_edge: SDF_ZERO_F16,
            });
            scratch.uv1_vertices.push(crate::vertex::LineUv1Vertex {
                uv1: [scratch.current_u1, v_coord],
            });
            if let Some(t_f16) = tangent_f16 {
                let local_n = if is_unit_circle {
                    // `side` and `normal` are orthonormal and `p2` sits on the unit circle.
                    radial
                } else {
                    let prev_p = if p_idx == 0 && !closed_profile {
                        p2
                    } else {
                        scratch.profile_scratch[if p_idx == 0 { m - 1 } else { p_idx - 1 }]
                    };
                    let next_p = if p_idx + 1 == m && !closed_profile {
                        p2
                    } else {
                        scratch.profile_scratch[if p_idx + 1 == m { 0 } else { p_idx + 1 }]
                    };
                    let d = [next_p[0] - prev_p[0], next_p[1] - prev_p[1]];
                    let out_2d = [d[1], -d[0]];
                    (side * out_2d[0] + normal * out_2d[1]).normalize_or(normal)
                };
                scratch
                    .lighting_vertices
                    .push(crate::vertex::LineLightingVertex {
                        normal_f16: pack_hdr_rgba_f16([local_n.x, local_n.y, local_n.z, 0.0]),
                        tangent_f16: t_f16,
                    });
            }
        }
    }

    let rv = ring_verts as u32;
    for i in 0..(n - 1) {
        let row0 = base_vertex + (i as u32) * rv;
        let row1 = row0 + rv;
        for k in 0..(ring_verts - 1) {
            let k_u = k as u32;
            let a = row0 + k_u;
            let b = row0 + k_u + 1;
            let c = row1 + k_u;
            let d = row1 + k_u + 1;
            scratch.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    if closed_profile && !closed_seam && n >= 2 {
        emit_profile_cap(scratch, aabb, 0, true, emit_lighting, m);
        emit_profile_cap(scratch, aabb, n - 1, false, emit_lighting, m);
    }
}

fn emit_profile_cap(
    scratch: &mut LineScratchBuffer,
    aabb: &mut LineAabb,
    spine_idx: usize,
    is_start: bool,
    emit_lighting: bool,
    m: usize,
) {
    let center = scratch.spine_pts[spine_idx];
    let half_w = scratch.half_widths[spine_idx];
    let color = scratch.colors[spine_idx];
    let u0 = scratch.u_coords[spine_idx];
    scratch.current_u1 = scratch.uv1_coords[spine_idx];
    let side = scratch.sides[spine_idx];
    let normal = scratch.normals[spine_idx];
    let tangent = scratch.tangents[spine_idx];
    let cap_n = if is_start { -tangent } else { tangent };
    let lighting = emit_lighting.then_some((cap_n, side));
    let packed_color = pack_hdr_rgba_f16(color);

    // Use profile centroid so offset/shifted closed profiles cap cleanly without crossing origin.
    let (mut cx, mut cy) = (0.0_f32, 0.0_f32);
    for pt in scratch.profile_scratch.iter().take(m) {
        cx += pt[0];
        cy += pt[1];
    }
    let inv_m = 1.0 / (m.max(1) as f32);
    let cap_center = center + (side * (cx * inv_m) + normal * (cy * inv_m)) * half_w;

    let center_idx = scratch.vertices.len() as u32;
    push_vertex_packed(
        scratch,
        aabb,
        cap_center,
        packed_color,
        [u0, 0.5],
        SDF_ZERO_F16,
        lighting,
    );
    let rim_start = scratch.vertices.len() as u32;
    let inv_m_uv = 1.0 / (m as f32);
    for k in 0..m {
        let p2 = scratch.profile_scratch[k];
        let pos = center + (side * p2[0] + normal * p2[1]) * half_w;
        push_vertex_packed(
            scratch,
            aabb,
            pos,
            packed_color,
            [u0, (k as f32) * inv_m_uv],
            SDF_ZERO_F16,
            lighting,
        );
    }
    // Left-handed frame (`side = tangent x normal`): `side x normal = -tangent`,
    // so start cap (`-tangent`) winds `(center, v0, v1)` and end cap (`+tangent`) winds `(center, v1, v0)`.
    for k in 0..m {
        let v0 = rim_start + k as u32;
        let v1 = rim_start + ((k + 1) % m) as u32;
        if is_start {
            scratch.indices.extend_from_slice(&[center_idx, v0, v1]);
        } else {
            scratch.indices.extend_from_slice(&[center_idx, v1, v0]);
        }
    }
}
