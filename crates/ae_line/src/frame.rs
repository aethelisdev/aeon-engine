// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Ribbon frame builders (`View`, `TransformZ`, `FixedNormal`, and Bishop `ParallelTransport`).
//!
//! Includes closed-loop holonomy twist redistribution (`-Δθ * s / L`) so closed 3D ribbons
//! close without a twist discontinuity at the seam.

use crate::types::LineViewParams;
use ae_plugin_api::LineAlignment;
use glam::{Mat4, Quat, Vec3};

/// Borrowed input descriptor for [`build_ribbon_frames`].
#[derive(Debug, Clone, Copy)]
pub struct RibbonFrameInput<'a> {
    /// Tessellated spine vertex positions.
    pub spine: &'a [Vec3],
    /// Cumulative arc lengths aligned with `spine`.
    pub arc_lengths: &'a [f32],
    /// Requested ribbon orientation strategy.
    pub alignment: LineAlignment,
    /// Owning entity world transform matrix (used by `TransformZ`).
    pub world_matrix: Mat4,
    /// Active view parameters (used by `View` and fallback up axis).
    pub view: &'a LineViewParams,
    /// True when `spine[last]` duplicates `spine[0]` for a closed loop.
    pub closed_seam: bool,
}

/// Output frame vector buffers filled by [`build_ribbon_frames`].
pub struct RibbonFrameOutputs<'a> {
    /// Output unit tangent vectors along the spine.
    pub tangents: &'a mut Vec<Vec3>,
    /// Output unit surface normal vectors.
    pub normals: &'a mut Vec<Vec3>,
    /// Output unit transverse side vectors (width expansion axis).
    pub sides: &'a mut Vec<Vec3>,
}

/// Computes unit tangents, surface normals, and transverse side vectors at every spine vertex.
///
/// Assumes `input.spine.len() >= 2` and `input.arc_lengths.len() == input.spine.len()`.
/// When `input.closed_seam` is `true`, `input.spine[last]` duplicates `input.spine[0]`.
pub fn build_ribbon_frames(input: RibbonFrameInput<'_>, out: RibbonFrameOutputs<'_>) {
    let spine = input.spine;
    let arc_lengths = input.arc_lengths;
    let alignment = input.alignment;
    let world_matrix = input.world_matrix;
    let view = input.view;
    let closed_seam = input.closed_seam;
    let tangents = out.tangents;
    let normals = out.normals;
    let sides = out.sides;

    let n = spine.len();
    tangents.clear();
    normals.clear();
    sides.clear();
    if n < 2 {
        return;
    }

    compute_tangents(spine, arc_lengths, closed_seam, tangents);
    let fallback_up = view.camera_up.normalize_or(Vec3::Y);

    match alignment {
        LineAlignment::View => {
            let view_fwd = view.camera_forward.normalize_or(Vec3::NEG_Z);
            let mut prev_side = Vec3::X;
            for (pt, tangent) in spine.iter().zip(tangents.iter()) {
                // `tangent x to_cam` direction is scale-invariant, so skip normalizing `to_cam`.
                let to_cam = if view.directional_billboard {
                    -view_fwd
                } else {
                    view.camera_pos - *pt
                };
                let side = stable_side(*tangent, to_cam, prev_side, fallback_up);
                prev_side = side;
                // Both `side` and `*tangent` are unit length and orthogonal.
                let normal = side.cross(*tangent);
                normals.push(normal);
                sides.push(side);
            }
        }
        LineAlignment::TransformZ => {
            // Use the cofactor normal matrix (`col0 x col1` for local +Z) so non-uniform scale
            // and shear preserve the true normal orthogonal to the entity's local XY plane.
            let c0 = world_matrix.x_axis.truncate();
            let c1 = world_matrix.y_axis.truncate();
            let c2 = world_matrix.z_axis.truncate();
            let det = c0.dot(c1.cross(c2));
            let sign = if det < 0.0 { -1.0 } else { 1.0 };
            let z_axis = (c0.cross(c1) * sign).normalize_or(
                world_matrix
                    .transform_vector3(Vec3::Z)
                    .normalize_or(Vec3::Z),
            );
            fill_fixed_normal_frames(tangents, z_axis, fallback_up, normals, sides);
        }
        LineAlignment::FixedNormal(raw_n) => {
            let fixed = Vec3::from_array(raw_n).normalize_or(Vec3::Z);
            fill_fixed_normal_frames(tangents, fixed, fallback_up, normals, sides);
        }
        LineAlignment::ParallelTransport { initial_normal } => {
            let ref_n = Vec3::from_array(initial_normal).normalize_or(Vec3::Y);
            let n0 = project_orthogonal(ref_n, tangents[0], fallback_up);
            normals.push(n0);
            for i in 1..n {
                let prev_t = tangents[i - 1];
                let curr_t = tangents[i];
                let q = rotation_arc_safe(prev_t, curr_t);
                let carried = project_orthogonal(q * normals[i - 1], curr_t, fallback_up);
                normals.push(carried);
            }
            if closed_seam && n >= 3 {
                redistribute_closed_loop_twist(tangents, arc_lengths, normals);
            }
            for (t, norm) in tangents.iter().zip(normals.iter()) {
                sides.push(t.cross(*norm).normalize_or(fallback_up));
            }
        }
    }
}

/// Redistributes accumulated geometric holonomy around a closed 3D loop linearly by arc length.
///
/// Computes the signed twist angle `Δθ` between the seam normal `normals[last]` and `normals[0]`
/// around `tangents[0]`, then applies `-Δθ * (s / L)` to every intermediate frame so the ribbon
/// joins (`dot(n_end, n_start) ≈ 1.0`).
pub fn redistribute_closed_loop_twist(
    tangents: &[Vec3],
    arc_lengths: &[f32],
    normals: &mut [Vec3],
) {
    let last = normals.len().saturating_sub(1);
    if last < 2 || tangents.len() != normals.len() || arc_lengths.len() != normals.len() {
        return;
    }
    let total_len = arc_lengths[last];
    if !total_len.is_finite() || total_len <= 1e-6 {
        return;
    }

    let t0 = tangents[0];
    let n_start = normals[0];
    let n_end = normals[last];
    let sin_term = n_start.cross(n_end).dot(t0);
    let cos_term = n_start.dot(n_end);
    let delta_theta = sin_term.atan2(cos_term);
    if delta_theta.abs() <= 1e-6 {
        normals[last] = n_start;
        return;
    }

    for i in 1..last {
        let ratio = (arc_lengths[i] / total_len).clamp(0.0, 1.0);
        let q = Quat::from_axis_angle(tangents[i], -delta_theta * ratio);
        normals[i] = (q * normals[i]).normalize_or(normals[i]);
    }
    normals[last] = n_start;
}

fn compute_tangents(spine: &[Vec3], arc_lengths: &[f32], closed_seam: bool, out: &mut Vec<Vec3>) {
    let n = spine.len();
    let mut prev_dir = Vec3::ZERO;
    for i in 0..n {
        let raw = if i == 0 {
            if closed_seam && n >= 3 {
                spine[1] - spine[n - 2]
            } else {
                spine[1] - spine[0]
            }
        } else if i == n - 1 {
            if closed_seam && n >= 3 {
                spine[1] - spine[n - 2]
            } else {
                spine[n - 1] - spine[n - 2]
            }
        } else {
            let prev = if i == 1 {
                let prev_len = arc_lengths[1] - arc_lengths[0];
                if prev_len > 1e-6 {
                    (spine[1] - spine[0]) * (1.0 / prev_len)
                } else {
                    Vec3::ZERO
                }
            } else {
                prev_dir
            };
            let next_len = arc_lengths[i + 1] - arc_lengths[i];
            let next = if next_len > 1e-6 {
                (spine[i + 1] - spine[i]) * (1.0 / next_len)
            } else {
                Vec3::ZERO
            };
            prev_dir = next;
            let avg = prev + next;
            if avg.length_squared() > 1e-8 {
                avg
            } else {
                next
            }
        };
        out.push(raw.normalize_or(Vec3::X));
    }
}

fn fill_fixed_normal_frames(
    tangents: &[Vec3],
    target_normal: Vec3,
    fallback_up: Vec3,
    normals: &mut Vec<Vec3>,
    sides: &mut Vec<Vec3>,
) {
    let mut prev_side = Vec3::X;
    for tangent in tangents {
        let side = stable_side(*tangent, target_normal, prev_side, fallback_up);
        prev_side = side;
        // Both `side` and `*tangent` are unit length and orthogonal.
        let normal = side.cross(*tangent);
        normals.push(normal);
        sides.push(side);
    }
}

#[inline]
fn stable_side(tangent: Vec3, normal: Vec3, prev_side: Vec3, fallback_up: Vec3) -> Vec3 {
    let n_len_sq = normal.length_squared();
    let candidate = tangent.cross(normal);
    if n_len_sq > 1e-12 && candidate.length_squared() > 1e-8 * n_len_sq {
        return candidate.normalize();
    }
    let alt = tangent.cross(fallback_up);
    if alt.length_squared() > 1e-8 {
        return alt.normalize();
    }
    let alt_x = tangent.cross(Vec3::X);
    if alt_x.length_squared() > 1e-8 {
        return alt_x.normalize();
    }
    prev_side.normalize_or(Vec3::X)
}

#[inline]
fn project_orthogonal(vec: Vec3, tangent: Vec3, fallback_up: Vec3) -> Vec3 {
    let projected = vec - tangent * vec.dot(tangent);
    if projected.length_squared() > 1e-8 {
        return projected.normalize();
    }
    let alt = fallback_up - tangent * fallback_up.dot(tangent);
    if alt.length_squared() > 1e-8 {
        return alt.normalize();
    }
    let alt_x = Vec3::X - tangent * tangent.x;
    alt_x.normalize_or(Vec3::Y)
}

#[inline]
fn rotation_arc_safe(from: Vec3, to: Vec3) -> Quat {
    let d = from.dot(to).clamp(-1.0, 1.0);
    if d < -0.999_99 {
        let ortho = if from.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        let axis = from.cross(ortho).normalize_or(Vec3::Y);
        return Quat::from_axis_angle(axis, core::f32::consts::PI);
    }
    Quat::from_rotation_arc(from, to)
}
