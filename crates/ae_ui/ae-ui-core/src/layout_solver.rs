// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless hybrid `taffy 0.16` + `RectTransform` layout solver supporting Flexbox, Grid,
//! Overlay, WrapBox, RTL mirroring, intrinsic `UiTextMeasurer` wrapping, `UiSafeArea`, and
//! `pixel_perfect` snapping.

mod incremental;
pub mod solver;
pub mod style_map;
#[cfg(test)]
mod tests;
pub mod types;

pub use solver::UiLayoutSolver;
pub use types::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutAlign, UiLayoutFlow,
    UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext, resolve_primary_canvas_direction,
};
