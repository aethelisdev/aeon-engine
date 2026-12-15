// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU linear-blend skeletal skinning for mesh vertices.

use crate::tangent::orthonormalize_tangent;
use crate::vertex::{SkinVertex, Vertex};

/// Accumulates up to four joint transforms weighted by `joint_weights` into a linear-blend
/// skinning matrix, falling back to identity for out-of-range joint indices.
#[must_use]
pub(crate) fn accumulate_skin_matrix(
    joint_indices: [u32; 4],
    joint_weights: [f32; 4],
    palette: &ae_animation::SkinningPalette,
) -> glam::Mat4 {
    let mut skin_mat = glam::Mat4::ZERO;
    for (j_idx, weight) in joint_indices.into_iter().zip(joint_weights) {
        let mat = palette
            .matrices
            .get(j_idx as usize)
            .map_or(glam::Mat4::IDENTITY, |m| m.to_mat4());
        skin_mat += mat * weight;
    }
    skin_mat
}

/// Evaluates linear-blend skinning transforms for every [`SkinVertex`] and writes
/// updated object-space positions, normals, and orthonormal tangents into `out_vertices`.
///
/// Vertices whose bone weight sum is below `0.001` or whose index exceeds
/// `out_vertices.len()` are skipped cleanly. If the animation palette is empty,
/// no vertices are modified. Out-of-range joint indices fall back to identity.
pub fn apply_skinning_palette(
    raw_skin_vertices: &[SkinVertex],
    palette: &ae_animation::SkinningPalette,
    out_vertices: &mut [Vertex],
) {
    if palette.is_empty() || raw_skin_vertices.is_empty() {
        return;
    }

    let limit = raw_skin_vertices.len().min(out_vertices.len());
    for (skin_v, dst_v) in raw_skin_vertices[..limit]
        .iter()
        .zip(out_vertices[..limit].iter_mut())
    {
        let w = skin_v.joint_weights;
        let total_w = w[0] + w[1] + w[2] + w[3];
        if !total_w.is_finite() || total_w < 0.001 {
            continue;
        }

        let skin_mat = accumulate_skin_matrix(skin_v.joint_indices, w, palette);

        let pos = skin_mat.transform_point3(glam::Vec3::from_array(skin_v.bind_position));
        let norm = skin_mat
            .transform_vector3(glam::Vec3::from_array(skin_v.bind_normal))
            .normalize_or_zero();
        let bind_t = glam::Vec3::new(
            skin_v.bind_tangent[0],
            skin_v.bind_tangent[1],
            skin_v.bind_tangent[2],
        );
        let deformed_t = skin_mat.transform_vector3(bind_t);

        let norm_arr = norm.to_array();
        dst_v.position = pos.to_array();
        dst_v.normal = norm_arr;
        dst_v.tangent = orthonormalize_tangent(
            norm_arr,
            [
                deformed_t.x,
                deformed_t.y,
                deformed_t.z,
                skin_v.bind_tangent[3],
            ],
        );
    }
}
