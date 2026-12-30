// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-independent viewport editing state, selection outline, `CatmullRom` control cage, and
//! `Simplify` live preview overlay builders for `LineRenderer`.

pub mod overlay;
pub mod state;

#[cfg(test)]
mod tests;

pub use overlay::{
    LineOverlayParams, build_line_append_preview, build_line_edit_overlay,
    build_line_selection_outline, build_marquee_box_overlay,
};
pub use state::{LineEditMode, LineEditTool, LineHandle};
