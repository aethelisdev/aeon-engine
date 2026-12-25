// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative `.aeuianim` `UiAnimEventMarker` strip and custom `WidgetProperty` track inputs.

use super::super::panes::audit::label_text;
use super::super::tags::{
    UI_DESIGNER_TAG_ANIM_EVT_ADD, UI_DESIGNER_TAG_ANIM_EVT_DEL, UI_DESIGNER_TAG_ANIM_EVT_NAME,
    UI_DESIGNER_TAG_ANIM_EVT_PAYLOAD, UI_DESIGNER_TAG_ANIM_EVT_SET,
    UI_DESIGNER_TAG_ANIM_WIDGET_PROP, UI_DESIGNER_TAG_ANIM_WIDGET_TYPE, make_anim_evt_tag,
};
use super::super::types::UiDesignerDraftInputs;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{UiAnimEditorState, UiAnimTargetPreset};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

/// Renders editable widget type and reflected property name fields when
/// `editor.next_target_preset == UiAnimTargetPreset::WidgetProperty`.
pub(super) fn emit_widget_prop_inputs(
    row: &mut UiScope<'_>,
    editor: &UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
) {
    if editor.next_target_preset != UiAnimTargetPreset::WidgetProperty {
        return;
    }
    row.add(
        TextInputField::new(&mut drafts.anim_widget_type)
            .placeholder("WidgetType")
            .width(86.0)
            .tag(UI_DESIGNER_TAG_ANIM_WIDGET_TYPE),
    );
    row.add(
        TextInputField::new(&mut drafts.anim_widget_prop)
            .placeholder("prop_name")
            .width(86.0)
            .tag(UI_DESIGNER_TAG_ANIM_WIDGET_PROP),
    );
}

fn emit_event_pill(
    row: &mut UiScope<'_>,
    idx: usize,
    time_sec: f32,
    name: &str,
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.add(
        ToolbarButton::from_args(format_args!("{time_sec:.2}s:{name}"))
            .active(editor.selected_event_idx == Some(idx))
            .tag(make_anim_evt_tag(idx)),
    )
    .on_click(|| {
        editor.select_event_marker(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn add_event_from_drafts(
    editor: &mut UiAnimEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor
        .add_event_marker_at_scrub(
            drafts.anim_event_name.text(),
            drafts.anim_event_payload.text(),
        )
        .is_some()
    {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn update_event_from_drafts(
    editor: &mut UiAnimEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.update_selected_event_marker(
        drafts.anim_event_name.text(),
        drafts.anim_event_payload.text(),
    ) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn emit_event_controls(
    row: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.add(
        TextInputField::new(&mut drafts.anim_event_name)
            .placeholder("event_name")
            .width(96.0)
            .tag(UI_DESIGNER_TAG_ANIM_EVT_NAME),
    );
    row.add(
        TextInputField::new(&mut drafts.anim_event_payload)
            .placeholder("payload")
            .width(86.0)
            .tag(UI_DESIGNER_TAG_ANIM_EVT_PAYLOAD),
    );
    row.add(ToolbarButton::new("+ Evt").tag(UI_DESIGNER_TAG_ANIM_EVT_ADD))
        .on_click(|| add_event_from_drafts(editor, drafts, notifier));
    row.add(ToolbarButton::new("Set").tag(UI_DESIGNER_TAG_ANIM_EVT_SET))
        .on_click(|| update_event_from_drafts(editor, drafts, notifier));
    row.add(ToolbarButton::new("- Evt").tag(UI_DESIGNER_TAG_ANIM_EVT_DEL))
        .on_click(|| {
            editor.remove_selected_event_marker();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_event_pills(
    row: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor
        .clip
        .events
        .iter()
        .map(|m| (m.time_sec, m.event_name.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .enumerate()
        .for_each(|(idx, (t, name))| emit_event_pill(row, idx, t, &name, editor, notifier));
}

/// Renders the timeline `UiAnimEventMarker` authoring strip below keyframes.
pub(super) fn emit_event_marker_strip(
    center: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    center.container_named(
        "UiAnimEventStrip",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(4.0)
            .padding_insets(Insets::new(2.0, 8.0, 4.0, 8.0)),
        |row| {
            label_text(
                row,
                "UiAnimEventsLabel",
                "Events:",
                10.0,
                Color::rgba(0.60, 0.72, 0.86, 0.90),
            );
            emit_event_controls(row, editor, drafts, notifier);
            emit_event_pills(row, editor, notifier);
        },
    );
}
