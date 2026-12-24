// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Template variant catalog, clickable Screen Flow prototype pane, and interactive usage scanner.

mod usage_section;
mod view;

pub use usage_section::{
    UI_DESIGNER_TAG_PROTO_SCAN_USAGE, UI_DESIGNER_TAG_USAGE_FILTER_ALL,
    UI_DESIGNER_TAG_USAGE_FILTER_EDGES, UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS, make_ui_import_tag,
    make_usage_edge_tag, make_usage_orphan_tag,
};
pub use view::{
    UI_DESIGNER_TAG_PROTO_ASSET_INPUT, UI_DESIGNER_TAG_PROTO_ASSET_SET,
    UI_DESIGNER_TAG_PROTO_BACK_BTN, UI_DESIGNER_TAG_PROTO_FIRE_ACTIONS,
    UI_DESIGNER_TAG_PROTO_FLOW_LOAD, UI_DESIGNER_TAG_PROTO_FLOW_SAVE, UI_DESIGNER_TAG_PROTO_PANEL,
    UI_DESIGNER_TAG_PROTO_RESET_BTN, UI_DESIGNER_TAG_PROTO_RUN_BTN, UI_DESIGNER_TAG_PROTO_SCROLL,
    UI_DESIGNER_TAG_PROTO_SLOT_CLR, UI_DESIGNER_TAG_PROTO_SLOT_INPUT,
    UI_DESIGNER_TAG_PROTO_SLOT_SET, UI_DESIGNER_TAG_PROTO_TOGGLE_BTN,
    UI_DESIGNER_TAG_PROTO_TPL_LOAD, UI_DESIGNER_TAG_PROTO_TPL_SAVE, build_prototype_pane,
    make_proto_route_tag, make_proto_variant_tag,
};
