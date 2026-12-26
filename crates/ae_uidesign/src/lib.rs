// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon UI Designer (AUD) - 2D Visual Canvas, Layout, & HUD Studio
//!
//! Provides a dedicated, resolution-independent WYSIWYG 2D canvas editor for designing
//! in-game HUDs, health bars, interactive buttons, menus, and typography layouts with
//! visual anchor guides, grid snapping, and interactive drag-and-drop.

pub mod anchors;
pub mod breakpoints;
pub mod editors;
pub mod layout_ops;
pub mod nine_slice;
pub mod outliner;
pub mod preview;
pub mod snapping;
pub mod spawning;
pub mod state;
#[cfg(test)]
mod tests;
pub mod types;
pub mod wcag;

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
pub use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleProperty, UiStyleRule, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeMode, UiTokenValue,
};
pub use ae_ui_reactive::template::UiExposedPropValue;
pub use anchors::{
    anchors_to_corners, anchors_to_corners_at, corners_to_anchors, set_pivot_keep_rect,
    translate_element_by,
};
pub use breakpoints::{UiBreakpointPreset, resolve_active_canvas_size};
pub use editors::{
    DEFAULT_ANIM_DURATION_SEC, MAX_EDITOR_HISTORY_STEPS, STATE_NODE_SIZE, SnapshotHistory,
    UiActionGraphEditorState, UiActionTriggerPreset, UiAnimCurvePreset, UiAnimEditorState,
    UiAnimTargetPreset, UiBindingEditorState, UiBindingTargetPreset, UiConverterPreset,
    UiNoCodeActionPreset, UiStateGraphBody, UiStateMachineError, UiStateMachineGraph, UiStateNode,
    UiThemeLocEditorState, action_param_summary, action_primary_text, action_summary,
    bezier_handles, binding_mode_label, default_stylesheet, default_toggle_visible_action,
    format_target_label, next_binding_mode, next_builtin_theme_mode, next_standard_state,
    next_style_property, next_wrap_mode, parse_style_decl_value_for_property,
    parse_style_decl_value_text, parse_token_value_text, pick_transition_at, resolve_entity_guid,
    state_node_center, style_property_label, theme_mode_label, trigger_label, visual_state_label,
    wrap_mode_label,
};
pub use layout_ops::{
    UiAlignOp, UiDistributeOp, UiResizeHandle, apply_group_resize_delta, apply_resize_handle_delta,
    compute_align_updates, compute_distribute_updates, compute_group_bounds, compute_resized_rect,
    resize_handle_axes, rotate_deg_delta,
};
pub use nine_slice::{
    NineSliceDragState, NineSliceEdge, apply_nine_slice_edge_drag, clamp_nine_slice_border,
    nine_slice_line_positions,
};
pub use outliner::{
    UiOutlinerRow, collect_designer_canvas_elements, collect_ui_outliner_rows,
    collect_ui_outliner_rows_filtered, default_designer_canvas, detect_ui_element_kind,
    is_ui_element_effectively_visible, matches_outliner_query, owning_ui_canvas,
    should_draw_in_designer_canvas,
};
pub use preview::{
    LIVE_PUSH_MAGIC, LIVE_PUSH_VERSION, LivePushTransport, LoopbackLivePushTransport,
    MAX_LCS_DIFF_LINES, MAX_PROTOTYPE_EVENTS, MAX_VARIANT_MATRIX_CELLS, MockViewModelPreview,
    OverdrawHeatBucket, OverdrawHeatmap, PrototypePreviewNode, TemplatePreviewSnapshot, UiDiffLine,
    UiDiffLineKind, UiDpiScaleCurve, UiDpiScalePoint, UiFlowPrototypeState, UiLivePushPayload,
    UiLocaleOverflowBadge, UiPseudoStateLock, UiSizingMode, UiSizingReflowPreview,
    UiTemplateCatalogEntry, UiTemplateCatalogState, UiTextDiffReport, compute_overdraw_heatmap,
    compute_text_diff_summary, decode_live_push_frame, default_demo_flow, encode_live_push_frame,
    evaluate_locale_overflow, flow_outcome_label, inspect_template_instance_preview,
    nav_mode_label, pseudo_lock_to_interaction_state, resolve_active_prototype_preview,
    resolve_axis_extent, resolve_locked_pseudo_style, solve_sizing_reflow_preview,
};
pub use snapping::{
    MeasureArrow, RulerTick, SnapAxis, SnapGuideLine, SnapResult, compute_alt_measure_arrows,
    compute_resize_smart_snap, compute_ruler_ticks, compute_smart_snap,
};
pub use spawning::{
    attach_to_ui_canvas, ensure_ui_canvas, is_ui_scene_component, spawn_ui_element,
};
pub use state::{
    UiDesignerState, UiLogicEditorTab, UiPivotDragState, UiResizeDragState, UiRotateDragState,
    UiUsageFilterMode, UiUsageScanSummary, capture_drag_start,
};
pub use types::{CanvasAspectRatio, UiDragState, UiElementType};
pub use wcag::{
    DEFAULT_CANVAS_BACKDROP_RGB, DEFAULT_MIN_TOUCH_TARGET_PX, UiA11yIssue, UiA11yIssueKind,
    WCAG_AA_LARGE_RATIO, WCAG_AA_NORMAL_RATIO, WCAG_AAA_RATIO, WcagLevel, audit_ui_accessibility,
    blend_over_rgb, classify_contrast, contrast_ratio, relative_luminance,
};
