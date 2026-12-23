// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon UI Designer (AUD) - 2D Visual Canvas, Layout, & HUD Studio
//!
//! Provides a dedicated, resolution-independent WYSIWYG 2D canvas editor for designing
//! in-game HUDs, health bars, interactive buttons, menus, and typography layouts with
//! visual anchor guides, grid snapping, and interactive drag-and-drop.

pub mod anchors;
pub mod layout_ops;
pub mod nine_slice;
pub mod outliner;
pub mod snapping;
pub mod spawning;
pub mod state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_layout_tools;
pub mod types;

pub use anchors::{
    anchors_to_corners, anchors_to_corners_at, corners_to_anchors, set_pivot_keep_rect,
    translate_element_by,
};
pub use layout_ops::{
    UiAlignOp, UiDistributeOp, UiResizeHandle, apply_resize_handle_delta, compute_align_updates,
    compute_distribute_updates, rotate_deg_delta,
};
pub use nine_slice::{
    NineSliceDragState, NineSliceEdge, apply_nine_slice_edge_drag, clamp_nine_slice_border,
    nine_slice_line_positions,
};
pub use outliner::{
    UiOutlinerRow, collect_ui_outliner_rows, detect_ui_element_kind, matches_outliner_query,
};
pub use snapping::{
    MeasureArrow, RulerTick, SnapAxis, SnapGuideLine, SnapResult, compute_alt_measure_arrows,
    compute_ruler_ticks, compute_smart_snap,
};
pub use spawning::spawn_ui_element;
pub use state::{UiDesignerContext, UiDesignerState, capture_drag_start};
pub use types::{CanvasAspectRatio, UiDesignerAction, UiDragState, UiElementType};
