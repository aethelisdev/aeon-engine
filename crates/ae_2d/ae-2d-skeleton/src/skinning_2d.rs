// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Triangulated 2D Sprite Mesh & Planar Linear Blend Skinning (`SpriteMesh2D`, `MeshSkin2D`)
//!
//! Subdivides 2D sprite quads (or stores custom authored triangulations) with normalized 4-bone
//! skinning weights, evaluates planar Linear Blend Skinning cleanly into reusable vertex buffers,
//! and provides [`MeshSkin2D`] ECS component state paired with `SpriteRenderer`.

use crate::ik_2d::{FabrikChain2D, TwoBoneIk2D};
use crate::skeleton::{Affine2D, PoseBuffer2D, Skeleton2D, sanitize_f32};
use serde::{Deserialize, Serialize};

/// Single rest-pose vertex inside a triangulated [`SpriteMesh2D`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SkinnedMesh2DVertex {
    /// Local rest position `[x, y]` matching skeleton rest coordinate space.
    pub rest_pos: [f32; 2],
    /// Local normalized UV coordinate in `[0.0, 1.0]`.
    pub uv: [f32; 2],
    /// Up to 4 topological bone indices bound to this vertex.
    pub bone_indices: [u16; 4],
    /// Normalized bone weights summing cleanly to `1.0`.
    pub bone_weights: [f32; 4],
}

impl Default for SkinnedMesh2DVertex {
    fn default() -> Self {
        Self {
            rest_pos: [0.0, 0.0],
            uv: [0.0, 0.0],
            bone_indices: [0, 0, 0, 0],
            bone_weights: [1.0, 0.0, 0.0, 0.0],
        }
    }
}

/// Triangulated 2D deformable sprite mesh asset supporting custom triangles or automatic grid binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SpriteMesh2D {
    /// Vertex array storing rest positions, local UVs, and 4-bone LBS weights.
    pub vertices: Vec<SkinnedMesh2DVertex>,
    /// Triangle index list (`indices.len() % 3 == 0`).
    pub indices: Vec<u16>,
}

impl SpriteMesh2D {
    /// Builds a uniform `cols x rows` triangulated mesh centered at origin `(0, 0)` spanning
    /// `[-width/2..width/2] x [-height/2..height/2]` and binds inverse-distance weights across the
    /// closest up to 4 bones in `skeleton`.
    ///
    /// Clamps `cols`/`rows` to at least `1` and guards against empty skeletons gracefully.
    #[must_use]
    pub fn from_grid_auto_weights(
        width: f32,
        height: f32,
        cols: usize,
        rows: usize,
        skeleton: &Skeleton2D,
    ) -> Self {
        let w = sanitize_f32(width, 1.0).max(1e-3);
        let h = sanitize_f32(height, 1.0).max(1e-3);
        let c = cols.clamp(1, 64);
        let r = rows.clamp(1, 64);

        let mut vertices = Vec::with_capacity((c + 1) * (r + 1));
        for ry in 0..=r {
            let v_frac = (ry as f32) / (r as f32);
            let py = (0.5 - v_frac) * h;
            for cx in 0..=c {
                let u_frac = (cx as f32) / (c as f32);
                let px = (u_frac - 0.5) * w;
                let (bone_indices, bone_weights) = compute_closest_bone_weights([px, py], skeleton);
                vertices.push(SkinnedMesh2DVertex {
                    rest_pos: [px, py],
                    uv: [u_frac, v_frac],
                    bone_indices,
                    bone_weights,
                });
            }
        }

        let mut indices = Vec::with_capacity(c * r * 6);
        let stride = c + 1;
        for ry in 0..r {
            for cx in 0..c {
                let i0 = (ry * stride + cx) as u16;
                let i1 = i0 + 1;
                let i2 = ((ry + 1) * stride + cx) as u16;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i2, i3, i3, i1, i0]);
            }
        }

        Self { vertices, indices }
    }
}

fn compute_closest_bone_weights(pos: [f32; 2], skeleton: &Skeleton2D) -> ([u16; 4], [f32; 4]) {
    if skeleton.is_empty() {
        return ([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    }
    let mut best = [(0u16, f32::MAX); 4];
    for (idx, rw) in skeleton.rest_world().iter().enumerate() {
        let bone = &skeleton.bones()[idx];
        let (s, c) = rw.angle_rad.sin_cos();
        let mid_x = rw.pos[0] + c * bone.length * 0.5;
        let mid_y = rw.pos[1] + s * bone.length * 0.5;
        let dx = pos[0] - mid_x;
        let dy = pos[1] - mid_y;
        let d2 = dx * dx + dy * dy;

        if d2 < best[3].1 {
            best[3] = (idx as u16, d2);
            best.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
    }

    let mut raw_w = [0.0_f32; 4];
    let mut sum = 0.0_f32;
    let bone_count = skeleton.len().min(4);
    for i in 0..bone_count {
        let d = best[i].1.max(1e-4);
        let inv = 1.0 / d;
        raw_w[i] = inv;
        sum += inv;
    }
    if sum <= 1e-8 {
        return ([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    }
    for val in &mut raw_w {
        *val /= sum;
    }
    ([best[0].0, best[1].0, best[2].0, best[3].0], raw_w)
}

/// Evaluates planar Linear Blend Skinning for `mesh` using `skin_matrices`, writing deformed
/// local-space positions directly into `out_positions` with zero per-frame heap allocations.
///
/// Guards against out-of-range bone indices (`fallback = Affine2D::IDENTITY`), zero-sum weights,
/// and non-finite coordinates without producing `NaN`.
pub fn skin_mesh_2d_local_into(
    mesh: &SpriteMesh2D,
    skin_matrices: &[Affine2D],
    out_positions: &mut Vec<[f32; 2]>,
) {
    out_positions.clear();
    out_positions.reserve(mesh.vertices.len());
    for v in &mesh.vertices {
        let mut sx = 0.0_f32;
        let mut sy = 0.0_f32;
        let mut w_sum = 0.0_f32;
        for slot in 0..4 {
            let w = sanitize_f32(v.bone_weights[slot], 0.0).max(0.0);
            if w <= 1e-6 {
                continue;
            }
            let mat = skin_matrices
                .get(v.bone_indices[slot] as usize)
                .copied()
                .unwrap_or(Affine2D::IDENTITY);
            let p = mat.transform_point(v.rest_pos);
            sx += p[0] * w;
            sy += p[1] * w;
            w_sum += w;
        }
        if w_sum > 1e-6 {
            let inv = 1.0 / w_sum;
            out_positions.push([sx * inv, sy * inv]);
        } else {
            out_positions.push(v.rest_pos);
        }
    }
}

/// ECS component binding a 2D skeletal asset, triangulated mesh asset, runtime 2D IK chains,
/// and pre-skinned local triangle vertex output cleanly alongside `SpriteRenderer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MeshSkin2D {
    /// Registered `Skeleton2D` asset GUID (`AssetGuid::raw()`).
    pub skeleton_guid: u128,
    /// Registered `SpriteMesh2D` asset GUID (`AssetGuid::raw()`).
    pub mesh_guid: u128,
    /// Optional runtime 2D analytic two-bone IK constraints solved after clip evaluation.
    pub two_bone_ik: Vec<TwoBoneIk2D>,
    /// Optional runtime 2D FABRIK multi-bone IK chains solved after clip evaluation.
    pub fabrik_ik: Vec<FabrikChain2D>,
    /// Latest evaluated skeletal pose & affine palette (reused across frames).
    pub pose: PoseBuffer2D,
    /// Latest local-space deformed vertex positions matching `mesh.vertices`.
    pub deformed_positions: Vec<[f32; 2]>,
    /// Normalized local mesh UV coordinates mirrored from the bound [`SpriteMesh2D`].
    pub mesh_uvs: Vec<[f32; 2]>,
    /// Triangle index stream mirrored from the bound [`SpriteMesh2D`].
    pub mesh_indices: Vec<u16>,
}

impl MeshSkin2D {
    /// Copies static mesh UV topology and triangle indices from `mesh` into reusable buffers,
    /// initializing `deformed_positions` cleanly to rest coordinates when empty.
    pub fn sync_mesh_topology(&mut self, mesh: &SpriteMesh2D) {
        if self.mesh_uvs.len() != mesh.vertices.len() {
            self.mesh_uvs.clear();
            self.mesh_uvs.reserve(mesh.vertices.len());
            for v in &mesh.vertices {
                self.mesh_uvs.push(v.uv);
            }
        }
        if self.mesh_indices != mesh.indices {
            self.mesh_indices.clear();
            self.mesh_indices.extend_from_slice(&mesh.indices);
        }
        if self.deformed_positions.len() != mesh.vertices.len() {
            self.deformed_positions.clear();
            self.deformed_positions.reserve(mesh.vertices.len());
            for v in &mesh.vertices {
                self.deformed_positions.push(v.rest_pos);
            }
        }
    }
}
