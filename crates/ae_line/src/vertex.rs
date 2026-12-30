// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compact GPU-ready vertex layouts for unlit and lit ribbon streams.

use bytemuck::{Pod, Zeroable};

/// Base ribbon vertex layout (`32` bytes): position + `Float16x4` HDR color + UV + `Float16x2` SDF.
///
/// `sdf_edge` stores IEEE-754 binary16 coordinates directly so circumscribing round-cap/corner
/// vertices expanded by `1 / cos(step / 2) > 1.0` (`1.0824` at 4 segments, `1.4142` at 2) pass
/// straight into shaders with zero clamping or pack-scale multiplication.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LineVertex {
    /// World-space or GPU-transformed local-space vertex position (`12` B).
    pub position: [f32; 3],
    /// Linear HDR RGBA vertex color encoded as IEEE-754 half-float lanes (`8` B).
    pub color_hdr_f16: [u16; 4],
    /// Primary longitudinal and transverse texture coordinates (`8` B, un-scrolled).
    pub uv: [f32; 2],
    /// Signed SDF edge coordinate encoded directly as `Float16x2` (`4` B).
    pub sdf_edge: [u16; 2],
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

/// Optional secondary UV vertex stream (`8` bytes) carrying independent `uv1` coordinates.
///
/// Kept in stream `2` so `LineVertex` remains `32` bytes and `LineLightingVertex` remains `16` bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LineUv1Vertex {
    /// Secondary longitudinal and transverse texture coordinates (`8` B, un-scrolled).
    pub uv1: [f32; 2],
}

const _: () = assert!(core::mem::size_of::<LineVertex>() == 32);
const _: () = assert!(core::mem::size_of::<LineLightingVertex>() == 16);
const _: () = assert!(core::mem::size_of::<LineUv1Vertex>() == 8);
