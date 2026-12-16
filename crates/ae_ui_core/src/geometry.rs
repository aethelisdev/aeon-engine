// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure CPU UI geometry generators (`NineSlice`, `Tiled`, `PreserveAspect`, and `Radial360`)
//! producing normalized quad and triangle draw primitives independent of WGPU.

pub mod image_modes;
pub mod radial;
#[cfg(test)]
mod tests;
pub mod types;

pub use image_modes::{
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_tiled_quads,
};
pub use radial::{UiRadialFillDirection, UiRadialOrigin, generate_radial_360_triangles};
pub use types::{UiQuadGeometry, UiTriangleGeometry};
