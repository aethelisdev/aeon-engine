// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous Rust baking utilities converting [`LineRenderer`] geometry into standalone mesh
//! buffers (ready for `ModelAsset` / `ModelId`) or 2D polyline collider vertices.

use crate::half::f16_to_f32;
use crate::sanitize::sanitize_control_points;
use crate::spline::simplify_polyline;
use crate::tessellator::{build_spine_points, ribbon_input_from_component, tessellate_ribbon};
use crate::types::{LineAabb, LineScratchBuffer, LineViewParams};
use ae_plugin_api::{LineLightingMode, LineRenderer};
use glam::Mat4;

/// Standalone CPU mesh output produced by [`bake_to_model_data`].
///
/// Unpacks compact `f16` attributes back to standard `f32` streams ready to populate an
/// `ae_renderer::render::ModelAsset` (and persist via `ModelId` / `.glb` export).
#[derive(Debug, Clone, PartialEq)]
pub struct BakedLineMesh {
    /// Vertex positions `[x, y, z]`.
    pub positions: Vec<[f32; 3]>,
    /// Unit surface normals `[x, y, z]` (same length as `positions`).
    pub normals: Vec<[f32; 3]>,
    /// Orthonormal tangents `[tx, ty, tz, bitangent_sign]` unpacked from `LineLightingVertex`.
    pub tangents: Vec<[f32; 4]>,
    /// Primary texture coordinates `[u, v]`.
    pub uvs: Vec<[f32; 2]>,
    /// Linear HDR RGBA vertex colors.
    pub colors: Vec<[f32; 4]>,
    /// Triangle list indices (`u32`).
    pub indices: Vec<u32>,
    /// Bounding box enclosing all baked vertices in the output space.
    pub aabb: LineAabb,
}

/// Synchronously bakes `line` into a [`BakedLineMesh`] suitable for `ModelAsset` registration.
///
/// Always forces lighting-stream generation so baked 3D models contain valid normals and tangents.
#[must_use]
pub fn bake_to_model_data(
    line: &LineRenderer,
    world_matrix: Mat4,
    view: &LineViewParams,
) -> BakedLineMesh {
    bake_to_model_data_in_space(line, world_matrix, Mat4::IDENTITY, view)
}

/// Bakes `line` directly into `target_world_matrix`'s local space so attaching the resulting
/// `ModelId` to an entity carrying `target_world_matrix` produces zero double-transformation.
///
/// When `target_world_matrix` is singular or non-finite, falls back to world-space output.
#[must_use]
pub fn bake_to_model_data_in_space(
    line: &LineRenderer,
    source_world_matrix: Mat4,
    target_world_matrix: Mat4,
    view: &LineViewParams,
) -> BakedLineMesh {
    let mut scratch = LineScratchBuffer::new();
    let stats = tessellate_ribbon(
        &ribbon_input_from_component(line, source_world_matrix, Some(LineLightingMode::Lit)),
        view,
        &mut scratch,
    );

    let inv_target = if target_world_matrix != Mat4::IDENTITY
        && target_world_matrix.is_finite()
        && target_world_matrix.determinant().abs() > 1e-10
    {
        Some(target_world_matrix.inverse())
    } else {
        None
    };
    let normal_inv = inv_target.map(|inv| glam::Mat3::from_mat4(inv).inverse().transpose());
    let mut aabb = LineAabb::EMPTY;
    let positions: Vec<[f32; 3]> = scratch
        .vertices
        .iter()
        .map(|v| {
            let p = glam::Vec3::from_array(v.position);
            let out = inv_target.map_or(p, |inv| inv.transform_point3(p));
            aabb.include_sphere(out, 0.0);
            out.to_array()
        })
        .collect();
    let uvs = scratch.vertices.iter().map(|v| v.uv).collect();
    let colors = scratch
        .vertices
        .iter()
        .map(|v| {
            let c = v.color_hdr_f16;
            [
                f16_to_f32(c[0]),
                f16_to_f32(c[1]),
                f16_to_f32(c[2]),
                f16_to_f32(c[3]),
            ]
        })
        .collect();
    let normals = scratch
        .lighting_vertices
        .iter()
        .map(|lv| {
            let n = lv.normal_f16;
            let v = glam::Vec3::new(f16_to_f32(n[0]), f16_to_f32(n[1]), f16_to_f32(n[2]));
            let out = normal_inv.map_or(v, |m| m * v).normalize_or(glam::Vec3::Z);
            out.to_array()
        })
        .collect();
    let tangents = scratch
        .lighting_vertices
        .iter()
        .map(|lv| {
            let t = lv.tangent_f16;
            let v = glam::Vec3::new(f16_to_f32(t[0]), f16_to_f32(t[1]), f16_to_f32(t[2]));
            let sign = if f16_to_f32(t[3]) < 0.0 { -1.0 } else { 1.0 };
            let out = inv_target
                .map_or(v, |inv| inv.transform_vector3(v))
                .normalize_or(glam::Vec3::X);
            [out.x, out.y, out.z, sign]
        })
        .collect();

    BakedLineMesh {
        positions,
        normals,
        tangents,
        uvs,
        colors,
        indices: scratch.indices,
        aabb: if inv_target.is_some() {
            aabb
        } else {
            stats.aabb
        },
    }
}

/// Bakes `line`'s spine (with optional subdivision and RDP simplification) into 2D `[x, y]`
/// vertices ready for `ColliderShape2D::Polyline`.
///
/// When `line.subdivision` is `LineSubdivision::Adaptive`, camera-dependent `max_screen_error_px`
/// is ignored during headless collider baking and only `max_angle_deg` drives subdivision.
#[must_use]
pub fn bake_to_polyline_collider_2d(
    line: &LineRenderer,
    world_matrix: Mat4,
    simplify_tolerance: f32,
) -> Vec<[f32; 2]> {
    let mut sanitized = Vec::new();
    sanitize_control_points(
        &line.points,
        line.space,
        world_matrix,
        line.closed_loop,
        &mut sanitized,
    );
    if sanitized.len() < 2 {
        return Vec::new();
    }

    let closed_seam = line.closed_loop && sanitized.len() >= 3;
    let mut spine_vec3 = Vec::new();
    build_spine_points(&sanitized, line.subdivision, closed_seam, &mut spine_vec3);
    let spine: Vec<[f32; 3]> = spine_vec3.into_iter().map(|v| v.to_array()).collect();

    let simplified = simplify_polyline(&spine, simplify_tolerance);
    let mut out: Vec<[f32; 2]> = simplified.into_iter().map(|p| [p[0], p[1]]).collect();
    if closed_seam && out.len() >= 2 {
        // Avoid redundant closing vertex when `closed: true` links tail back to head, including
        // extreme `simplify_tolerance` cases that collapse a closed loop down to `[A, A]`.
        let first = out[0];
        let last = out[out.len() - 1];
        let dx = last[0] - first[0];
        let dy = last[1] - first[1];
        if dx * dx + dy * dy <= 1e-10 {
            out.pop();
        }
    }
    out
}
