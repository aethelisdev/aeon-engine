// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon UI Designer (AUD) - 2D Visual Canvas, Layout, & HUD Studio
//!
//! Provides a dedicated, resolution-independent WYSIWYG 2D canvas editor for designing
//! in-game HUDs, health bars, interactive buttons, menus, and typography layouts with
//! visual anchor guides, grid snapping, and interactive drag-and-drop.

pub mod action_graph_editor;
pub mod anchors;
pub mod anim_editor;
pub mod asset_diff;
pub mod binding_editor;
pub mod breakpoints;
pub mod flow_prototype;
pub mod layout_ops;
pub mod nine_slice;
pub mod outliner;
pub mod preview_overrides;
pub mod snapping;
pub mod spawning;
pub mod state;
pub mod state_machine_editor;
pub mod template_catalog;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_anim_editor;
#[cfg(test)]
mod tests_asset_diff;
#[cfg(test)]
mod tests_breakpoints_wcag;
#[cfg(test)]
mod tests_catalog_prototype;
#[cfg(test)]
mod tests_data_style_loc;
#[cfg(test)]
mod tests_layout_tools;
#[cfg(test)]
mod tests_state_action_editors;
pub mod theme_loc_editor;
pub mod types;
pub mod wcag;

pub use action_graph_editor::{
    UiActionGraphEditorState, UiActionTriggerPreset, action_summary, default_toggle_visible_action,
    trigger_label,
};
pub use ae_ui_flow::action_graph::{
    UiActionGraphAsset, UiActionGraphError, UiActionRule, UiActionTrigger, UiNoCodeAction,
    UiVisibilityActionMode,
};
pub use ae_ui_reactive::animation::{
    UiAnimClipAsset, UiAnimError, UiAnimPropertyTarget, UiAnimTrack, UiAnimValue, UiEasing,
    UiKeyframe, UiPlaybackWrapMode, UiStateMachine, UiStateSnapshot, UiStateTransitionSpec,
    UiVisualState,
};
pub use ae_ui_reactive::binding::{UiBinding, UiBindingMode, UiBindingTarget};
pub use ae_ui_reactive::style::{UiStyleSheetAsset, UiThemeAsset, UiThemeMode, UiTokenValue};
pub use anchors::{
    anchors_to_corners, anchors_to_corners_at, corners_to_anchors, set_pivot_keep_rect,
    translate_element_by,
};
pub use anim_editor::{
    DEFAULT_ANIM_DURATION_SEC, UiAnimCurvePreset, UiAnimEditorState, UiAnimTargetPreset,
    bezier_handles, format_target_label, next_wrap_mode, resolve_entity_guid, wrap_mode_label,
};
pub use asset_diff::{
    MAX_LCS_DIFF_LINES, UiDiffLine, UiDiffLineKind, UiTextDiffReport, compute_text_diff_summary,
};
pub use binding_editor::{
    UiBindingEditorState, UiConverterPreset, binding_mode_label, next_binding_mode,
};
pub use breakpoints::{UiBreakpointPreset, resolve_active_canvas_size};
pub use flow_prototype::{
    MAX_PROTOTYPE_EVENTS, UiFlowPrototypeState, default_demo_flow, flow_outcome_label,
    nav_mode_label,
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
pub use preview_overrides::{
    MockViewModelPreview, TemplatePreviewSnapshot, apply_instance_override_and_preserve,
    inspect_template_instance_preview,
};
pub use snapping::{
    MeasureArrow, RulerTick, SnapAxis, SnapGuideLine, SnapResult, compute_alt_measure_arrows,
    compute_ruler_ticks, compute_smart_snap,
};
pub use spawning::spawn_ui_element;
pub use state::{UiDesignerContext, UiDesignerState, UiLogicEditorTab, capture_drag_start};
pub use state_machine_editor::{
    STATE_NODE_SIZE, UiStateMachineError, UiStateMachineGraph, UiStateNode, next_standard_state,
    visual_state_label,
};
pub use template_catalog::{
    MAX_VARIANT_MATRIX_CELLS, UiTemplateCatalogEntry, UiTemplateCatalogState,
};
pub use theme_loc_editor::{
    UiThemeLocEditorState, default_stylesheet, next_builtin_theme_mode, theme_mode_label,
};
pub use types::{CanvasAspectRatio, UiDesignerAction, UiDragState, UiElementType};
pub use wcag::{
    DEFAULT_CANVAS_BACKDROP_RGB, DEFAULT_MIN_TOUCH_TARGET_PX, UiA11yIssue, UiA11yIssueKind,
    WCAG_AA_LARGE_RATIO, WCAG_AA_NORMAL_RATIO, WCAG_AAA_RATIO, WcagLevel, audit_ui_accessibility,
    blend_over_rgb, classify_contrast, contrast_ratio, relative_luminance,
};
