// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generic `LineRenderer` scripting bridge riding solely on [`crate::ExtensionReadRegistry`]
//! and [`crate::ExtensionCommandQueue`] (`Rule 17.1`).

pub mod cache;
pub mod commands;
pub mod shadow;
#[cfg(test)]
mod tests;
pub mod types;

pub use cache::LineReadCache;
pub use commands::LineScriptCommand;
pub use shadow::{LineEntityShadow, LineWriteShadow, resolve_line_snapshot};
pub use types::{
    LineSnapshot, MAX_LINE_POINTS_PER_CALL, MAX_RECYCLED_LINE_POINT_BUFFERS,
    sanitize_line_emissive, sanitize_line_point, sanitize_line_points_2d, sanitize_line_points_3d,
    sanitize_line_tolerance, sanitize_line_uv_scroll, sanitize_line_width, validate_line_points_2d,
    validate_line_points_3d,
};
