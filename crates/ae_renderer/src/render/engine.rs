// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Render Engine Core Sub-module — Manages RenderState, frame rendering pipelines, and vertex skinning updates.

pub mod frame;
pub mod gpu_profiler;
pub mod skinning;
pub mod state;
pub mod state_3d;

pub use frame::*;
pub use gpu_profiler::GpuPassProfiler;
pub use state::*;
pub use state_3d::*;
