// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure Safe Rust MikkTSpace-compliant tangent space generator for 3D meshes.
//!
//! Produces deterministic, tessellation-invariant orthonormal tangents (`tangent.xyz`)
//! and bitangent handedness signs (`tangent.w = ±1.0`) matching standard normal-map
//! baking conventions (`bitangent = cross(normal, tangent.xyz) * tangent.w`).

use crate::vertex::Vertex;

/// Generates a deterministic unit tangent perpendicular to `normal` with positive
/// handedness (`w = 1.0`) when UV derivatives are missing or degenerate.
#[must_use]
pub fn fallback_tangent_for_normal(normal: [f32; 3]) -> [f32; 4] {
    let n = safe_unit_normal(normal);
    let reference = if n.y.abs() < 0.99 {
        glam::Vec3::Y
    } else {
        glam::Vec3::X
    };
    let t = reference.cross(n).normalize_or(glam::Vec3::X);
    [t.x, t.y, t.z, 1.0]
}

/// Gram-Schmidt orthogonalizes a transformed tangent vector against `normal` and
/// preserves a valid `±1.0` bitangent handedness sign.
///
/// Falls back to [`fallback_tangent_for_normal`] if `tangent` is non-finite or
/// collinear with `normal`.
#[must_use]
pub fn orthonormalize_tangent(normal: [f32; 3], tangent: [f32; 4]) -> [f32; 4] {
    let n = safe_unit_normal(normal);
    let raw_t = glam::Vec3::new(tangent[0], tangent[1], tangent[2]);
    if !raw_t.is_finite() {
        return fallback_tangent_for_normal([n.x, n.y, n.z]);
    }
    let ortho = raw_t - n * n.dot(raw_t);
    let len_sq = ortho.length_squared();
    if !len_sq.is_finite() || len_sq < 1e-10 {
        return fallback_tangent_for_normal([n.x, n.y, n.z]);
    }
    let unit_t = ortho / len_sq.sqrt();
    let sign = if tangent[3] < 0.0 { -1.0 } else { 1.0 };
    [unit_t.x, unit_t.y, unit_t.z, sign]
}

/// Computes MikkTSpace-compliant orthonormal tangents for an indexed triangle mesh.
///
/// Preserves smooth shading across shared `(position, normal, uv)` vertices while
/// isolating mirrored UV islands (`w = +1` vs `w = -1`) so symmetric UVs do not cancel.
/// Degenerate triangles or vertices lacking valid UVs receive [`fallback_tangent_for_normal`].
pub fn compute_indexed_tangents(vertices: &mut [Vertex], indices: &[u32]) {
    let tri_count = indices.len() / 3;
    compute_tangents_for_faces(vertices, tri_count, |tri| {
        let base = tri * 3;
        Some([
            indices[base] as usize,
            indices[base + 1] as usize,
            indices[base + 2] as usize,
        ])
    });
}

/// Computes MikkTSpace-compliant orthonormal tangents for an unindexed triangle list
/// (`3` consecutive vertices per triangle).
pub fn compute_triangle_list_tangents(vertices: &mut [Vertex]) {
    let tri_count = vertices.len() / 3;
    compute_tangents_for_faces(vertices, tri_count, |tri| {
        let base = tri * 3;
        Some([base, base + 1, base + 2])
    });
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct QuantizedEquivalenceKey {
    pos: [i64; 3],
    norm: [i64; 3],
    uv: [i64; 2],
    mirrored_uv: bool,
}

impl QuantizedEquivalenceKey {
    fn from_vertex(v: &Vertex, mirrored_uv: bool) -> Self {
        Self {
            pos: quantize_vec3(v.position, 1_000_000.0),
            norm: quantize_vec3(v.normal, 100_000.0),
            uv: [
                quantize_scalar(v.uv[0], 1_000_000.0),
                quantize_scalar(v.uv[1], 1_000_000.0),
            ],
            mirrored_uv,
        }
    }
}

#[derive(Clone, Copy)]
struct CornerContribution {
    key: QuantizedEquivalenceKey,
    vertex_idx: usize,
    weighted_tangent: glam::Vec3,
    weight: f32,
    sign_w: f32,
}

struct FaceBasis {
    t_dir: glam::Vec3,
    b_dir: glam::Vec3,
}

fn compute_tangents_for_faces(
    vertices: &mut [Vertex],
    tri_count: usize,
    corner_indices: impl Fn(usize) -> Option<[usize; 3]>,
) {
    if vertices.is_empty() {
        return;
    }

    for v in vertices.iter_mut() {
        v.tangent = fallback_tangent_for_normal(v.normal);
    }

    let mut samples = Vec::with_capacity(tri_count.saturating_mul(3));
    for tri in 0..tri_count {
        let Some([i0, i1, i2]) = corner_indices(tri) else {
            continue;
        };
        if i0 >= vertices.len() || i1 >= vertices.len() || i2 >= vertices.len() {
            continue;
        }
        collect_face_corner_samples(vertices, [i0, i1, i2], &mut samples);
    }

    if samples.is_empty() {
        return;
    }

    // Deterministic MikkTSpace equivalence sort eliminates hash-order drift and splits mirrored seams.
    samples.sort_unstable_by(|a, b| {
        a.key
            .cmp(&b.key)
            .then_with(|| a.vertex_idx.cmp(&b.vertex_idx))
    });

    let mut dominant_weight = vec![0.0_f32; vertices.len()];
    let mut group_start = 0;
    while group_start < samples.len() {
        let group_key = samples[group_start].key;
        let mut group_end = group_start + 1;
        while group_end < samples.len() && samples[group_end].key == group_key {
            group_end += 1;
        }
        resolve_equivalence_group(
            &samples[group_start..group_end],
            vertices,
            &mut dominant_weight,
        );
        group_start = group_end;
    }
}

fn collect_face_corner_samples(
    vertices: &[Vertex],
    idx: [usize; 3],
    out: &mut Vec<CornerContribution>,
) {
    let p = idx.map(|i| glam::Vec3::from_array(vertices[i].position));
    let uv = idx.map(|i| glam::Vec2::from_array(vertices[i].uv));
    let Some(basis) = evaluate_face_basis(p, uv) else {
        return;
    };

    for corner in 0..3 {
        let next = (corner + 1) % 3;
        let prev = (corner + 2) % 3;
        let e_next = p[next] - p[corner];
        let e_prev = p[prev] - p[corner];
        let len_sq = e_next.length_squared() * e_prev.length_squared();
        if !len_sq.is_finite() || len_sq <= 1e-18 {
            continue;
        }

        let cos_angle = (e_next.dot(e_prev) / len_sq.sqrt()).clamp(-1.0, 1.0);
        let angle = cos_angle.acos();
        if !angle.is_finite() || angle < 1e-6 {
            continue;
        }

        let v_idx = idx[corner];
        let n = safe_unit_normal(vertices[v_idx].normal);
        let t_proj = basis.t_dir - n * n.dot(basis.t_dir);
        let t_proj_len_sq = t_proj.length_squared();
        if !t_proj_len_sq.is_finite() || t_proj_len_sq <= 1e-12 {
            continue;
        }
        let unit_t = t_proj / t_proj_len_sq.sqrt();
        let b_proj = basis.b_dir - n * n.dot(basis.b_dir);
        let sign_w = if n.cross(unit_t).dot(b_proj) < 0.0 {
            -1.0
        } else {
            1.0
        };

        out.push(CornerContribution {
            key: QuantizedEquivalenceKey::from_vertex(&vertices[v_idx], sign_w < 0.0),
            vertex_idx: v_idx,
            weighted_tangent: unit_t * angle,
            weight: angle,
            sign_w,
        });
    }
}

fn evaluate_face_basis(p: [glam::Vec3; 3], uv: [glam::Vec2; 3]) -> Option<FaceBasis> {
    let e1 = p[1] - p[0];
    let e2 = p[2] - p[0];
    let du1 = uv[1].x - uv[0].x;
    let dv1 = uv[1].y - uv[0].y;
    let du2 = uv[2].x - uv[0].x;
    let dv2 = uv[2].y - uv[0].y;

    let det = du1 * dv2 - dv1 * du2;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }

    let inv_det = 1.0 / det;
    let t_dir = ((e1 * dv2 - e2 * dv1) * inv_det).normalize_or_zero();
    let b_dir = ((e2 * du1 - e1 * du2) * inv_det).normalize_or_zero();
    if t_dir.length_squared() <= 1e-10
        || b_dir.length_squared() <= 1e-10
        || !t_dir.is_finite()
        || !b_dir.is_finite()
    {
        return None;
    }
    Some(FaceBasis { t_dir, b_dir })
}

fn resolve_equivalence_group(
    group: &[CornerContribution],
    vertices: &mut [Vertex],
    dominant_weight: &mut [f32],
) {
    let mut sum_t = glam::Vec3::ZERO;
    let mut sum_w = 0.0_f32;
    for sample in group {
        sum_t += sample.weighted_tangent;
        sum_w += sample.weight;
    }

    let t_len_sq = sum_t.length_squared();
    if !t_len_sq.is_finite() || t_len_sq <= 1e-12 {
        return;
    }

    let avg_t = sum_t / t_len_sq.sqrt();
    let sign_w = group[0].sign_w;
    for sample in group {
        let v_idx = sample.vertex_idx;
        if sum_w > dominant_weight[v_idx] {
            dominant_weight[v_idx] = sum_w;
            vertices[v_idx].tangent =
                orthonormalize_tangent(vertices[v_idx].normal, [avg_t.x, avg_t.y, avg_t.z, sign_w]);
        }
    }
}

fn safe_unit_normal(normal: [f32; 3]) -> glam::Vec3 {
    let n = glam::Vec3::from_array(normal);
    if n.is_finite() && n.length_squared() > 1e-12 {
        n.normalize()
    } else {
        glam::Vec3::Y
    }
}

fn quantize_vec3(v: [f32; 3], scale: f32) -> [i64; 3] {
    [
        quantize_scalar(v[0], scale),
        quantize_scalar(v[1], scale),
        quantize_scalar(v[2], scale),
    ]
}

fn quantize_scalar(val: f32, scale: f32) -> i64 {
    if val.is_finite() {
        (f64::from(val) * f64::from(scale)).round() as i64
    } else {
        0
    }
}
