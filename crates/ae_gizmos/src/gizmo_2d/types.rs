// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Core POD types for the planar 2D transform gizmo.

/// Active or hovered planar axis handle for [`super::Gizmo2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveAxis2D {
    /// No 2D handle is hovered or active.
    #[default]
    None,
    /// Horizontal planar X axis arrow or scale stem.
    X,
    /// Vertical planar Y axis arrow or scale stem.
    Y,
    /// Unconstrained planar XY translation quad.
    XY,
    /// Out-of-plane Z rotation ring handle.
    ZRing,
    /// Central uniform XY scaling handle.
    Uniform,
}

/// Orthographic viewport sizing metrics mapping constant screen-pixel handle spans into 2D world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gizmo2DScreenMetrics {
    /// World-space XY pivot of the gizmo origin.
    pub origin: [f32; 2],
    /// Arrow / ring radius length in 2D world units.
    pub axis_len: f32,
    /// Half-width / radial hit tolerance in 2D world units.
    pub pick_radius: f32,
}

impl Gizmo2DScreenMetrics {
    /// Sanitizes raw origin, world axis length, and hit radius inputs into finite positive bounds.
    ///
    /// Non-finite origins reset to `[0.0, 0.0]`; non-finite or non-positive spans clamp to safe minimums.
    #[must_use]
    pub fn from_viewport(origin: [f32; 2], ortho_scale: f32, viewport_height_px: f32) -> Self {
        let safe_origin = [
            if origin[0].is_finite() {
                origin[0]
            } else {
                0.0
            },
            if origin[1].is_finite() {
                origin[1]
            } else {
                0.0
            },
        ];
        let span_y = if ortho_scale.is_finite() {
            ortho_scale.abs().max(0.1)
        } else {
            10.0
        };
        let vh = if viewport_height_px.is_finite() {
            viewport_height_px.max(64.0)
        } else {
            720.0
        };
        let axis_len = (span_y * (76.0 / vh)).clamp(0.12, 25.0);
        let pick_radius = (span_y * (12.0 / vh)).clamp(0.03, 4.0);
        Self {
            origin: safe_origin,
            axis_len,
            pick_radius,
        }
    }
}

/// Output transform delta emitted per frame while dragging a 2D gizmo handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gizmo2DDelta {
    /// Incremental world-space planar XY displacement relative to drag start.
    Translate([f32; 2]),
    /// Cumulative signed rotation angle delta in radians around `+Z`.
    RotateRad(f32),
    /// Scale multiplier factors `[sx, sy]` relative to start scale.
    Scale([f32; 2]),
}
