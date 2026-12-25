// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render pass planning, parallel quad recording, pipeline compilation, GPU timestamp profiling,
//! image comparison, and the main [`renderer::UnifiedUiRenderer`] host.

pub mod frame_snapshot;
pub(crate) mod gpu_helpers;
pub mod gpu_profiler;
pub mod image_compare;
pub mod parallel_paint;
mod pass_encode;
pub mod pass_plan;
pub mod pass_splitter;
#[cfg(test)]
mod pass_splitter_tests;
pub mod pipeline;
pub(crate) mod rect_batch;
pub mod renderer;
pub(crate) mod slice_encoder;
