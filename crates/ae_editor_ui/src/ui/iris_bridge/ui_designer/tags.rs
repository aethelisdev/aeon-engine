// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Centralized semantic `UiTag` registry for the 2D Visual UI Designer.
//!
//! Consolidates static tag constants and indexed tag constructors into a single
//! collision-tested module so all UI Designer panes share one authoritative namespace.

use ae_uidesign::{NineSliceEdge, UiA11yIssueKind, UiResizeHandle};
use irisui::prelude::UiTag;

// --- canvas/handles.rs ---
pub const UI_DESIGNER_TAG_RESIZE_BASE: UiTag = UiTag::from_str("ui_designer.resize_handle");
/// Semantic tag identifying the selected element's rotation handle knob.
pub const UI_DESIGNER_TAG_ROTATE_HANDLE: u64 = UiTag::from_str("ui_designer.rotate_handle").raw();
/// Semantic tag identifying the selected element's draggable pivot crosshair handle.
pub const UI_DESIGNER_TAG_PIVOT_HANDLE: u64 = UiTag::from_str("ui_designer.pivot_handle").raw();
/// Semantic tag identifying the multi-selection group bounding-box move grip handle.
pub const UI_DESIGNER_TAG_GROUP_MOVE_HANDLE: u64 =
    UiTag::from_str("ui_designer.group_move_handle").raw();
/// Builds the stable semantic tag identifying one of the eight perimeter resize handles.
#[inline]
#[must_use]
pub const fn make_resize_handle_tag(handle: UiResizeHandle) -> u64 {
    UI_DESIGNER_TAG_RESIZE_BASE.indexed(handle as u64).raw()
}

// --- editors/ag_inspector.rs ---
pub const UI_DESIGNER_TAG_AG_ACTION_BASE: UiTag = UiTag::from_str("ui_designer.ag.action");
pub const UI_DESIGNER_TAG_AG_ACTION_DEL_BASE: UiTag = UiTag::from_str("ui_designer.ag.action_del");
/// Tag for the editable primary text parameter input inside the Action Graph inspector.
pub const UI_DESIGNER_TAG_AG_PARAM_TEXT: u64 = UiTag::from_str("ui_designer.ag.param_text").raw();
/// Tag applying the text parameter draft onto the selected action.
pub const UI_DESIGNER_TAG_AG_PARAM_SET: u64 = UiTag::from_str("ui_designer.ag.param_set").raw();
/// Tag toggling the discrete mode/flag on the selected action.
pub const UI_DESIGNER_TAG_AG_PARAM_FLAG: u64 = UiTag::from_str("ui_designer.ag.param_flag").raw();
/// Deterministic semantic tag selecting action row `idx` within the selected rule.
#[inline]
#[must_use]
pub const fn make_ag_action_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_AG_ACTION_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag removing action `idx` from the selected rule.
#[inline]
#[must_use]
pub const fn make_ag_action_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_AG_ACTION_DEL_BASE.indexed(idx as u64).raw()
}

// --- editors/anim_curve.rs ---
pub const UI_DESIGNER_TAG_CURVE_VP: u64 = UiTag::from_str("ui_designer.anim.curve_vp").raw();
pub const UI_DESIGNER_TAG_CURVE_BOARD: u64 = UiTag::from_str("ui_designer.anim.curve_board").raw();
/// Tag for dragging cubic-Bezier control handle `P1`.
pub const UI_DESIGNER_TAG_CURVE_H1: u64 = UiTag::from_str("ui_designer.anim.curve_h1").raw();
/// Tag for dragging cubic-Bezier control handle `P2`.
pub const UI_DESIGNER_TAG_CURVE_H2: u64 = UiTag::from_str("ui_designer.anim.curve_h2").raw();

// --- editors/anim_timeline.rs ---
/// Tag for the toolbar button toggling the `.aeuianim` timeline pane.
pub const UI_DESIGNER_TAG_ANIM_TOGGLE_BTN: u64 = UiTag::from_str("ui_designer.toolbar.anim").raw();
/// Tag for the `.aeuianim` timeline pane root container.
pub const UI_DESIGNER_TAG_ANIM_PANEL: u64 = UiTag::from_str("ui_designer.anim.panel").raw();
/// Tag for the preview Play/Pause transport button.
pub const UI_DESIGNER_TAG_ANIM_PLAY: u64 = UiTag::from_str("ui_designer.anim.play").raw();
/// Tag for the Stop & Rewind transport button.
pub const UI_DESIGNER_TAG_ANIM_STOP: u64 = UiTag::from_str("ui_designer.anim.stop").raw();
/// Tag for the WrapMode cycle button (`Once` / `Loop` / `PingPong`).
pub const UI_DESIGNER_TAG_ANIM_WRAP: u64 = UiTag::from_str("ui_designer.anim.wrap").raw();
/// Tag for adding a track bound to the currently selected entity's `EntityGuid`.
pub const UI_DESIGNER_TAG_ANIM_ADD_TRACK: u64 = UiTag::from_str("ui_designer.anim.add_track").raw();
/// Tag for rebinding the active track to the currently selected entity's `EntityGuid`.
pub const UI_DESIGNER_TAG_ANIM_BIND_GUID: u64 = UiTag::from_str("ui_designer.anim.bind_guid").raw();
/// Tag for inserting/updating a keyframe at the current scrub timestamp.
pub const UI_DESIGNER_TAG_ANIM_ADD_KEY: u64 = UiTag::from_str("ui_designer.anim.add_key").raw();
/// Tag for removing the selected keyframe.
pub const UI_DESIGNER_TAG_ANIM_DEL_KEY: u64 = UiTag::from_str("ui_designer.anim.del_key").raw();
/// Tag for cycling the active keyframe easing preset (`Linear`..`Bezier`).
pub const UI_DESIGNER_TAG_ANIM_EASING: u64 = UiTag::from_str("ui_designer.anim.easing").raw();
/// Tag for the adaptive time ruler strip.
pub const UI_DESIGNER_TAG_ANIM_RULER: u64 = UiTag::from_str("ui_designer.anim.ruler").raw();
/// Tag for the interactive scrubber track.
pub const UI_DESIGNER_TAG_ANIM_SCRUBBER: u64 = UiTag::from_str("ui_designer.anim.scrubber").raw();
/// Tag for applying sampled `.aeuianim` values immediately onto matching ECS entities.
pub const UI_DESIGNER_TAG_ANIM_APPLY: u64 = UiTag::from_str("ui_designer.anim.apply").raw();
/// Tag for saving the active `.aeuianim` clip via OS save dialog.
pub const UI_DESIGNER_TAG_ANIM_SAVE: u64 = UiTag::from_str("ui_designer.anim.save").raw();
/// Tag for loading a `.aeuianim` clip via OS open dialog.
pub const UI_DESIGNER_TAG_ANIM_OPEN: u64 = UiTag::from_str("ui_designer.anim.open").raw();
/// Tag cycling the target channel preset assigned when inserting a new track.
pub const UI_DESIGNER_TAG_ANIM_TARGET_PRESET: u64 =
    UiTag::from_str("ui_designer.anim.target_preset").raw();
pub const UI_DESIGNER_TAG_TRACK_BASE: UiTag = UiTag::from_str("ui_designer.anim.track");
pub const UI_DESIGNER_TAG_KEY_BASE: UiTag = UiTag::from_str("ui_designer.anim.key");
/// Deterministic semantic tag identifying track row `idx`.
#[inline]
#[must_use]
pub const fn make_anim_track_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_TRACK_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag identifying keyframe jump pill `idx`.
#[inline]
#[must_use]
pub const fn make_anim_key_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_KEY_BASE.indexed(idx as u64).raw()
}

// --- editors/data_tokens_tab.rs ---
/// Tag switching the Logic dock to the Data Binding / Theme Tokens / Locale tab.
pub const UI_DESIGNER_TAG_LOGIC_TAB_DATA: u64 = UiTag::from_str("ui_designer.logic.tab_data").raw();
/// Tag adding a sample MVVM binding targeting the currently selected entity.
pub const UI_DESIGNER_TAG_BIND_ADD: u64 = UiTag::from_str("ui_designer.bind.add").raw();
/// Tag removing the selected MVVM binding entry.
pub const UI_DESIGNER_TAG_BIND_DEL: u64 = UiTag::from_str("ui_designer.bind.del").raw();
/// Tag cycling the selected binding's synchronization mode.
pub const UI_DESIGNER_TAG_BIND_MODE: u64 = UiTag::from_str("ui_designer.bind.mode").raw();
/// Tag cycling the selected binding's value converter preset.
pub const UI_DESIGNER_TAG_BIND_CONV: u64 = UiTag::from_str("ui_designer.bind.conv").raw();
/// Tag cycling the binding target widget/property preset.
pub const UI_DESIGNER_TAG_BIND_TARGET: u64 = UiTag::from_str("ui_designer.bind.target").raw();
/// Tag saving `.aeuibind` bindings JSON via OS save dialog.
pub const UI_DESIGNER_TAG_BIND_SAVE: u64 = UiTag::from_str("ui_designer.bind.save").raw();
/// Tag loading `.aeuibind` bindings JSON via OS open dialog.
pub const UI_DESIGNER_TAG_BIND_LOAD: u64 = UiTag::from_str("ui_designer.bind.load").raw();
/// Tag cycling the active built-in theme mode (`Dark` / `Light` / `HighContrast`).
pub const UI_DESIGNER_TAG_THEME_CYCLE: u64 = UiTag::from_str("ui_designer.theme.cycle").raw();
/// Tag inserting or updating a localization entry from editable key/value draft fields.
pub const UI_DESIGNER_TAG_LOC_SET: u64 = UiTag::from_str("ui_designer.loc.set").raw();
/// Tag saving the active `.aeuitheme` asset via OS save dialog.
pub const UI_DESIGNER_TAG_THEME_SAVE: u64 = UiTag::from_str("ui_designer.theme.save").raw();
/// Tag reloading a `.aeuitheme` asset via OS open dialog.
pub const UI_DESIGNER_TAG_THEME_LOAD: u64 = UiTag::from_str("ui_designer.theme.load").raw();
/// Tag saving the active `.aeuistyle` asset via OS save dialog.
pub const UI_DESIGNER_TAG_STYLE_SAVE: u64 = UiTag::from_str("ui_designer.style.save").raw();
/// Tag reloading a `.aeuistyle` asset via OS open dialog.
pub const UI_DESIGNER_TAG_STYLE_LOAD: u64 = UiTag::from_str("ui_designer.style.load").raw();
/// Tag saving the active `.aeuiloc` asset via OS save dialog.
pub const UI_DESIGNER_TAG_LOC_SAVE: u64 = UiTag::from_str("ui_designer.loc.save").raw();
/// Tag reloading a `.aeuiloc` asset via OS open dialog.
pub const UI_DESIGNER_TAG_LOC_LOAD: u64 = UiTag::from_str("ui_designer.loc.load").raw();
/// Tag applying active theme tokens and locale entries onto visible ECS UI entities with Undo.
pub const UI_DESIGNER_TAG_TOKENS_APPLY_WORLD: u64 =
    UiTag::from_str("ui_designer.tokens.apply_world").raw();
/// Tag for the editable ViewModel name input field.
pub const UI_DESIGNER_TAG_BIND_VM_INPUT: u64 = UiTag::from_str("ui_designer.bind.vm_input").raw();
/// Tag for the editable source property path input field.
pub const UI_DESIGNER_TAG_BIND_PATH_INPUT: u64 =
    UiTag::from_str("ui_designer.bind.path_input").raw();
/// Tag for the editable localization key input field.
pub const UI_DESIGNER_TAG_LOC_KEY_INPUT: u64 = UiTag::from_str("ui_designer.loc.key_input").raw();
/// Tag for the editable localization template value input field.
pub const UI_DESIGNER_TAG_LOC_VAL_INPUT: u64 = UiTag::from_str("ui_designer.loc.val_input").raw();
pub const UI_DESIGNER_TAG_BIND_ROW_BASE: UiTag = UiTag::from_str("ui_designer.bind.row");
/// Tag exporting the active `.aeuiloc` table as RFC 4180 CSV.
pub const UI_DESIGNER_TAG_LOC_EXP_CSV: u64 = UiTag::from_str("ui_designer.loc.exp_csv").raw();
/// Tag importing a CSV translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_CSV: u64 = UiTag::from_str("ui_designer.loc.imp_csv").raw();
/// Tag exporting the active `.aeuiloc` table as Gettext PO.
pub const UI_DESIGNER_TAG_LOC_EXP_PO: u64 = UiTag::from_str("ui_designer.loc.exp_po").raw();
/// Tag importing a Gettext PO translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_PO: u64 = UiTag::from_str("ui_designer.loc.imp_po").raw();
/// Tag exporting the active `.aeuiloc` table as XLIFF 1.2.
pub const UI_DESIGNER_TAG_LOC_EXP_XLIFF: u64 = UiTag::from_str("ui_designer.loc.exp_xliff").raw();
/// Tag importing an XLIFF 1.2 translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_XLIFF: u64 = UiTag::from_str("ui_designer.loc.imp_xliff").raw();
/// Deterministic semantic tag for binding row `idx`.
#[inline]
#[must_use]
pub const fn make_bind_row_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_BIND_ROW_BASE.indexed(idx as u64).raw()
}

// --- editors/logic_editors.rs ---
/// Tag for the toolbar toggle controlling the State Machine / Action Graph dock pane.
pub const UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.logic").raw();
/// Tag for the bottom logic dock container.
pub const UI_DESIGNER_TAG_LOGIC_PANEL: u64 = UiTag::from_str("ui_designer.logic.panel").raw();
/// Tag switching to the State Machine tab.
pub const UI_DESIGNER_TAG_LOGIC_TAB_STATES: u64 =
    UiTag::from_str("ui_designer.logic.tab_states").raw();
/// Tag switching to the `.aeuiaction` Action Graph tab.
pub const UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS: u64 =
    UiTag::from_str("ui_designer.logic.tab_actions").raw();
/// Tag adding a new visual state node.
pub const UI_DESIGNER_TAG_SM_ADD_NODE: u64 = UiTag::from_str("ui_designer.sm.add_node").raw();
/// Tag removing the selected visual state node.
pub const UI_DESIGNER_TAG_SM_DEL_NODE: u64 = UiTag::from_str("ui_designer.sm.del_node").raw();
/// Tag adding a transition edge targeting the selected state node.
pub const UI_DESIGNER_TAG_SM_ADD_EDGE: u64 = UiTag::from_str("ui_designer.sm.add_edge").raw();
/// Tag removing the selected transition edge.
pub const UI_DESIGNER_TAG_SM_DEL_EDGE: u64 = UiTag::from_str("ui_designer.sm.del_edge").raw();
/// Tag compiling and storing the active visual State Machine graph on [`UiDesignerState`].
pub const UI_DESIGNER_TAG_SM_COMPILE: u64 = UiTag::from_str("ui_designer.sm.compile").raw();
/// Tag saving the active visual State Machine graph as `.aeuism`.
pub const UI_DESIGNER_TAG_SM_SAVE: u64 = UiTag::from_str("ui_designer.sm.save").raw();
/// Tag loading a `.aeuism` visual State Machine graph from disk.
pub const UI_DESIGNER_TAG_SM_OPEN: u64 = UiTag::from_str("ui_designer.sm.open").raw();
/// Tag adding a new `Trigger -> Action` rule.
pub const UI_DESIGNER_TAG_AG_ADD_RULE: u64 = UiTag::from_str("ui_designer.ag.add_rule").raw();
/// Tag removing the selected action rule.
pub const UI_DESIGNER_TAG_AG_DEL_RULE: u64 = UiTag::from_str("ui_designer.ag.del_rule").raw();
/// Tag toggling the selected action rule's enabled state.
pub const UI_DESIGNER_TAG_AG_TOGGLE_RULE: u64 = UiTag::from_str("ui_designer.ag.toggle").raw();
/// Tag cycling the selected action rule's trigger condition.
pub const UI_DESIGNER_TAG_AG_CYCLE_TRIGGER: u64 =
    UiTag::from_str("ui_designer.ag.cycle_trigger").raw();
/// Tag cycling the action kind preset used by `+ Rule` and `+ Action`.
pub const UI_DESIGNER_TAG_AG_CYCLE_ACTION_KIND: u64 =
    UiTag::from_str("ui_designer.ag.cycle_action_kind").raw();
/// Tag appending the selected action preset onto the selected rule.
pub const UI_DESIGNER_TAG_AG_ADD_ACTION: u64 = UiTag::from_str("ui_designer.ag.add_action").raw();
/// Tag saving the active `.aeuiaction` graph via OS save dialog.
pub const UI_DESIGNER_TAG_AG_SAVE: u64 = UiTag::from_str("ui_designer.ag.save").raw();
/// Tag opening a `.aeuiaction` graph via OS open dialog.
pub const UI_DESIGNER_TAG_AG_OPEN: u64 = UiTag::from_str("ui_designer.ag.open").raw();
pub const UI_DESIGNER_TAG_AG_RULE_BASE: UiTag = UiTag::from_str("ui_designer.ag.rule");
/// Deterministic semantic tag for action rule row `idx`.
#[inline]
#[must_use]
pub const fn make_ag_rule_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_AG_RULE_BASE.indexed(idx as u64).raw()
}

// --- editors/sm_canvas.rs ---
pub const UI_DESIGNER_TAG_SM_VP: u64 = UiTag::from_str("ui_designer.sm.vp").raw();
pub const UI_DESIGNER_TAG_SM_BOARD: u64 = UiTag::from_str("ui_designer.sm.board").raw();
pub const UI_DESIGNER_TAG_SM_NODE_BASE: UiTag = UiTag::from_str("ui_designer.sm.node");
/// Deterministic semantic tag for visual state node `idx`.
#[inline]
#[must_use]
pub const fn make_sm_node_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_SM_NODE_BASE.indexed(idx as u64).raw()
}

// --- editors/sm_inspector.rs ---
/// Tag cycling the selected State Machine transition's easing curve preset.
pub const UI_DESIGNER_TAG_SM_TR_EASING: u64 = UiTag::from_str("ui_designer.sm.tr_easing").raw();
/// Tag stepping the selected State Machine transition selection to the next edge.
pub const UI_DESIGNER_TAG_SM_TR_NEXT: u64 = UiTag::from_str("ui_designer.sm.tr_next").raw();

// --- editors/style_locale_section.rs ---
/// Tag for the `.aeuitheme` token key input field.
pub const UI_DESIGNER_TAG_TOKEN_KEY_INPUT: u64 =
    UiTag::from_str("ui_designer.theme.token_key").raw();
/// Tag for the `.aeuitheme` token literal value input field.
pub const UI_DESIGNER_TAG_TOKEN_VAL_INPUT: u64 =
    UiTag::from_str("ui_designer.theme.token_val").raw();
/// Tag applying the token key/value draft via `ThemeLocEditorState::set_token`.
pub const UI_DESIGNER_TAG_TOKEN_SET: u64 = UiTag::from_str("ui_designer.theme.token_set").raw();
/// Tag for the `.aeuistyle` selector input field.
pub const UI_DESIGNER_TAG_STYLE_SEL_INPUT: u64 =
    UiTag::from_str("ui_designer.style.selector").raw();
/// Tag for the `.aeuistyle` declaration literal value input field.
pub const UI_DESIGNER_TAG_STYLE_VAL_INPUT: u64 = UiTag::from_str("ui_designer.style.value").raw();
/// Tag cycling the property lane edited by `.aeuistyle` rule controls.
pub const UI_DESIGNER_TAG_STYLE_PROP_CYCLE: u64 =
    UiTag::from_str("ui_designer.style.prop_cycle").raw();
/// Tag appending a validated `.aeuistyle` rule from draft fields.
pub const UI_DESIGNER_TAG_STYLE_ADD_RULE: u64 = UiTag::from_str("ui_designer.style.add_rule").raw();
/// Tag updating the selected `.aeuistyle` rule selector/declaration.
pub const UI_DESIGNER_TAG_STYLE_UPDATE_RULE: u64 =
    UiTag::from_str("ui_designer.style.update_rule").raw();
/// Tag deleting the selected `.aeuistyle` rule.
pub const UI_DESIGNER_TAG_STYLE_DEL_RULE: u64 = UiTag::from_str("ui_designer.style.del_rule").raw();
/// Tag for the scrollable full `.aeuiloc` entries viewport.
pub const UI_DESIGNER_TAG_LOC_SCROLL: u64 = UiTag::from_str("ui_designer.loc.scroll").raw();
pub const UI_DESIGNER_TAG_STYLE_RULE_BASE: UiTag = UiTag::from_str("ui_designer.style.rule");
pub const UI_DESIGNER_TAG_LOC_DEL_BASE: UiTag = UiTag::from_str("ui_designer.loc.del");
/// Deterministic semantic tag selecting `.aeuistyle` rule `idx`.
#[inline]
#[must_use]
pub const fn make_style_rule_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_STYLE_RULE_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag deleting localization row `idx`.
#[inline]
#[must_use]
pub const fn make_loc_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_LOC_DEL_BASE.indexed(idx as u64).raw()
}

// --- panes/audit.rs ---
/// Tag for the toolbar button toggling the Audit & Responsive Preview pane.
pub const UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.audit").raw();
/// Tag for the Audit & Responsive Preview side pane root container.
pub const UI_DESIGNER_TAG_AUDIT_PANEL: u64 = UiTag::from_str("ui_designer.audit.panel").raw();
/// Tag for the responsive breakpoint selector pill.
pub const UI_DESIGNER_TAG_BREAKPOINT_BTN: u64 =
    UiTag::from_str("ui_designer.audit.breakpoint").raw();
/// Tag for clearing the breakpoint override back to the toolbar aspect ratio.
pub const UI_DESIGNER_TAG_BREAKPOINT_AUTO_BTN: u64 =
    UiTag::from_str("ui_designer.audit.breakpoint_auto").raw();
/// Tag for the SafeArea guide overlay toggle button.
pub const UI_DESIGNER_TAG_SAFE_AREA_BTN: u64 = UiTag::from_str("ui_designer.audit.safe_area").raw();
/// Tag for the Mock ViewModel preview toggle button.
pub const UI_DESIGNER_TAG_MOCK_VM_BTN: u64 = UiTag::from_str("ui_designer.audit.mock_vm").raw();
/// Tag for the scrollable WCAG diagnostic list container.
pub const UI_DESIGNER_TAG_AUDIT_SCROLL: u64 = UiTag::from_str("ui_designer.audit.scroll").raw();
pub const UI_DESIGNER_TAG_BP_ITEM_BASE: UiTag = UiTag::from_str("ui_designer.audit.bp_item");
pub const UI_DESIGNER_TAG_ISSUE_ROW_BASE: UiTag = UiTag::from_str("ui_designer.audit.issue");
/// Constructs the deterministic semantic tag for a clickable WCAG issue row.
#[inline]
#[must_use]
pub const fn make_audit_issue_tag(entity: ae_ecs::Entity, kind: UiA11yIssueKind) -> u64 {
    UI_DESIGNER_TAG_ISSUE_ROW_BASE
        .indexed(entity.to_bits().get().wrapping_mul(8) + (kind as u64))
        .raw()
}

// --- panes/audit_mock_tpl.rs ---
/// Tag for the Mock ViewModel key text input field.
pub const UI_DESIGNER_TAG_MOCK_KEY_INPUT: u64 = UiTag::from_str("ui_designer.mock.key_input").raw();
/// Tag for the Mock ViewModel value text input field.
pub const UI_DESIGNER_TAG_MOCK_VAL_INPUT: u64 = UiTag::from_str("ui_designer.mock.val_input").raw();
/// Tag for inserting or updating a Mock ViewModel key/value entry.
pub const UI_DESIGNER_TAG_MOCK_SET_BTN: u64 = UiTag::from_str("ui_designer.mock.set").raw();
/// Tag for the template override property name text input field.
pub const UI_DESIGNER_TAG_OV_PROP_INPUT: u64 = UiTag::from_str("ui_designer.ov.prop_input").raw();
/// Tag for the template override property value text input field.
pub const UI_DESIGNER_TAG_OV_VAL_INPUT: u64 = UiTag::from_str("ui_designer.ov.val_input").raw();
/// Tag applying and preserving a template instance override with Undo/Redo.
pub const UI_DESIGNER_TAG_OV_APPLY_BTN: u64 = UiTag::from_str("ui_designer.ov.apply").raw();
pub const UI_DESIGNER_TAG_MOCK_EDIT_BASE: UiTag = UiTag::from_str("ui_designer.mock.edit");
pub const UI_DESIGNER_TAG_MOCK_DEL_BASE: UiTag = UiTag::from_str("ui_designer.mock.del");
/// Deterministic semantic tag loading mock entry `idx` into edit draft fields.
#[inline]
#[must_use]
pub const fn make_mock_edit_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_MOCK_EDIT_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag deleting mock entry `idx`.
#[inline]
#[must_use]
pub const fn make_mock_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_MOCK_DEL_BASE.indexed(idx as u64).raw()
}

// --- panes/diff_preview.rs ---
/// Tag for the toolbar button toggling the Visual Diff Preview pane.
pub const UI_DESIGNER_TAG_DIFF_TOGGLE_BTN: u64 = UiTag::from_str("ui_designer.toolbar.diff").raw();
/// Tag for the Visual Diff Preview side pane root container.
pub const UI_DESIGNER_TAG_DIFF_PANEL: u64 = UiTag::from_str("ui_designer.diff.panel").raw();
/// Tag for clearing the active diff preview snapshot.
pub const UI_DESIGNER_TAG_DIFF_CLEAR_BTN: u64 = UiTag::from_str("ui_designer.diff.clear").raw();
/// Tag for opening a text UI asset file picker to compute its live `HEAD` git diff.
pub const UI_DESIGNER_TAG_DIFF_OPEN_BTN: u64 = UiTag::from_str("ui_designer.diff.open").raw();
/// Tag for the scrollable diff lines area.
pub const UI_DESIGNER_TAG_DIFF_SCROLL: u64 = UiTag::from_str("ui_designer.diff.scroll").raw();

// --- panes/live_debug.rs ---
/// Tag for the toolbar button toggling the Live UI Debugger pane.
pub const UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.debug").raw();
/// Tag for the Live UI Debugger side pane root container.
pub const UI_DESIGNER_TAG_DEBUG_PANEL: u64 = UiTag::from_str("ui_designer.debug.panel").raw();
/// Tag for toggling visual `rect` vs padded `hit_test_rect` overlays on the canvas.
pub const UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN: u64 =
    UiTag::from_str("ui_designer.debug.hit_overlay").raw();
/// Tag for clearing accumulated frame trace samples.
pub const UI_DESIGNER_TAG_DEBUG_CLEAR_BTN: u64 = UiTag::from_str("ui_designer.debug.clear").raw();
/// Tag for the scrollable diagnostics container inside the Live UI Debugger pane.
pub const UI_DESIGNER_TAG_DEBUG_SCROLL: u64 = UiTag::from_str("ui_designer.debug.scroll").raw();
pub const UI_DESIGNER_TAG_DEBUG_COST_ROW_BASE: UiTag =
    UiTag::from_str("ui_designer.debug.cost_row");
/// Constructs a deterministic semantic tag for a clickable CPU cost row.
#[inline]
#[must_use]
pub const fn make_debug_cost_row_tag(entity_bits: u64) -> u64 {
    UI_DESIGNER_TAG_DEBUG_COST_ROW_BASE
        .indexed(entity_bits)
        .raw()
}

// --- panes/prototype/usage_section.rs ---
/// Tag triggering a cross-asset UI reference and orphan usage scan.
pub const UI_DESIGNER_TAG_PROTO_SCAN_USAGE: u64 =
    UiTag::from_str("ui_designer.proto.scan_usage").raw();
/// Tag selecting the `All` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_ALL: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.all").raw();
/// Tag selecting the `Refs` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_EDGES: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.edges").raw();
/// Tag selecting the `Orphans` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.orphans").raw();
/// Tag stepping the usage scanner list to the previous page.
pub const UI_DESIGNER_TAG_USAGE_PAGE_PREV: u64 =
    UiTag::from_str("ui_designer.proto.usage_page.prev").raw();
/// Tag stepping the usage scanner list to the next page.
pub const UI_DESIGNER_TAG_USAGE_PAGE_NEXT: u64 =
    UiTag::from_str("ui_designer.proto.usage_page.next").raw();
pub const UI_DESIGNER_TAG_IMPORT_BASE: UiTag = UiTag::from_str("ui_designer.import");
pub const UI_DESIGNER_TAG_USAGE_EDGE_BASE: UiTag = UiTag::from_str("ui_designer.proto.usage_edge");
pub const UI_DESIGNER_TAG_USAGE_ORPHAN_BASE: UiTag =
    UiTag::from_str("ui_designer.proto.usage_orphan");
/// Deterministic semantic tag for an external UI importer button (`idx` in `0..5`).
#[inline]
#[must_use]
pub const fn make_ui_import_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_IMPORT_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag for a clickable dependency edge row.
#[inline]
#[must_use]
pub const fn make_usage_edge_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_USAGE_EDGE_BASE.indexed(idx as u64).raw()
}
/// Deterministic semantic tag for a clickable orphan document row.
#[inline]
#[must_use]
pub const fn make_usage_orphan_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_USAGE_ORPHAN_BASE.indexed(idx as u64).raw()
}

// --- panes/prototype/view.rs ---
/// Tag for the toolbar button toggling the Template Catalog & Flow Prototype pane.
pub const UI_DESIGNER_TAG_PROTO_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.proto").raw();
/// Tag for the Prototype & Variant Catalog side pane root container.
pub const UI_DESIGNER_TAG_PROTO_PANEL: u64 = UiTag::from_str("ui_designer.proto.panel").raw();
/// Tag for starting or stopping live clickable Screen Flow preview mode.
pub const UI_DESIGNER_TAG_PROTO_RUN_BTN: u64 = UiTag::from_str("ui_designer.proto.run").raw();
/// Tag for triggering `Back` / `Pop` inside the live prototype stack.
pub const UI_DESIGNER_TAG_PROTO_BACK_BTN: u64 = UiTag::from_str("ui_designer.proto.back").raw();
/// Tag for resetting the prototype stack back to `initial_screen`.
pub const UI_DESIGNER_TAG_PROTO_RESET_BTN: u64 = UiTag::from_str("ui_designer.proto.reset").raw();
/// Tag for the scrollable content area inside the Prototype pane.
pub const UI_DESIGNER_TAG_PROTO_SCROLL: u64 = UiTag::from_str("ui_designer.proto.scroll").raw();
/// Tag opening a `.aeuiflow` asset from disk.
pub const UI_DESIGNER_TAG_PROTO_FLOW_LOAD: u64 =
    UiTag::from_str("ui_designer.proto.flow_load").raw();
/// Tag saving the active `.aeuiflow` asset to disk.
pub const UI_DESIGNER_TAG_PROTO_FLOW_SAVE: u64 =
    UiTag::from_str("ui_designer.proto.flow_save").raw();
/// Tag opening a `.aeuitemplate` asset from disk.
pub const UI_DESIGNER_TAG_PROTO_TPL_LOAD: u64 = UiTag::from_str("ui_designer.proto.tpl_load").raw();
/// Tag saving the active `.aeuitemplate` asset to disk.
pub const UI_DESIGNER_TAG_PROTO_TPL_SAVE: u64 = UiTag::from_str("ui_designer.proto.tpl_save").raw();
/// Tag evaluating matching `.aeuiaction` Click rules inside the live prototype runner.
pub const UI_DESIGNER_TAG_PROTO_FIRE_ACTIONS: u64 =
    UiTag::from_str("ui_designer.proto.fire_actions").raw();
/// Tag for the `ExposedProp::Asset` GUID text input.
pub const UI_DESIGNER_TAG_PROTO_ASSET_INPUT: u64 =
    UiTag::from_str("ui_designer.proto.asset_input").raw();
/// Tag applying the `ExposedProp::Asset` GUID draft onto the active template entry.
pub const UI_DESIGNER_TAG_PROTO_ASSET_SET: u64 =
    UiTag::from_str("ui_designer.proto.asset_set").raw();
/// Tag for the `ExposedProp::Slot` entity GUID text input.
pub const UI_DESIGNER_TAG_PROTO_SLOT_INPUT: u64 =
    UiTag::from_str("ui_designer.proto.slot_input").raw();
/// Tag applying the `ExposedProp::Slot` entity GUID draft.
pub const UI_DESIGNER_TAG_PROTO_SLOT_SET: u64 = UiTag::from_str("ui_designer.proto.slot_set").raw();
/// Tag clearing the `ExposedProp::Slot` entity binding.
pub const UI_DESIGNER_TAG_PROTO_SLOT_CLR: u64 = UiTag::from_str("ui_designer.proto.slot_clr").raw();
pub const UI_DESIGNER_TAG_PROTO_ROUTE_BASE: UiTag = UiTag::from_str("ui_designer.proto.route");
pub const UI_DESIGNER_TAG_PROTO_FLOW_CAT_BASE: UiTag =
    UiTag::from_str("ui_designer.proto.flow_cat");
pub const UI_DESIGNER_TAG_PROTO_VARIANT_BASE: UiTag = UiTag::from_str("ui_designer.proto.variant");
/// Constructs a deterministic tag for selecting a cataloged `.aeuiflow` entry.
#[inline]
#[must_use]
pub const fn make_proto_flow_catalog_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_PROTO_FLOW_CAT_BASE
        .indexed(idx as u64)
        .raw()
}
/// Constructs a deterministic tag for a clickable `.aeuiflow` route button.
#[inline]
#[must_use]
pub const fn make_proto_route_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_PROTO_ROUTE_BASE.indexed(idx as u64).raw()
}
/// Constructs a deterministic tag for a clickable `(axis, option)` variant button.
#[inline]
#[must_use]
pub const fn make_proto_variant_tag(axis_idx: usize, opt_idx: usize) -> u64 {
    UI_DESIGNER_TAG_PROTO_VARIANT_BASE
        .indexed((axis_idx as u64) * 64 + (opt_idx as u64))
        .raw()
}

// --- types.rs ---
/// Tag for the UI Designer root panel container.
pub const UI_DESIGNER_TAG_PANEL_ROOT: u64 = UiTag::from_str("ui_designer.panel_root").raw();
/// Tag for the letterbox outer pan/zoom viewport container.
pub const UI_DESIGNER_TAG_LETTERBOX: u64 = UiTag::from_str("ui_designer.letterbox").raw();
/// Tag for the scaled virtual canvas board.
pub const UI_DESIGNER_TAG_CANVAS_BOARD: u64 = UiTag::from_str("ui_designer.canvas_board").raw();
/// Tag for the 34px top toolbar container.
pub const UI_DESIGNER_TAG_TOOLBAR: u64 = UiTag::from_str("ui_designer.toolbar").raw();
/// Tag for Aspect Ratio dropdown trigger button.
pub const UI_DESIGNER_TAG_ASPECT_BTN: u64 = UiTag::from_str("ui_designer.toolbar.aspect").raw();
/// Tag for Zoom Out button.
pub const UI_DESIGNER_TAG_ZOOM_OUT: u64 = UiTag::from_str("ui_designer.toolbar.zoom_out").raw();
/// Tag for Zoom Reset button.
pub const UI_DESIGNER_TAG_ZOOM_RESET: u64 = UiTag::from_str("ui_designer.toolbar.zoom_reset").raw();
/// Tag for Zoom In button.
pub const UI_DESIGNER_TAG_ZOOM_IN: u64 = UiTag::from_str("ui_designer.toolbar.zoom_in").raw();
/// Tag for Grid Snap cycle button.
pub const UI_DESIGNER_TAG_SNAP_BTN: u64 = UiTag::from_str("ui_designer.toolbar.snap").raw();
/// Tag for Anchor Guide lines toggle button.
pub const UI_DESIGNER_TAG_ANCHORS_BTN: u64 = UiTag::from_str("ui_designer.toolbar.anchors").raw();
/// Tag for visual Grid toggle button.
pub const UI_DESIGNER_TAG_GRID_BTN: u64 = UiTag::from_str("ui_designer.toolbar.grid").raw();
/// Tag for Smart Snap toggle button.
pub const UI_DESIGNER_TAG_SMART_SNAP_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.smart_snap").raw();
/// Tag for Canvas Rulers toggle button.
pub const UI_DESIGNER_TAG_RULERS_BTN: u64 = UiTag::from_str("ui_designer.toolbar.rulers").raw();
/// Tag for Overdraw Heatmap overlay toggle button.
pub const UI_DESIGNER_TAG_HEATMAP_BTN: u64 = UiTag::from_str("ui_designer.toolbar.heatmap").raw();
/// Tag for Add Element palette button.
pub const UI_DESIGNER_TAG_ADD_ELEMENT_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.add_element").raw();
/// Tag for Push to live device (`AETP`) toolbar button.
pub const UI_DESIGNER_TAG_PUSH_DEVICE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.push_device").raw();
/// Tag for Outliner pane visibility toggle button.
pub const UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.outliner").raw();
/// Tag for the UI Outliner root side panel container.
pub const UI_DESIGNER_TAG_OUTLINER_PANEL: u64 = UiTag::from_str("ui_designer.outliner.panel").raw();
/// Tag for the UI Outliner search input box.
pub const UI_DESIGNER_TAG_OUTLINER_SEARCH: u64 =
    UiTag::from_str("ui_designer.outliner.search").raw();
/// Tag for the UI Outliner search clear button.
pub const UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR: u64 =
    UiTag::from_str("ui_designer.outliner.search_clear").raw();
/// Tag for the UI Outliner scrollable rows area.
pub const UI_DESIGNER_TAG_OUTLINER_SCROLL: u64 =
    UiTag::from_str("ui_designer.outliner.scroll").raw();
pub const UI_DESIGNER_TAG_ASPECT_ITEM_BASE: UiTag = UiTag::from_str("ui_designer.aspect_item");
pub const UI_DESIGNER_TAG_ADD_ITEM_BASE: UiTag = UiTag::from_str("ui_designer.add_item");
pub const UI_DESIGNER_TAG_ELEMENT_BASE: UiTag = UiTag::from_str("ui_designer.elem");
pub const UI_DESIGNER_TAG_OUTLINER_ROW_BASE: UiTag = UiTag::from_str("ui_designer.outliner.row");
pub const UI_DESIGNER_TAG_OUTLINER_EYE_BASE: UiTag = UiTag::from_str("ui_designer.outliner.eye");
pub const UI_DESIGNER_TAG_OUTLINER_LOCK_BASE: UiTag = UiTag::from_str("ui_designer.outliner.lock");
/// Constructs a semantic tag for an aspect ratio preset item.
#[inline]
#[must_use]
pub const fn make_aspect_item_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_ASPECT_ITEM_BASE.indexed(idx as u64).raw()
}
/// Constructs a semantic tag for an add-element palette item.
#[inline]
#[must_use]
pub const fn make_add_item_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_ADD_ITEM_BASE.indexed(idx as u64).raw()
}
/// Encodes an ECS entity handle into a stable 64-bit semantic element tag.
#[inline]
#[must_use]
pub const fn encode_element_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_ELEMENT_BASE
        .indexed(entity.to_bits().get())
        .raw()
}
/// Encodes an ECS entity handle into its UI Outliner row tag.
#[inline]
#[must_use]
pub const fn make_outliner_row_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_ROW_BASE
        .indexed(entity.to_bits().get())
        .raw()
}
/// Encodes an ECS entity handle into its UI Outliner visibility toggle tag.
#[inline]
#[must_use]
pub const fn make_outliner_eye_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_EYE_BASE
        .indexed(entity.to_bits().get())
        .raw()
}
/// Encodes an ECS entity handle into its UI Outliner lock toggle tag.
#[inline]
#[must_use]
pub const fn make_outliner_lock_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_LOCK_BASE
        .indexed(entity.to_bits().get())
        .raw()
}

// --- nine_slice_editor.rs ---
/// Tag for the 9-slice border editor side panel container.
pub const NINE_SLICE_TAG_PANEL: u64 = UiTag::from_str("ui_designer.nine_slice.panel").raw();
/// Tag for the 9-slice preview letterbox pan/zoom viewport.
pub const NINE_SLICE_TAG_LETTERBOX: u64 = UiTag::from_str("ui_designer.nine_slice.letterbox").raw();
/// Tag for the scaled 9-slice preview texture board.
pub const NINE_SLICE_TAG_BOARD: u64 = UiTag::from_str("ui_designer.nine_slice.board").raw();
/// Base tag for draggable 9-slice border edge handles.
pub const NINE_SLICE_TAG_EDGE_BASE: UiTag = UiTag::from_str("ui_designer.nine_slice.edge");
/// Tag for resetting all 9-slice border insets to zero.
pub const NINE_SLICE_TAG_RESET: u64 = UiTag::from_str("ui_designer.nine_slice.reset").raw();

/// Stable semantic tag identifying one of the four draggable 9-slice border handles.
#[inline]
#[must_use]
pub const fn make_nine_slice_edge_tag(edge: NineSliceEdge) -> u64 {
    NINE_SLICE_TAG_EDGE_BASE.indexed(edge as u64).raw()
}

// --- Designer authoring controls ---
/// Tag for the `.aeuianim` `WidgetProperty` widget type text input.
pub const UI_DESIGNER_TAG_ANIM_WIDGET_TYPE: u64 =
    UiTag::from_str("ui_designer.anim.widget_type").raw();
/// Tag for the `.aeuianim` `WidgetProperty` property name text input.
pub const UI_DESIGNER_TAG_ANIM_WIDGET_PROP: u64 =
    UiTag::from_str("ui_designer.anim.widget_prop").raw();
/// Tag for the `.aeuianim` event marker name text input.
pub const UI_DESIGNER_TAG_ANIM_EVT_NAME: u64 = UiTag::from_str("ui_designer.anim.evt_name").raw();
/// Tag for the `.aeuianim` event marker payload text input.
pub const UI_DESIGNER_TAG_ANIM_EVT_PAYLOAD: u64 =
    UiTag::from_str("ui_designer.anim.evt_payload").raw();
/// Tag adding a `UiAnimEventMarker` at the current scrub time.
pub const UI_DESIGNER_TAG_ANIM_EVT_ADD: u64 = UiTag::from_str("ui_designer.anim.evt_add").raw();
/// Tag updating the selected `UiAnimEventMarker`.
pub const UI_DESIGNER_TAG_ANIM_EVT_SET: u64 = UiTag::from_str("ui_designer.anim.evt_set").raw();
/// Tag removing the selected `UiAnimEventMarker`.
pub const UI_DESIGNER_TAG_ANIM_EVT_DEL: u64 = UiTag::from_str("ui_designer.anim.evt_del").raw();
/// Base tag for clickable `UiAnimEventMarker` timeline pills.
pub const UI_DESIGNER_TAG_ANIM_EVT_BASE: UiTag = UiTag::from_str("ui_designer.anim.evt_pill");
/// Tag cycling the State Machine `+ Edge` source state (`Any` or node index).
pub const UI_DESIGNER_TAG_SM_EDGE_FROM: u64 = UiTag::from_str("ui_designer.sm.edge_from").raw();
/// Tag for the `SetViewModelProp` dotted `property_path` text input.
pub const UI_DESIGNER_TAG_AG_PROP_PATH: u64 = UiTag::from_str("ui_designer.ag.prop_path").raw();
/// Tag applying the `SetViewModelProp` dotted `property_path` draft.
pub const UI_DESIGNER_TAG_AG_PROP_PATH_SET: u64 =
    UiTag::from_str("ui_designer.ag.prop_path_set").raw();
/// Tag for the `SetViewModelProp` typed literal value text input.
pub const UI_DESIGNER_TAG_AG_VM_VALUE: u64 = UiTag::from_str("ui_designer.ag.vm_value").raw();
/// Tag applying the `SetViewModelProp` typed literal value draft.
pub const UI_DESIGNER_TAG_AG_VM_VALUE_SET: u64 =
    UiTag::from_str("ui_designer.ag.vm_value_set").raw();
/// Base tag for deleting an individual `.aeuistyle` rule declaration.
pub const UI_DESIGNER_TAG_STYLE_DECL_DEL_BASE: UiTag =
    UiTag::from_str("ui_designer.style.decl_del");
/// Tag for the `LocaleAssetOverrideTable` BCP-47 locale tag input.
pub const UI_DESIGNER_TAG_LOC_OV_LOCALE: u64 = UiTag::from_str("ui_designer.loc_ov.locale").raw();
/// Tag for the `LocaleAssetOverrideTable` base `AssetGuid` input.
pub const UI_DESIGNER_TAG_LOC_OV_BASE: u64 = UiTag::from_str("ui_designer.loc_ov.base").raw();
/// Tag for the `LocaleAssetOverrideTable` override `AssetGuid` input.
pub const UI_DESIGNER_TAG_LOC_OV_TARGET: u64 = UiTag::from_str("ui_designer.loc_ov.target").raw();
/// Tag adding or updating a `LocaleAssetOverrideTable` entry.
pub const UI_DESIGNER_TAG_LOC_OV_SET: u64 = UiTag::from_str("ui_designer.loc_ov.set").raw();
/// Base tag for deleting a `LocaleAssetOverrideTable` entry row.
pub const UI_DESIGNER_TAG_LOC_OV_DEL_BASE: UiTag = UiTag::from_str("ui_designer.loc_ov.del");

// --- layout_actions.rs & tokens scroll ---
/// Tag for the Tokens/Style/Locale tab scroll container.
pub const UI_DESIGNER_TAG_TOKENS_SCROLL: u64 = UiTag::from_str("ui_designer.tokens.scroll").raw();
/// Tag converting anchors to corner offsets without moving bounds.
pub const UI_DESIGNER_TAG_ANCHORS_TO_CORNERS: u64 =
    UiTag::from_str("ui_designer.layout.anchors_to_corners").raw();
/// Tag converting corner offsets to normalized anchors without moving bounds.
pub const UI_DESIGNER_TAG_CORNERS_TO_ANCHORS: u64 =
    UiTag::from_str("ui_designer.layout.corners_to_anchors").raw();
/// Tag setting pivot to top-left while preserving visual rect.
pub const UI_DESIGNER_TAG_PIVOT_TL: u64 = UiTag::from_str("ui_designer.pivot.tl").raw();
/// Tag setting pivot to center while preserving visual rect.
pub const UI_DESIGNER_TAG_PIVOT_CENTER: u64 = UiTag::from_str("ui_designer.pivot.center").raw();
/// Tag setting pivot to bottom-right while preserving visual rect.
pub const UI_DESIGNER_TAG_PIVOT_BR: u64 = UiTag::from_str("ui_designer.pivot.br").raw();
/// Tag aligning selected elements to the left edge.
pub const UI_DESIGNER_TAG_ALIGN_LEFT: u64 = UiTag::from_str("ui_designer.align.left").raw();
/// Tag aligning selected elements to horizontal center.
pub const UI_DESIGNER_TAG_ALIGN_CENTER_H: u64 = UiTag::from_str("ui_designer.align.center_h").raw();
/// Tag aligning selected elements to the right edge.
pub const UI_DESIGNER_TAG_ALIGN_RIGHT: u64 = UiTag::from_str("ui_designer.align.right").raw();
/// Tag aligning selected elements to the top edge.
pub const UI_DESIGNER_TAG_ALIGN_TOP: u64 = UiTag::from_str("ui_designer.align.top").raw();
/// Tag aligning selected elements to vertical center.
pub const UI_DESIGNER_TAG_ALIGN_CENTER_V: u64 = UiTag::from_str("ui_designer.align.center_v").raw();
/// Tag aligning selected elements to the bottom edge.
pub const UI_DESIGNER_TAG_ALIGN_BOTTOM: u64 = UiTag::from_str("ui_designer.align.bottom").raw();
/// Tag distributing selected elements horizontally.
pub const UI_DESIGNER_TAG_DIST_HORIZONTAL: u64 =
    UiTag::from_str("ui_designer.dist.horizontal").raw();
/// Tag distributing selected elements vertically.
pub const UI_DESIGNER_TAG_DIST_VERTICAL: u64 = UiTag::from_str("ui_designer.dist.vertical").raw();
/// Tag for the State Machine right-hand inspector scroll area.
pub const UI_DESIGNER_TAG_SM_INSPECTOR_SCROLL: u64 =
    UiTag::from_str("ui_designer.sm.inspector_scroll").raw();

/// Deterministic tag selecting timeline event marker pill `idx`.
#[inline]
#[must_use]
pub const fn make_anim_evt_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_ANIM_EVT_BASE.indexed(idx as u64).raw()
}

/// Deterministic tag deleting `.aeuistyle` declaration row `idx` within the selected rule.
#[inline]
#[must_use]
pub const fn make_style_decl_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_STYLE_DECL_DEL_BASE
        .indexed(idx as u64)
        .raw()
}

/// Deterministic tag deleting `LocaleAssetOverrideTable` entry row `idx`.
#[inline]
#[must_use]
pub const fn make_loc_ov_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_LOC_OV_DEL_BASE.indexed(idx as u64).raw()
}

/// Tag removing the currently selected animation track.
pub const UI_DESIGNER_TAG_ANIM_DEL_TRACK: u64 = UiTag::from_str("ui_designer.anim.del_track").raw();
/// Tag decreasing the active animation clip duration by `0.5s`.
pub const UI_DESIGNER_TAG_ANIM_DUR_MINUS: u64 = UiTag::from_str("ui_designer.anim.dur_minus").raw();
/// Tag increasing the active animation clip duration by `0.5s`.
pub const UI_DESIGNER_TAG_ANIM_DUR_PLUS: u64 = UiTag::from_str("ui_designer.anim.dur_plus").raw();
/// Base indexed tag toggling `enabled` on binding row `idx`.
pub const UI_DESIGNER_TAG_BIND_TOGGLE_BASE: UiTag = UiTag::from_str("ui_designer.bind.toggle");
/// Base indexed tag loading style declaration row `idx` into drafts for editing.
pub const UI_DESIGNER_TAG_STYLE_DECL_EDIT_BASE: UiTag =
    UiTag::from_str("ui_designer.style.decl_edit");
/// Tag for the scrollable Mock ViewModel entry list inside the Audit pane.
pub const UI_DESIGNER_TAG_MOCK_SCROLL: u64 = UiTag::from_str("ui_designer.mock.scroll").raw();

/// Deterministic tag toggling `enabled` on binding row `idx`.
#[inline]
#[must_use]
pub const fn make_bind_toggle_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_BIND_TOGGLE_BASE.indexed(idx as u64).raw()
}

/// Deterministic tag loading `.aeuistyle` declaration row `idx` for editing.
#[inline]
#[must_use]
pub const fn make_style_decl_edit_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_STYLE_DECL_EDIT_BASE
        .indexed(idx as u64)
        .raw()
}

/// Tag undoing the latest outliner lock toggle.
pub const UI_DESIGNER_TAG_LOCK_UNDO: u64 = UiTag::from_str("ui_designer.outliner.lock_undo").raw();
/// Tag redoing the latest outliner lock toggle.
pub const UI_DESIGNER_TAG_LOCK_REDO: u64 = UiTag::from_str("ui_designer.outliner.lock_redo").raw();
/// Tag undoing the latest animation clip edit.
pub const UI_DESIGNER_TAG_ANIM_UNDO: u64 = UiTag::from_str("ui_designer.anim.undo").raw();
/// Tag redoing the latest animation clip edit.
pub const UI_DESIGNER_TAG_ANIM_REDO: u64 = UiTag::from_str("ui_designer.anim.redo").raw();
/// Tag undoing the latest state machine / action graph edit.
pub const UI_DESIGNER_TAG_LOGIC_UNDO: u64 = UiTag::from_str("ui_designer.logic.undo").raw();
/// Tag redoing the latest state machine / action graph edit.
pub const UI_DESIGNER_TAG_LOGIC_REDO: u64 = UiTag::from_str("ui_designer.logic.redo").raw();
/// Tag undoing the latest data binding / theme / locale edit.
pub const UI_DESIGNER_TAG_DATA_UNDO: u64 = UiTag::from_str("ui_designer.data.undo").raw();
/// Tag redoing the latest data binding / theme / locale edit.
pub const UI_DESIGNER_TAG_DATA_REDO: u64 = UiTag::from_str("ui_designer.data.redo").raw();
/// Tag for the draggable splitter resizing the UI Outliner pane.
pub const UI_DESIGNER_TAG_SPLIT_OUTLINER: u64 = UiTag::from_str("ui_designer.split.outliner").raw();
/// Tag for the draggable splitter resizing the Responsive/WCAG Audit pane.
pub const UI_DESIGNER_TAG_SPLIT_AUDIT: u64 = UiTag::from_str("ui_designer.split.audit").raw();
/// Tag for the draggable splitter resizing the Prototype/Template pane.
pub const UI_DESIGNER_TAG_SPLIT_PROTO: u64 = UiTag::from_str("ui_designer.split.proto").raw();
/// Tag for the draggable splitter resizing the Visual Git Diff pane.
pub const UI_DESIGNER_TAG_SPLIT_DIFF: u64 = UiTag::from_str("ui_designer.split.diff").raw();
/// Tag for the draggable splitter resizing the Live UI Debugger pane.
pub const UI_DESIGNER_TAG_SPLIT_DEBUG: u64 = UiTag::from_str("ui_designer.split.debug").raw();
/// Tag for the draggable splitter resizing the bottom `.aeuianim` timeline drawer.
pub const UI_DESIGNER_TAG_SPLIT_ANIM: u64 = UiTag::from_str("ui_designer.split.anim").raw();
/// Tag for the draggable splitter resizing the bottom Logic / State Machine drawer.
pub const UI_DESIGNER_TAG_SPLIT_LOGIC: u64 = UiTag::from_str("ui_designer.split.logic").raw();
