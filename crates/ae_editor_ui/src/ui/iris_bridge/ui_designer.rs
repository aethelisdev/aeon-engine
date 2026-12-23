// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Bridge (`iris_bridge::ui_designer`)
//!
//! Renders the interactive virtual canvas HUD & UI Designer studio using
//! `irisui_widgets::PanZoomViewport` and direct `ActionBus<EngineUiAction>` dispatch.

pub mod anim_timeline;
pub mod canvas;
pub mod data_tokens_tab;
pub mod designer_audit;
pub mod diff_preview_pane;
pub mod layout_actions;
pub mod live_debug_pane;
pub mod logic_editors;
pub mod nine_slice_editor;
pub mod outliner;
pub mod panel;
pub mod popups;
pub mod prototype_pane;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_diff_pane;
#[cfg(test)]
mod tests_live_debugger;
#[cfg(test)]
mod tests_logic_editors;
#[cfg(test)]
mod tests_prototype_pane;
#[cfg(test)]
mod tests_timeline;
pub mod toolbar;
pub mod types;

pub use anim_timeline::{
    UI_DESIGNER_TAG_ANIM_ADD_KEY, UI_DESIGNER_TAG_ANIM_ADD_TRACK, UI_DESIGNER_TAG_ANIM_BIND_GUID,
    UI_DESIGNER_TAG_ANIM_DEL_KEY, UI_DESIGNER_TAG_ANIM_EASING, UI_DESIGNER_TAG_ANIM_PANEL,
    UI_DESIGNER_TAG_ANIM_PLAY, UI_DESIGNER_TAG_ANIM_RULER, UI_DESIGNER_TAG_ANIM_SCRUBBER,
    UI_DESIGNER_TAG_ANIM_STOP, UI_DESIGNER_TAG_ANIM_TOGGLE_BTN, UI_DESIGNER_TAG_ANIM_WRAP,
    make_anim_key_tag, make_anim_track_tag,
};
pub use data_tokens_tab::{
    UI_DESIGNER_TAG_BIND_ADD, UI_DESIGNER_TAG_BIND_CONV, UI_DESIGNER_TAG_BIND_DEL,
    UI_DESIGNER_TAG_BIND_MODE, UI_DESIGNER_TAG_LOC_ADD_SAMPLE, UI_DESIGNER_TAG_LOGIC_TAB_DATA,
    UI_DESIGNER_TAG_THEME_CYCLE, make_bind_row_tag,
};
pub use designer_audit::{
    UI_DESIGNER_TAG_AUDIT_PANEL, UI_DESIGNER_TAG_AUDIT_SCROLL, UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN,
    UI_DESIGNER_TAG_BREAKPOINT_AUTO_BTN, UI_DESIGNER_TAG_BREAKPOINT_BTN,
    UI_DESIGNER_TAG_MOCK_VM_BTN, UI_DESIGNER_TAG_SAFE_AREA_BTN, make_audit_issue_tag,
};
pub use diff_preview_pane::{
    UI_DESIGNER_TAG_DIFF_CLEAR_BTN, UI_DESIGNER_TAG_DIFF_PANEL, UI_DESIGNER_TAG_DIFF_SCROLL,
    UI_DESIGNER_TAG_DIFF_TOGGLE_BTN,
};
pub use live_debug_pane::{
    UI_DESIGNER_TAG_DEBUG_CLEAR_BTN, UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN,
    UI_DESIGNER_TAG_DEBUG_PANEL, UI_DESIGNER_TAG_DEBUG_SCROLL, UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN,
    make_debug_cost_row_tag,
};
pub use logic_editors::{
    UI_DESIGNER_TAG_AG_ADD_ACTION, UI_DESIGNER_TAG_AG_ADD_RULE, UI_DESIGNER_TAG_AG_CYCLE_TRIGGER,
    UI_DESIGNER_TAG_AG_DEL_RULE, UI_DESIGNER_TAG_AG_TOGGLE_RULE, UI_DESIGNER_TAG_LOGIC_PANEL,
    UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS, UI_DESIGNER_TAG_LOGIC_TAB_STATES,
    UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN, UI_DESIGNER_TAG_SM_ADD_EDGE, UI_DESIGNER_TAG_SM_ADD_NODE,
    UI_DESIGNER_TAG_SM_DEL_EDGE, UI_DESIGNER_TAG_SM_DEL_NODE, make_ag_rule_tag, make_sm_node_tag,
};
pub use panel::build_ui_designer_panel;
pub use prototype_pane::{
    UI_DESIGNER_TAG_PROTO_BACK_BTN, UI_DESIGNER_TAG_PROTO_PANEL, UI_DESIGNER_TAG_PROTO_RESET_BTN,
    UI_DESIGNER_TAG_PROTO_RUN_BTN, UI_DESIGNER_TAG_PROTO_SCROLL, UI_DESIGNER_TAG_PROTO_TOGGLE_BTN,
    make_proto_route_tag, make_proto_variant_tag,
};
pub use types::{
    CanvasAspectRatio, UI_DESIGNER_TAG_ADD_ELEMENT_BTN, UI_DESIGNER_TAG_ANCHORS_BTN,
    UI_DESIGNER_TAG_ASPECT_BTN, UI_DESIGNER_TAG_CANVAS_BOARD, UI_DESIGNER_TAG_GRID_BTN,
    UI_DESIGNER_TAG_LETTERBOX, UI_DESIGNER_TAG_OUTLINER_PANEL, UI_DESIGNER_TAG_OUTLINER_SCROLL,
    UI_DESIGNER_TAG_OUTLINER_SEARCH, UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR,
    UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN, UI_DESIGNER_TAG_PANEL_ROOT, UI_DESIGNER_TAG_SNAP_BTN,
    UI_DESIGNER_TAG_TOOLBAR, UI_DESIGNER_TAG_ZOOM_IN, UI_DESIGNER_TAG_ZOOM_OUT,
    UI_DESIGNER_TAG_ZOOM_RESET, UiDesignerPanelState, UiDesignerState, UiDragState, UiElementType,
    encode_element_tag, make_outliner_eye_tag, make_outliner_lock_tag, make_outliner_row_tag,
};
