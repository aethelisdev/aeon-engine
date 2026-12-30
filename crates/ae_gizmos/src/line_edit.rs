// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-independent viewport editing state, selection outline, `CatmullRom` control cage, and
//! `Simplify` live preview overlay builders for `LineRenderer`.

pub mod overlay;
pub mod state;

#[cfg(test)]
mod tests;

pub use overlay::{LineOverlayParams, build_line_edit_overlay, build_line_selection_outline};
pub use state::{LineEditMode, LineEditTool, LineHandle};
