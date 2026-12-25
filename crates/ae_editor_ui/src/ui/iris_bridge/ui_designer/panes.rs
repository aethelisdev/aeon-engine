// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Right-hand declarative side panes for responsive/WCAG auditing, text asset diff preview,
//! live UI debugging, and clickable Screen Flow prototyping.

pub mod audit;
pub mod audit_mock_tpl;
pub mod diff_preview;
pub mod live_debug;
pub mod prototype;
pub mod splitter;

pub use audit::{
    UI_DESIGNER_TAG_AUDIT_PANEL, UI_DESIGNER_TAG_AUDIT_SCROLL, UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN,
    UI_DESIGNER_TAG_BREAKPOINT_AUTO_BTN, UI_DESIGNER_TAG_BREAKPOINT_BTN,
    UI_DESIGNER_TAG_MOCK_VM_BTN, UI_DESIGNER_TAG_SAFE_AREA_BTN, build_designer_audit_pane,
    draw_safe_area_guides, make_audit_issue_tag,
};
pub use audit_mock_tpl::{
    UI_DESIGNER_TAG_MOCK_KEY_INPUT, UI_DESIGNER_TAG_MOCK_SET_BTN, UI_DESIGNER_TAG_MOCK_VAL_INPUT,
    UI_DESIGNER_TAG_OV_APPLY_BTN, UI_DESIGNER_TAG_OV_PROP_INPUT, UI_DESIGNER_TAG_OV_VAL_INPUT,
    make_mock_del_tag, make_mock_edit_tag,
};
pub use diff_preview::{
    UI_DESIGNER_TAG_DIFF_CLEAR_BTN, UI_DESIGNER_TAG_DIFF_OPEN_BTN, UI_DESIGNER_TAG_DIFF_PANEL,
    UI_DESIGNER_TAG_DIFF_SCROLL, UI_DESIGNER_TAG_DIFF_TOGGLE_BTN, build_diff_preview_pane,
};
pub use live_debug::{
    UI_DESIGNER_TAG_DEBUG_CLEAR_BTN, UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN,
    UI_DESIGNER_TAG_DEBUG_PANEL, UI_DESIGNER_TAG_DEBUG_SCROLL, UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN,
    build_live_debugger_pane, draw_hit_test_overlay, make_debug_cost_row_tag,
};
pub use prototype::{
    UI_DESIGNER_TAG_PROTO_ASSET_INPUT, UI_DESIGNER_TAG_PROTO_ASSET_SET,
    UI_DESIGNER_TAG_PROTO_BACK_BTN, UI_DESIGNER_TAG_PROTO_FIRE_ACTIONS,
    UI_DESIGNER_TAG_PROTO_FLOW_LOAD, UI_DESIGNER_TAG_PROTO_FLOW_SAVE, UI_DESIGNER_TAG_PROTO_PANEL,
    UI_DESIGNER_TAG_PROTO_RESET_BTN, UI_DESIGNER_TAG_PROTO_RUN_BTN,
    UI_DESIGNER_TAG_PROTO_SCAN_USAGE, UI_DESIGNER_TAG_PROTO_SCROLL, UI_DESIGNER_TAG_PROTO_SLOT_CLR,
    UI_DESIGNER_TAG_PROTO_SLOT_INPUT, UI_DESIGNER_TAG_PROTO_SLOT_SET,
    UI_DESIGNER_TAG_PROTO_TOGGLE_BTN, UI_DESIGNER_TAG_PROTO_TPL_LOAD,
    UI_DESIGNER_TAG_PROTO_TPL_SAVE, UI_DESIGNER_TAG_USAGE_FILTER_ALL,
    UI_DESIGNER_TAG_USAGE_FILTER_EDGES, UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS, build_prototype_pane,
    make_proto_route_tag, make_proto_variant_tag, make_ui_import_tag, make_usage_edge_tag,
    make_usage_orphan_tag,
};
