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
pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_AG_PARAM_FLAG, UI_DESIGNER_TAG_AG_PARAM_SET, UI_DESIGNER_TAG_AG_PARAM_TEXT,
    make_ag_action_del_tag, make_ag_action_tag,
};
use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_AG_PROP_PATH, UI_DESIGNER_TAG_AG_PROP_PATH_SET, UI_DESIGNER_TAG_AG_VM_VALUE,
    UI_DESIGNER_TAG_AG_VM_VALUE_SET,
};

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

fn emit_vm_prop_rows(
    col: &mut UiScope<'_>,
    path_str: &str,
    editor: &mut UiActionGraphEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.action_prop_path)
                .placeholder(path_str)
                .width(160.0)
                .tag(UI_DESIGNER_TAG_AG_PROP_PATH),
        );
        r.add(ToolbarButton::new("Path").tag(UI_DESIGNER_TAG_AG_PROP_PATH_SET))
            .on_click(|| apply_vm_prop_path(editor, drafts.action_prop_path.text(), notifier));
    });
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.action_vm_value)
                .placeholder("true | 42 | 1.5 | text")
                .width(160.0)
                .tag(UI_DESIGNER_TAG_AG_VM_VALUE),
        );
        r.add(ToolbarButton::new("Val").tag(UI_DESIGNER_TAG_AG_VM_VALUE_SET))
            .on_click(|| apply_vm_value_text(editor, drafts.action_vm_value.text(), notifier));
    });
}

fn apply_vm_prop_path(
    editor: &mut UiActionGraphEditorState,
    draft: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.set_selected_action_property_path(draft) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn apply_vm_value_text(
    editor: &mut UiActionGraphEditorState,
    draft: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.set_selected_action_vm_value_text(draft) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn selected_vm_prop_path(action: &UiNoCodeAction) -> Option<String> {
    match action {
        UiNoCodeAction::SetViewModelProp { property_path, .. } => Some(property_path.to_string()),
        _ => None,
    }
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
        .and_then(selected_vm_prop_path)
        .into_iter()
        .for_each(|path| emit_vm_prop_rows(col, &path, editor, drafts, notifier));
    editor
        .selected_action()
        .and_then(scalar_spec)
        .into_iter()
        .for_each(|(lbl, val, range, step)| {
            col.prop_f32_val(lbl, val, range, step, |next| {
                apply_scalar_param(editor, next, notifier)
            })
        });
    if editor.selected_action_has_flag() {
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
