// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compact GPU-ready vertex layouts for unlit and lit ribbon streams.

use bytemuck::{Pod, Zeroable};

/// Base ribbon vertex layout (`32` bytes): position + `Float16x4` HDR color + UV + `Snorm16x2` SDF.
///
/// `sdf_edge` encodes coordinates divided by [`crate::SDF_EDGE_PACK_SCALE`] (`2.0`) so
/// circumscribing round-cap/corner vertices expanded by `1 / cos(step / 2) <= √2` never clamp.
/// Shaders multiply the unpacked `Snorm16x2` attribute by `2.0` before evaluating SDF distance.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LineVertex {
    /// World-space (or baked local-space) vertex position (`12` B).
    pub position: [f32; 3],
    /// Linear HDR RGBA vertex color encoded as IEEE-754 half-float lanes (`8` B).
    pub color_hdr_f16: [u16; 4],
    /// Primary longitudinal and transverse texture coordinates (`8` B, un-scrolled).
    pub uv: [f32; 2],
    /// Signed SDF edge coordinate divided by [`crate::SDF_EDGE_PACK_SCALE`] (`4` B).
    pub sdf_edge: [i16; 2],
}

/// Optional lighting vertex stream (`16` bytes) bound solely for `LineLightingMode::Lit` pipelines.
///
/// Keeping normal/tangent attributes in a secondary stream imposes `0` bytes of bandwidth
/// overhead on `Unlit` ribbons.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LineLightingVertex {
    /// Unit surface normal encoded in `Float16x4` (`w = 0.0`, `8` B).
    pub normal_f16: [u16; 4],
    /// Unit longitudinal tangent encoded in `Float16x4` (`w` = handedness `±1.0`, `8` B).
    pub tangent_f16: [u16; 4],
}

const _: () = assert!(core::mem::size_of::<LineVertex>() == 32);
const _: () = assert!(core::mem::size_of::<LineLightingVertex>() == 16);
