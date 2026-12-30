// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous Rust baking utilities converting [`LineRenderer`] geometry into standalone mesh
//! buffers (ready for `ModelAsset` / `ModelId`) or 2D polyline collider vertices.

use crate::half::f16_to_f32;
use crate::sanitize::sanitize_control_points;
use crate::spline::{catmull_rom_subdivide, simplify_polyline};
use crate::tessellator::{ribbon_input_from_component, tessellate_ribbon};
use crate::types::{LineAabb, LineScratchBuffer, LineViewParams};
use ae_plugin_api::{LineLightingMode, LineRenderer, LineSubdivision};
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
    /// Primary texture coordinates `[u, v]`.
    pub uvs: Vec<[f32; 2]>,
    /// Linear HDR RGBA vertex colors.
    pub colors: Vec<[f32; 4]>,
    /// Triangle list indices (`u32`).
    pub indices: Vec<u32>,
    /// World-space bounding box enclosing all baked vertices.
    pub aabb: LineAabb,
}

/// Synchronously bakes `line` into a [`BakedLineMesh`] suitable for `ModelAsset` registration.
///
/// Always forces lighting-stream generation so baked 3D models contain valid surface normals.
#[must_use]
pub fn bake_to_model_data(
    line: &LineRenderer,
    world_matrix: Mat4,
    view: &LineViewParams,
) -> BakedLineMesh {
    let mut scratch = LineScratchBuffer::new();
    let stats = tessellate_ribbon(
        &ribbon_input_from_component(line, world_matrix, Some(LineLightingMode::Lit)),
        view,
        &mut scratch,
    );

    let positions = scratch.vertices.iter().map(|v| v.position).collect();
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
            [f16_to_f32(n[0]), f16_to_f32(n[1]), f16_to_f32(n[2])]
        })
        .collect();

    BakedLineMesh {
        positions,
        normals,
        uvs,
        colors,
        indices: scratch.indices,
        aabb: stats.aabb,
    }
}

/// Bakes `line`'s spine (with optional subdivision and RDP simplification) into 2D `[x, y]`
/// vertices ready for `ColliderShape2D::Polyline`.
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
    let spine: Vec<[f32; 3]> = match line.subdivision {
        LineSubdivision::None => {
            let mut out: Vec<[f32; 3]> = sanitized.iter().map(|v| v.to_array()).collect();
            if closed_seam {
                out.push(sanitized[0].to_array());
            }
            out
        }
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => {
            let mut out = Vec::new();
            catmull_rom_subdivide(
                &sanitized,
                subdivisions_per_segment,
                alpha,
                closed_seam,
                &mut out,
            );
            out.into_iter().map(|v| v.to_array()).collect()
        }
    };

    let simplified = simplify_polyline(&spine, simplify_tolerance);
    simplified.into_iter().map(|p| [p[0], p[1]]).collect()
}
