// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Value types and single-pass SSOT sanitizers for `LineRenderer` scripting access.

use ae_plugin_api::LineRenderer;

/// Maximum polyline points accepted in a single contiguous `line_set_points*` call.
pub const MAX_LINE_POINTS_PER_CALL: usize = 4096;

/// Maximum recycled `Vec<[f32; 2]>` / `Vec<[f32; 3]>` backing buffers retained per type in
/// [`crate::ExtensionCommandQueue`] or sharded worker pools.
pub const MAX_RECYCLED_LINE_POINT_BUFFERS: usize = 256;

/// Read-only `Copy` snapshot of script-visible scalar [`LineRenderer`] metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSnapshot {
    /// Active visibility toggle.
    pub enabled: bool,
    /// Current control point count.
    pub point_count: usize,
    /// Global width multiplier (`>= 0.0`).
    pub width_multiplier: f32,
    /// Closed loop toggle.
    pub closed_loop: bool,
    /// GPU UV scroll velocity `[u, v]`.
    pub uv_scroll: [f32; 2],
    /// Emissive intensity multiplier (`>= 0.0`).
    pub emissive_intensity: f32,
    /// High-level 2D sorting layer.
    pub sorting_layer: i32,
    /// Fine 2D draw order inside `sorting_layer`.
    pub order_in_layer: i32,
}

impl Default for LineSnapshot {
    fn default() -> Self {
        Self::from_component(&LineRenderer::default())
    }
}

impl LineSnapshot {
    /// Extracts scalar read-only metadata from an ECS [`LineRenderer`] component.
    #[inline]
    #[must_use]
    pub fn from_component(line: &LineRenderer) -> Self {
        Self {
            enabled: line.enabled,
            point_count: line.points.len(),
            width_multiplier: line.width_multiplier,
            closed_loop: line.closed_loop,
            uv_scroll: line.uv_scroll,
            emissive_intensity: line.emissive_intensity,
            sorting_layer: line.sorting_layer,
            order_in_layer: line.order_in_layer,
        }
    }
}

/// Validates a finite 3D control point `[x, y, z]`.
#[inline]
#[must_use]
pub fn sanitize_line_point(point: [f32; 3]) -> Option<[f32; 3]> {
    (point[0].is_finite() && point[1].is_finite() && point[2].is_finite()).then_some(point)
}

/// Validates an already-owned 3D point slice in place with zero extra heap allocation.
#[inline]
#[must_use]
pub fn validate_line_points_3d(points: &[[f32; 3]], max_points: usize) -> bool {
    points.len() <= max_points
        && points
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite())
}

/// Validates an already-owned 2D point slice and Z plane in place with zero extra heap allocation.
#[inline]
#[must_use]
pub fn validate_line_points_2d(points: &[[f32; 2]], z: f32, max_points: usize) -> bool {
    points.len() <= max_points
        && z.is_finite()
        && points.iter().all(|p| p[0].is_finite() && p[1].is_finite())
}

/// Validates a contiguous slice of 3D control points and returns an owned copy.
#[must_use]
pub fn sanitize_line_points_3d(points: &[[f32; 3]], max_points: usize) -> Option<Vec<[f32; 3]>> {
    validate_line_points_3d(points, max_points).then(|| points.to_vec())
}

/// Validates a contiguous slice of 2D control points (`[x, y]`) and returns an owned copy.
#[must_use]
pub fn sanitize_line_points_2d(
    points: &[[f32; 2]],
    z: f32,
    max_points: usize,
) -> Option<Vec<[f32; 2]>> {
    validate_line_points_2d(points, z, max_points).then(|| points.to_vec())
}

/// Validates a finite non-negative ribbon width multiplier.
#[inline]
#[must_use]
pub fn sanitize_line_width(width: f32) -> Option<f32> {
    (width.is_finite() && width >= 0.0).then_some(if width == 0.0 { 0.0 } else { width })
}

/// Validates a finite 2D UV scroll velocity `[u, v]`.
#[inline]
#[must_use]
pub fn sanitize_line_uv_scroll(scroll: [f32; 2]) -> Option<[f32; 2]> {
    (scroll[0].is_finite() && scroll[1].is_finite()).then_some(scroll)
}

/// Validates a finite non-negative emissive intensity multiplier.
#[inline]
#[must_use]
pub fn sanitize_line_emissive(intensity: f32) -> Option<f32> {
    (intensity.is_finite() && intensity >= 0.0).then_some(if intensity == 0.0 {
        0.0
    } else {
        intensity
    })
}

/// Validates a finite non-negative polyline simplification tolerance.
#[inline]
#[must_use]
pub fn sanitize_line_tolerance(tolerance: f32) -> Option<f32> {
    (tolerance.is_finite() && tolerance >= 0.0).then_some(if tolerance == 0.0 {
        0.0
    } else {
        tolerance
    })
}
