// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bottom-dock declarative UI editors for `.aeuianim` timelines, visual state machines,
//! `.aeuiaction` graphs, MVVM bindings, and `.aeuitheme`/`.aeuistyle`/`.aeuiloc` tokens.

pub mod anim_timeline;
pub mod data_tokens_tab;
pub mod logic_editors;

pub use anim_timeline::{
    UI_DESIGNER_TAG_ANIM_ADD_KEY, UI_DESIGNER_TAG_ANIM_ADD_TRACK, UI_DESIGNER_TAG_ANIM_BIND_GUID,
    UI_DESIGNER_TAG_ANIM_DEL_KEY, UI_DESIGNER_TAG_ANIM_EASING, UI_DESIGNER_TAG_ANIM_PANEL,
    UI_DESIGNER_TAG_ANIM_PLAY, UI_DESIGNER_TAG_ANIM_RULER, UI_DESIGNER_TAG_ANIM_SCRUBBER,
    UI_DESIGNER_TAG_ANIM_STOP, UI_DESIGNER_TAG_ANIM_TOGGLE_BTN, UI_DESIGNER_TAG_ANIM_WRAP,
    build_anim_timeline_pane, make_anim_key_tag, make_anim_track_tag,
};
pub use data_tokens_tab::{
    UI_DESIGNER_TAG_BIND_ADD, UI_DESIGNER_TAG_BIND_CONV, UI_DESIGNER_TAG_BIND_DEL,
    UI_DESIGNER_TAG_BIND_MODE, UI_DESIGNER_TAG_LOC_ADD_SAMPLE, UI_DESIGNER_TAG_LOGIC_TAB_DATA,
    UI_DESIGNER_TAG_THEME_CYCLE, make_bind_row_tag,
};
pub use logic_editors::{
    UI_DESIGNER_TAG_AG_ADD_ACTION, UI_DESIGNER_TAG_AG_ADD_RULE, UI_DESIGNER_TAG_AG_CYCLE_TRIGGER,
    UI_DESIGNER_TAG_AG_DEL_RULE, UI_DESIGNER_TAG_AG_TOGGLE_RULE, UI_DESIGNER_TAG_LOGIC_PANEL,
    UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS, UI_DESIGNER_TAG_LOGIC_TAB_STATES,
    UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN, UI_DESIGNER_TAG_SM_ADD_EDGE, UI_DESIGNER_TAG_SM_ADD_NODE,
    UI_DESIGNER_TAG_SM_DEL_EDGE, UI_DESIGNER_TAG_SM_DEL_NODE, build_logic_editors_pane,
    make_ag_rule_tag, make_sm_node_tag,
};
