// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic quad and triangle primitives emitted by UI image and fill generators.

use ae_plugin_api::UiRect;

/// Axis-aligned textured/colored quad emitted by NineSlice, Tiled, and PreserveAspect generators.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiQuadGeometry {
    /// Target screen-space or local UI bounds rectangle.
    pub rect: UiRect,
    /// Sampling `[u0, v0, u1, v1]` rectangle inside the source texture.
    pub uv: UiRect,
    /// Linear RGBA color tint.
    pub color: [f32; 4],
}

/// Textured 2D triangle wedge emitted by arbitrary-angle geometry generators (e.g. `Radial360`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTriangleGeometry {
    /// Three 2D vertex positions in `[x, y]` logical UI coordinates.
    pub positions: [[f32; 2]; 3],
    /// Three normalized `[u, v]` texture coordinates corresponding to `positions`.
    pub uvs: [[f32; 2]; 3],
    /// Linear RGBA color tint.
    pub color: [f32; 4],
}

/// Validates that `bounds` has strictly finite, positive extents and `uv` has finite coordinates.
#[inline]
pub(crate) const fn rect_bounds_and_uv_valid(bounds: UiRect, uv: UiRect) -> bool {
    bounds.min_x.is_finite()
        && bounds.min_y.is_finite()
        && bounds.max_x.is_finite()
        && bounds.max_y.is_finite()
        && bounds.max_x > bounds.min_x
        && bounds.max_y > bounds.min_y
        && uv.min_x.is_finite()
        && uv.min_y.is_finite()
        && uv.max_x.is_finite()
        && uv.max_y.is_finite()
}
