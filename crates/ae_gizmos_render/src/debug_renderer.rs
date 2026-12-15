// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU collider debug wireframe overlay renderer.

pub mod renderer;
#[cfg(test)]
mod tests;

pub use renderer::{DebugCollectParams, DebugRenderer, debug_line_vertex_layout};
