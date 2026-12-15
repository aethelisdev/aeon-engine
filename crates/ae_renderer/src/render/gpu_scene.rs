// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Retained GPU Scene Buffer & Slot Allocator
//!
//! Provides persistent entity-indexed GPU slot allocation (`GpuInstanceSlot`), compact GPU
//! instance metadata (`GpuInstanceMeta`), incremental ECS dirty synchronization (`GpuSceneTracker`),
//! and resizable persistent WGPU storage buffers (`GpuSceneBuffer`).

mod allocator;
mod buffer;
mod culling;
mod culling_math;
mod culling_readback;
mod hiz;
mod scatter;
mod sync;
mod sync_counts;
pub mod types;

#[cfg(test)]
mod culling_tests;
#[cfg(test)]
mod mirrored_double_sided_tests;
#[cfg(test)]
mod morph_gpu_tests;
#[cfg(test)]
mod tests;

pub use allocator::GpuSceneSlotAllocator;
pub use buffer::GpuSceneBuffer;
pub use culling::GpuCullingSystem;
pub use culling_math::{
    CullFrameUniform, CullFrustum, DrawIndexedIndirectCmd, DrawIndirectCmd, GpuCullingInputs,
    GpuCullingStats, MAX_CULL_SHADOW_CASCADES, MeshCullPlanOutput, MeshCullPlanParams,
    MeshCullRoute, NUM_PRIMITIVE_CULL_ROUTES, SphereHizProjection, build_mesh_cull_plan,
    cpu_is_sphere_in_frustum, cpu_is_sphere_visible_in_prev_hiz, cpu_project_sphere_hiz_bounds,
};
pub use culling_readback::{GpuCullReadbackStats, decode_cull_readback_bytes};
pub use hiz::GpuOcclusionHiz;
pub use scatter::{
    ContiguousSlotRange, GpuScatterTarget, GpuScatterUploader, GpuSceneUploadPlan,
    GpuSceneUploadStats, coalesce_contiguous_ranges,
};
pub use sync::{GpuSceneSyncParams, GpuSceneTracker};
pub use types::*;
