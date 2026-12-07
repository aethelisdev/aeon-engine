// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Retained GPU Scene Buffer & Slot Allocator
//!
//! Provides persistent entity-indexed GPU slot allocation (`GpuInstanceSlot`), compact GPU
//! instance metadata (`GpuInstanceMeta`), incremental ECS dirty synchronization (`GpuSceneTracker`),
//! and resizable persistent WGPU storage buffers (`GpuSceneBuffer`).

mod allocator;
mod buffer;
mod scatter;
mod sync;
pub mod types;

#[cfg(test)]
mod tests;

pub use allocator::GpuSceneSlotAllocator;
pub use buffer::GpuSceneBuffer;
pub use scatter::{
    ContiguousSlotRange, GpuScatterTarget, GpuScatterUploader, GpuSceneUploadPlan,
    GpuSceneUploadStats, coalesce_contiguous_ranges,
};
pub use sync::{GpuSceneSyncParams, GpuSceneTracker};
pub use types::*;