// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Engine-side `LineRenderer` scripting bridge coordinating cache population, FIFO command
//! flushing, 2D polyline collider baking, and end-of-frame GPU model baking.

pub mod apply;
pub mod bridge;
#[cfg(test)]
mod tests;

pub use apply::{
    PendingLineBake, apply_line_commands, cgmath_to_glam, default_bake_view,
    flush_pending_line_model_bakes, populate_line_read_cache,
};
pub use bridge::LineScriptBridge;
