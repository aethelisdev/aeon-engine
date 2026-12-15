// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-aligned skeletal bind vertices (`GpuSkinVertex`), morph target displacement buffers
//! (`MorphTargetSet` / `GpuMorphDelta`), and CPU fallback parity evaluators.

use crate::tangent::orthonormalize_tangent;
use crate::vertex::{SkinVertex, Vertex};

/// 32-byte WGSL storage-aligned morph target displacement per vertex (`w` padded to `0.0`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuMorphDelta {
    /// Object/bind-space position displacement `[dx, dy, dz, 0.0]`.
    pub pos_delta: [f32; 4],
    /// Object/bind-space normal displacement `[dnx, dny, dnz, 0.0]`.
    pub normal_delta: [f32; 4],
}

/// 80-byte WGSL storage-aligned bind vertex carrying unmodified position, normal, tangent, and up
/// to four skeletal joint weights for unified `MORPH -> SKIN` GPU compute evaluation.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuSkinVertex {
    /// Bind-pose position `[x, y, z, 1.0]`.
    pub bind_position: [f32; 4],
    /// Bind-pose unit normal `[nx, ny, nz, 0.0]`.
    pub bind_normal: [f32; 4],
    /// Bind-pose MikkTSpace tangent `[tx, ty, tz, sign]`.
    pub bind_tangent: [f32; 4],
    /// Up to four skeleton joint indices.
    pub joint_indices: [u32; 4],
    /// Normalized blend weights corresponding to `joint_indices`.
    pub joint_weights: [f32; 4],
}

impl From<&SkinVertex> for GpuSkinVertex {
    fn from(v: &SkinVertex) -> Self {
        Self {
            bind_position: [
                v.bind_position[0],
                v.bind_position[1],
                v.bind_position[2],
                1.0,
            ],
            bind_normal: [v.bind_normal[0], v.bind_normal[1], v.bind_normal[2], 0.0],
            bind_tangent: v.bind_tangent,
            joint_indices: v.joint_indices,
            joint_weights: v.joint_weights,
        }
    }
}

impl From<&Vertex> for GpuSkinVertex {
    fn from(v: &Vertex) -> Self {
        Self {
            bind_position: [v.position[0], v.position[1], v.position[2], 1.0],
            bind_normal: [v.normal[0], v.normal[1], v.normal[2], 0.0],
            bind_tangent: v.tangent,
            joint_indices: [0; 4],
            joint_weights: [0.0; 4],
        }
    }
}

/// Dense GPU-ready morph-target delta table laid out as `[target_idx * vertex_count + vertex_idx]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MorphTargetSet {
    /// Number of active morph target channels across the mesh (`0` when unmorphed).
    pub target_count: usize,
    /// Total mesh vertices covered per morph channel.
    pub vertex_count: usize,
    /// Authoring names extracted from glTF `extras.targetNames` when available.
    pub target_names: Vec<String>,
    /// Flattened morph displacements indexed `[target_idx * vertex_count + vertex_idx]`.
    pub deltas: Vec<GpuMorphDelta>,
}

impl MorphTargetSet {
    /// Returns `true` when zero morph targets exist on this mesh.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.target_count == 0 || self.vertex_count == 0 || self.deltas.is_empty()
    }

    /// Reads morph displacement for `(target_idx, vertex_idx)` if within bounds.
    #[must_use]
    pub fn delta_for(&self, target_idx: usize, vertex_idx: usize) -> Option<GpuMorphDelta> {
        if target_idx >= self.target_count || vertex_idx >= self.vertex_count {
            return None;
        }
        self.deltas
            .get(target_idx * self.vertex_count + vertex_idx)
            .copied()
    }
}

/// Temporary per-primitive morph target deltas collected during glTF traversal before packing.
#[derive(Debug, Clone, Default)]
pub(crate) struct PrimitiveMorphSlice {
    pub(crate) start_vertex: usize,
    pub(crate) vertex_count: usize,
    pub(crate) names: Vec<String>,
    /// Outer index = target index within primitive; inner vec has `vertex_count` deltas.
    pub(crate) targets: Vec<Vec<GpuMorphDelta>>,
}

/// Packs per-primitive morph slices into a uniform mesh-wide [`MorphTargetSet`] matching
/// `total_vertices`.
pub(crate) fn assemble_morph_target_set(
    total_vertices: usize,
    slices: &[PrimitiveMorphSlice],
) -> MorphTargetSet {
    let max_targets = slices.iter().map(|s| s.targets.len()).max().unwrap_or(0);
    if max_targets == 0 || total_vertices == 0 {
        return MorphTargetSet::default();
    }

    let mut target_names = Vec::with_capacity(max_targets);
    for t_idx in 0..max_targets {
        let name = slices
            .iter()
            .find_map(|s| s.names.get(t_idx))
            .cloned()
            .unwrap_or_else(|| format!("Morph_{t_idx}"));
        target_names.push(name);
    }

    let mut deltas = vec![GpuMorphDelta::default(); max_targets * total_vertices];
    for slice in slices {
        let copy_len = slice
            .vertex_count
            .min(total_vertices.saturating_sub(slice.start_vertex));
        for (t_idx, target_deltas) in slice.targets.iter().enumerate() {
            let dst_base = t_idx * total_vertices + slice.start_vertex;
            let src_len = copy_len.min(target_deltas.len());
            deltas[dst_base..dst_base + src_len].copy_from_slice(&target_deltas[..src_len]);
        }
    }

    MorphTargetSet {
        target_count: max_targets,
        vertex_count: total_vertices,
        target_names,
        deltas,
    }
}

/// Evaluates glTF-spec `MORPH -> SKIN` vertex deformation on the CPU cleanly (used for parity
/// validation and headless fallback paths).
pub fn apply_morphs_and_skinning_cpu(
    bind_vertices: &[GpuSkinVertex],
    morphs: Option<&MorphTargetSet>,
    morph_weights: &[f32],
    palette: Option<&ae_animation::SkinningPalette>,
    out_vertices: &mut [Vertex],
) {
    let limit = bind_vertices.len().min(out_vertices.len());
    let m_set = morphs.filter(|m| !m.is_empty());

    for (v_idx, (src, dst)) in bind_vertices[..limit]
        .iter()
        .zip(out_vertices[..limit].iter_mut())
        .enumerate()
    {
        let mut pos = glam::Vec3::new(
            src.bind_position[0],
            src.bind_position[1],
            src.bind_position[2],
        );
        let mut norm = glam::Vec3::new(src.bind_normal[0], src.bind_normal[1], src.bind_normal[2]);

        if let Some(ms) = m_set {
            let active_m = ms.target_count.min(morph_weights.len());
            for (m_idx, &w) in morph_weights[..active_m].iter().enumerate() {
                if !w.is_finite() || w.abs() <= 1e-6 {
                    continue;
                }
                if let Some(d) = ms.delta_for(m_idx, v_idx) {
                    pos += glam::Vec3::new(d.pos_delta[0], d.pos_delta[1], d.pos_delta[2]) * w;
                    norm +=
                        glam::Vec3::new(d.normal_delta[0], d.normal_delta[1], d.normal_delta[2])
                            * w;
                }
            }
        }
        norm = norm.normalize_or_zero();

        let bind_t = glam::Vec3::new(
            src.bind_tangent[0],
            src.bind_tangent[1],
            src.bind_tangent[2],
        );
        let (final_pos, final_norm, final_tan_xyz) =
            if let Some(pal) = palette.filter(|p| !p.is_empty()) {
                let w = src.joint_weights;
                let total_w = w[0] + w[1] + w[2] + w[3];
                if total_w.is_finite() && total_w >= 0.001 {
                    let mut skin_mat = glam::Mat4::ZERO;
                    for slot in 0..4 {
                        let j_idx = src.joint_indices[slot] as usize;
                        let mat = pal
                            .matrices
                            .get(j_idx)
                            .map_or(glam::Mat4::IDENTITY, |m| m.to_mat4());
                        skin_mat += mat * w[slot];
                    }
                    (
                        skin_mat.transform_point3(pos),
                        skin_mat.transform_vector3(norm).normalize_or_zero(),
                        skin_mat.transform_vector3(bind_t),
                    )
                } else {
                    (pos, norm, bind_t)
                }
            } else {
                (pos, norm, bind_t)
            };

        let norm_arr = final_norm.to_array();
        dst.position = final_pos.to_array();
        dst.normal = norm_arr;
        dst.tangent = orthonormalize_tangent(
            norm_arr,
            [
                final_tan_xyz.x,
                final_tan_xyz.y,
                final_tan_xyz.z,
                src.bind_tangent[3],
            ],
        );
    }
}
