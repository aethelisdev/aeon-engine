// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless editor state and validation helpers for timeline animation, visual state machines,
//! no-code action graphs, MVVM bindings, and `.aeuitheme`/`.aeuistyle`/`.aeuiloc` tokens.

pub mod action_graph_editor;
pub mod anim_editor;
mod anim_events;
pub mod binding_editor;
pub mod history;
pub(crate) mod io;
pub mod state_machine_editor;
pub mod theme_loc_editor;

pub use action_graph_editor::{
    UiActionGraphEditorState, UiActionTriggerPreset, UiNoCodeActionPreset, action_param_summary,
    action_primary_text, action_summary, default_toggle_visible_action, trigger_label,
};
pub use anim_editor::{
    DEFAULT_ANIM_DURATION_SEC, UiAnimCurvePreset, UiAnimEditorState, UiAnimTargetPreset,
    bezier_handles, format_target_label, next_wrap_mode, resolve_entity_guid, wrap_mode_label,
};
pub use binding_editor::{
    UiBindingEditorState, UiBindingTargetPreset, UiConverterPreset, binding_mode_label,
    next_binding_mode,
};
pub use history::{MAX_EDITOR_HISTORY_STEPS, SnapshotHistory};
pub use state_machine_editor::{
    STATE_NODE_SIZE, UiStateGraphBody, UiStateMachineError, UiStateMachineGraph, UiStateNode,
    next_standard_state, pick_transition_at, state_node_center, visual_state_label,
};
pub use theme_loc_editor::{
    UiThemeLocEditorState, default_stylesheet, next_builtin_theme_mode, next_style_property,
    parse_style_decl_value_for_property, parse_style_decl_value_text, parse_token_value_text,
    style_property_label, theme_mode_label,
};
