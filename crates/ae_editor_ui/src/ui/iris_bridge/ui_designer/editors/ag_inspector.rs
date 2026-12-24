// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Selected `.aeuiaction` rule action list with per-action removal and parameter editing.

use super::super::panes::audit::label_text;
use super::super::types::UiDesignerDraftInputs;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    UiActionGraphEditorState, UiNoCodeAction, action_param_summary, action_primary_text,
    action_summary,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

const AG_INSPECTOR_WIDTH: f32 = 280.0;
const UI_DESIGNER_TAG_AG_ACTION_BASE: UiTag = UiTag::from_str("ui_designer.ag.action");
const UI_DESIGNER_TAG_AG_ACTION_DEL_BASE: UiTag = UiTag::from_str("ui_designer.ag.action_del");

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

#[must_use]
fn inspector_style() -> Style {
    Style::new()
        .width(AG_INSPECTOR_WIDTH)
        .flex_shrink(0.0)
        .flex_col()
        .gap(4.0)
        .padding_insets(Insets::new(4.0, 8.0, 4.0, 8.0))
        .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.75))
}

fn emit_action_row(
    col: &mut UiScope<'_>,
    rule_idx: usize,
    action_idx: usize,
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            ToolbarButton::from_args(format_args!(
                "{}: {}",
                action_summary(&editor.asset.rules[rule_idx].actions[action_idx]),
                action_param_summary(&editor.asset.rules[rule_idx].actions[action_idx]),
            ))
            .active(editor.selected_action_idx == Some(action_idx))
            .tag(make_ag_action_tag(action_idx)),
        )
        .on_click(|| {
            editor.selected_action_idx = Some(action_idx);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::new("×")
                .tag(make_ag_action_del_tag(action_idx))
                .tooltip("Remove this action from the selected rule"),
        )
        .on_click(|| {
            editor.remove_action_from_rule(rule_idx, action_idx);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn scalar_spec(
    action: &UiNoCodeAction,
) -> Option<(&'static str, f32, std::ops::RangeInclusive<f32>, f32)> {
    match action {
        UiNoCodeAction::PlayUiAnim { speed, .. } => Some(("Speed", *speed, 0.05..=8.0, 0.05)),
        UiNoCodeAction::PlayAudio { volume, .. } => Some(("Volume", *volume, 0.0..=2.0, 0.05)),
        UiNoCodeAction::SetFocus { player_index, .. } => {
            Some(("Player", f32::from(*player_index), 0.0..=3.0, 1.0))
        }
        UiNoCodeAction::PushScreen { .. }
        | UiNoCodeAction::PopScreen { .. }
        | UiNoCodeAction::SetViewModelProp { .. }
        | UiNoCodeAction::ToggleVisible { .. } => None,
    }
}

fn apply_param_text_draft(
    editor: &mut UiActionGraphEditorState,
    draft: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !draft.trim().is_empty() && editor.set_selected_action_text(draft.trim()) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn emit_param_text_row(
    col: &mut UiScope<'_>,
    current: &str,
    editor: &mut UiActionGraphEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.action_param_text)
                .placeholder(current)
                .width(160.0)
                .tag(UI_DESIGNER_TAG_AG_PARAM_TEXT),
        );
        r.add(ToolbarButton::new("Set").tag(UI_DESIGNER_TAG_AG_PARAM_SET))
            .on_click(|| apply_param_text_draft(editor, drafts.action_param_text.text(), notifier));
    });
}

fn emit_selected_action_params(
    col: &mut UiScope<'_>,
    editor: &mut UiActionGraphEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor
        .selected_action()
        .and_then(action_primary_text)
        .map(str::to_owned)
        .into_iter()
        .for_each(|cur| emit_param_text_row(col, &cur, editor, drafts, notifier));
    editor
        .selected_action()
        .and_then(scalar_spec)
        .into_iter()
        .for_each(|(lbl, val, range, step)| {
            col.prop_f32_val(lbl, val, range, step, |next| {
                apply_scalar_param(editor, next, notifier)
            })
        });
    col.add(
        ToolbarButton::new("Cycle Mode / Flag")
            .tag(UI_DESIGNER_TAG_AG_PARAM_FLAG)
            .tooltip("Cycle ToggleVisible mode, restart flag, or literal bool value"),
    )
    .on_click(|| {
        if editor.toggle_selected_action_flag() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
}

fn apply_scalar_param(
    editor: &mut UiActionGraphEditorState,
    next: f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.set_selected_action_scalar(next) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

/// Renders the per-action removal list and payload editor for the selected `.aeuiaction` rule.
pub(super) fn emit_ag_inspector(
    row: &mut UiScope<'_>,
    editor: &mut UiActionGraphEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named("UiAgInspector", inspector_style(), |col| {
        label_text(
            col,
            "UiAgInspectorTitle",
            "RULE ACTIONS & PAYLOAD",
            10.0,
            Color::rgba(0.68, 0.74, 0.86, 0.95),
        );
        col.when(editor.selected_rule_idx.is_none(), |inner| {
            label_text(
                inner,
                "UiAgNoSel",
                "Select a rule to edit actions.",
                9.5,
                Color::rgba(0.56, 0.62, 0.72, 0.90),
            );
        });
        editor.selected_rule_idx.into_iter().for_each(|ri| {
            (0..editor.asset.rules[ri].actions.len())
                .for_each(|ai| emit_action_row(col, ri, ai, editor, notifier));
            col.divider_themed();
            emit_selected_action_params(col, editor, drafts, notifier);
        });
    });
}
