// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-independent 2D/3D ribbon tessellation, parallel transport framing, spline subdivision,
//! polyline simplification, and mesh/collider baking for Aeon Engine.

pub mod adaptive;
pub mod bake;
pub mod cross_section;
pub mod frame;
pub mod half;
pub mod joins;
pub mod sampling;
pub mod sanitize;
pub mod spline;
pub mod tessellator;
pub mod types;
pub mod vertex;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_advanced;

pub use adaptive::{AdaptiveSubdivideConfig, adaptive_subdivide};
pub use bake::{
    BakedLineMesh, bake_to_model_data, bake_to_model_data_in_space, bake_to_polyline_collider_2d,
};
pub use cross_section::{
    apply_frame_twist, emit_custom_profile_geometry, emit_multi_plane_geometry, emit_tube_geometry,
};
pub use frame::{
    RibbonFrameInput, RibbonFrameOutputs, build_ribbon_frames, redistribute_closed_loop_twist,
};
pub use half::{f16_to_f32, f32_to_f16, pack_sdf_edge, unpack_sdf_edge};
pub use sanitize::{
    can_use_gpu_local_transform, can_use_gpu_local_transform_aligned, has_non_uniform_scale,
    transform_aabb,
};
pub use spline::{catmull_rom_subdivide, simplify_polyline, simplify_polyline_removed_indices};
pub use tessellator::{ribbon_input_from_component, tessellate_line_renderer, tessellate_ribbon};
pub use types::{
    LineAabb, LineProjection, LineRibbonInput, LineScratchBuffer, LineTessellationStats,
    LineViewParams,
};
pub use vertex::{LineLightingVertex, LineUv1Vertex, LineVertex};
