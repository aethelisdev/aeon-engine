// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # UI Designer Visual State Machine & No-Code Action Graph Editors
//!
//! Renders the bottom dock panel switching between the [`UiStateMachineGraph`] transition canvas
//! and the `.aeuiaction` `Trigger -> Action` rule graph editor using declarative [`UiScope`]
//! containers, [`PanZoomViewport`](UiScope::pan_zoom_viewport), and live validation pills.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::panes::audit::label_text;
use super::super::panes::splitter::emit_horizontal_drawer_splitter;
use super::super::types::{
    UiDesignerAssetKind, UiDesignerDraftInputs, UiDesignerHostAction, UiDesignerPanelState,
    UiDesignerState,
};
use super::ag_inspector::emit_ag_inspector;
use super::data_tokens_tab::{
    UI_DESIGNER_TAG_LOGIC_TAB_DATA, emit_data_tokens_body, emit_data_tokens_controls,
};
use super::sm_canvas::emit_sm_tab_body;
pub use super::sm_canvas::make_sm_node_tag;
use crate::ui::iris_bridge::icons::{ICON_REDO, ICON_UNDO};
use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SPLIT_LOGIC;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{
    UiActionGraphEditorState, UiActionTriggerPreset, UiEasing, UiLogicEditorTab,
    UiStateMachineGraph, UiStateSnapshot, action_summary, next_standard_state, resolve_entity_guid,
    trigger_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SM_EDGE_FROM;
pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_AG_ADD_ACTION, UI_DESIGNER_TAG_AG_ADD_RULE,
    UI_DESIGNER_TAG_AG_CYCLE_ACTION_KIND, UI_DESIGNER_TAG_AG_CYCLE_TRIGGER,
    UI_DESIGNER_TAG_AG_DEL_RULE, UI_DESIGNER_TAG_AG_OPEN, UI_DESIGNER_TAG_AG_SAVE,
    UI_DESIGNER_TAG_AG_TOGGLE_RULE, UI_DESIGNER_TAG_LOGIC_PANEL, UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS,
    UI_DESIGNER_TAG_LOGIC_TAB_STATES, UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN,
    UI_DESIGNER_TAG_SM_ADD_EDGE, UI_DESIGNER_TAG_SM_ADD_NODE, UI_DESIGNER_TAG_SM_COMPILE,
    UI_DESIGNER_TAG_SM_DEL_EDGE, UI_DESIGNER_TAG_SM_DEL_NODE, UI_DESIGNER_TAG_SM_OPEN,
    UI_DESIGNER_TAG_SM_SAVE, make_ag_rule_tag,
};

#[must_use]
fn logic_panel_style(height: f32) -> Style {
    Style::new()
        .height(height)
        .flex_shrink(0.0)
        .flex_col()
        .clip_children(true)
        .background(Color::rgba(0.068, 0.074, 0.094, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.90))
}

#[must_use]
fn logic_header_style() -> Style {
    Style::new()
        .height(34.0)
        .flex_shrink(0.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(6.0)
        .padding_insets(Insets::new(4.0, 10.0, 4.0, 10.0))
        .clip_children(true)
        .background(Color::rgba(0.088, 0.098, 0.124, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.85))
}

fn emit_validation_pill(
    bar: &mut UiScope<'_>,
    pill_name: &'static str,
    text_name: &'static str,
    ok: bool,
    ok_label: &'static str,
    err_label: &'static str,
) {
    bar.status_pill(
        pill_name,
        text_name,
        None,
        if ok { ok_label } else { err_label },
        status_color(ok),
    );
}

#[must_use]
const fn status_color(ok: bool) -> Color {
    if ok {
        Color::rgba(0.26, 0.84, 0.56, 0.95)
    } else {
        Color::rgba(0.95, 0.38, 0.36, 0.95)
    }
}

fn emit_sm_controls(
    bar: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("+ State")
            .tag(UI_DESIGNER_TAG_SM_ADD_NODE)
            .tooltip("Add next standard visual state node"),
    )
    .on_click(|| add_next_state_node(graph, notifier));
    bar.add(
        ToolbarButton::new("- State")
            .tag(UI_DESIGNER_TAG_SM_DEL_NODE)
            .tooltip("Remove selected state node and dangling transitions"),
    )
    .on_click(|| remove_selected_state_node(graph, notifier));
    bar.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    bar.add(
        ToolbarButton::from_args(format_args!("From: {}", graph.edge_from_label()))
            .tag(UI_DESIGNER_TAG_SM_EDGE_FROM)
            .tooltip("Select source state for new transition edges (Any or specific node)"),
    )
    .on_click(|| {
        graph.cycle_edge_from_node();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("+ Edge")
            .tag(UI_DESIGNER_TAG_SM_ADD_EDGE)
            .tooltip("Add transition edge targeting the selected state"),
    )
    .on_click(|| add_edge_to_selected_state(graph, notifier));
    bar.add(
        ToolbarButton::new("- Edge")
            .tag(UI_DESIGNER_TAG_SM_DEL_EDGE)
            .tooltip("Remove selected transition edge"),
    )
    .on_click(|| remove_selected_edge(graph, notifier));
    bar.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    bar.add(
        ToolbarButton::new("Compile")
            .tag(UI_DESIGNER_TAG_SM_COMPILE)
            .tooltip("Validate and compile state machine runtime asset"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::CompileStateMachine,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    emit_save_open_pair(
        bar,
        UI_DESIGNER_TAG_SM_SAVE,
        UI_DESIGNER_TAG_SM_OPEN,
        UiDesignerAssetKind::StateMachine,
        action_bus,
        notifier,
    );
    bar.add(
        ToolbarButton::new("")
            .icon(ICON_UNDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_LOGIC_UNDO)
            .tooltip("Undo state machine graph edit"),
    )
    .on_click(|| {
        if graph.undo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    bar.add(
        ToolbarButton::new("")
            .icon(ICON_REDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_LOGIC_REDO)
            .tooltip("Redo state machine graph edit"),
    )
    .on_click(|| {
        if graph.redo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    emit_validation_pill(
        bar,
        "UiSmCompilePill",
        "UiSmCompileText",
        graph.compile().is_ok(),
        "Compiled OK",
        "Compile Err",
    );
}

fn add_next_state_node(graph: &mut UiStateMachineGraph, notifier: &mut DeferredNotifier<PanelId>) {
    graph
        .add_node(
            graph.next_state_kind.clone(),
            UiStateSnapshot::default(),
            [40.0 + (graph.nodes.len() as f32) * 32.0, 96.0],
        )
        .ok()
        .into_iter()
        .for_each(|_| notifier.tag_redraw(PanelId::UiDesigner));
    graph.next_state_kind = next_standard_state(&graph.next_state_kind);
}

fn remove_selected_state_node(
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    graph.selected_node_idx.into_iter().for_each(|idx| {
        graph.remove_node(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn edge_source_state(graph: &UiStateMachineGraph) -> Option<ae_uidesign::UiVisualState> {
    graph
        .edge_from_node_idx
        .and_then(|src| graph.nodes.get(src))
        .map(|sn| sn.state.clone())
}

fn add_edge_to_selected_state(
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    graph
        .selected_node_idx
        .and_then(|idx| graph.nodes.get(idx))
        .map(|n| (edge_source_state(graph), n.state.clone()))
        .into_iter()
        .for_each(|(from, target)| {
            graph
                .add_transition(from, target, 0.14, UiEasing::CubicOut)
                .ok()
                .into_iter()
                .for_each(|_| notifier.tag_redraw(PanelId::UiDesigner));
        });
}

fn remove_selected_edge(graph: &mut UiStateMachineGraph, notifier: &mut DeferredNotifier<PanelId>) {
    graph.selected_transition_idx.into_iter().for_each(|idx| {
        graph.remove_transition(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_ag_controls(
    bar: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiActionGraphEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("+ Rule")
            .tag(UI_DESIGNER_TAG_AG_ADD_RULE)
            .tooltip("Add a new Trigger -> Action rule bound to the selected entity"),
    )
    .on_click(|| add_default_rule(world, selected, editor, notifier));
    bar.add(
        ToolbarButton::new("- Rule")
            .tag(UI_DESIGNER_TAG_AG_DEL_RULE)
            .tooltip("Remove selected rule"),
    )
    .on_click(|| remove_selected_rule(editor, notifier));
    bar.add(
        ToolbarButton::new("Toggle")
            .tag(UI_DESIGNER_TAG_AG_TOGGLE_RULE)
            .tooltip("Enable or disable selected rule"),
    )
    .on_click(|| toggle_selected_rule(editor, notifier));
    bar.add(
        ToolbarButton::new("Trigger")
            .tag(UI_DESIGNER_TAG_AG_CYCLE_TRIGGER)
            .tooltip("Cycle trigger event on selected rule"),
    )
    .on_click(|| cycle_selected_rule_trigger(editor, notifier));
    bar.add(
        ToolbarButton::from_args(format_args!("Kind: {}", editor.next_action_preset.label()))
            .tag(UI_DESIGNER_TAG_AG_CYCLE_ACTION_KIND)
            .tooltip("Cycle action kind preset appended by + Rule / + Action"),
    )
    .on_click(|| {
        editor.cycle_next_action_preset();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("+ Action")
            .tag(UI_DESIGNER_TAG_AG_ADD_ACTION)
            .tooltip("Append the selected action kind preset onto selected rule"),
    )
    .on_click(|| append_preset_action(world, selected, editor, notifier));
    bar.add(
        ToolbarButton::new("")
            .icon(ICON_UNDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_LOGIC_UNDO)
            .tooltip("Undo action graph edit"),
    )
    .on_click(|| {
        if editor.undo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    bar.add(
        ToolbarButton::new("")
            .icon(ICON_REDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_LOGIC_REDO)
            .tooltip("Redo action graph edit"),
    )
    .on_click(|| {
        if editor.redo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    emit_ag_io_buttons(bar, action_bus, notifier);
    emit_validation_pill(
        bar,
        "UiAgValidPill",
        "UiAgValidText",
        editor.validate().is_ok(),
        "Valid .aeuiaction",
        "Invalid",
    );
}

fn emit_save_open_pair(
    bar: &mut UiScope<'_>,
    save_tag: u64,
    open_tag: u64,
    kind: UiDesignerAssetKind,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(ToolbarButton::new("Save").tag(save_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::OpenSaveDialog(kind),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    bar.add(ToolbarButton::new("Open").tag(open_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::OpenLoadDialog(kind),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_ag_io_buttons(
    bar: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_save_open_pair(
        bar,
        UI_DESIGNER_TAG_AG_SAVE,
        UI_DESIGNER_TAG_AG_OPEN,
        UiDesignerAssetKind::ActionGraph,
        action_bus,
        notifier,
    );
}

fn selected_guid(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
) -> Option<ae_plugin_api::EntityGuid> {
    selected
        .first()
        .and_then(|&ent| resolve_entity_guid(world, ent))
}

fn add_default_rule(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.add_rule(
        selected_guid(world, selected),
        UiActionTriggerPreset::Click.to_trigger(),
        editor
            .next_action_preset
            .build_default(selected_guid(world, selected)),
    );
    notifier.tag_redraw(PanelId::UiDesigner);
}

fn remove_selected_rule(
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_rule_idx.into_iter().for_each(|idx| {
        editor.remove_rule(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn toggle_selected_rule(
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_rule_idx.into_iter().for_each(|idx| {
        editor.toggle_rule_enabled(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn cycle_selected_rule_trigger(
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_rule_idx.into_iter().for_each(|idx| {
        editor.cycle_rule_trigger(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn append_preset_action(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_rule_idx.into_iter().for_each(|idx| {
        editor.add_action_to_rule(
            idx,
            editor
                .next_action_preset
                .build_default(selected_guid(world, selected)),
        );
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_ag_rule_row(
    list: &mut UiScope<'_>,
    idx: usize,
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    list.add(
        ToolbarButton::from_args(format_args!(
            "{} [{}] {} -> {} ({})",
            if editor.asset.rules[idx].enabled {
                "●"
            } else {
                "○"
            },
            editor.asset.rules[idx].id,
            trigger_label(&editor.asset.rules[idx].trigger),
            editor.asset.rules[idx]
                .actions
                .first()
                .map_or("None", action_summary),
            editor.asset.rules[idx].actions.len(),
        ))
        .active(editor.selected_rule_idx == Some(idx))
        .tag(make_ag_rule_tag(idx)),
    )
    .on_click(|| {
        editor.select_rule(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_ag_empty_label(s: &mut UiScope<'_>) {
    label_text(
        s,
        "UiAgEmpty",
        "No rules. Click + Rule to bind Trigger -> Action.",
        10.0,
        Color::rgba(0.56, 0.62, 0.72, 0.90),
    );
}

fn emit_ag_tab_body(
    panel: &mut UiScope<'_>,
    editor: &mut UiActionGraphEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiAgBodyRow",
        Style::new().flex_row().flex_grow(1.0).min_height(0.0),
        |row| {
            emit_ag_rule_list(row, editor, notifier);
            emit_ag_inspector(row, editor, drafts, notifier);
        },
    );
}

fn emit_ag_rule_list(
    row: &mut UiScope<'_>,
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named(
        "UiAgRuleList",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .min_width(0.0)
            .min_height(0.0)
            .gap(3.0)
            .padding_insets(Insets::new(6.0, 8.0, 6.0, 8.0)),
        |list| {
            list.when(editor.asset.rules.is_empty(), emit_ag_empty_label);
            (0..editor.asset.rules.len())
                .for_each(|idx| emit_ag_rule_row(list, idx, editor, notifier));
        },
    );
}

fn emit_logic_header(
    bar: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("States")
            .active(state.active_logic_tab == UiLogicEditorTab::StateMachine)
            .tag(UI_DESIGNER_TAG_LOGIC_TAB_STATES),
    )
    .on_click(|| {
        state.active_logic_tab = UiLogicEditorTab::StateMachine;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("Actions")
            .active(state.active_logic_tab == UiLogicEditorTab::ActionGraph)
            .tag(UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS),
    )
    .on_click(|| {
        state.active_logic_tab = UiLogicEditorTab::ActionGraph;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("Tokens")
            .active(state.active_logic_tab == UiLogicEditorTab::DataAndTokens)
            .tag(UI_DESIGNER_TAG_LOGIC_TAB_DATA),
    )
    .on_click(|| {
        state.active_logic_tab = UiLogicEditorTab::DataAndTokens;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    match state.active_logic_tab {
        UiLogicEditorTab::StateMachine => {
            emit_sm_controls(bar, &mut state.state_machine_editor, action_bus, notifier)
        }
        UiLogicEditorTab::ActionGraph => emit_ag_controls(
            bar,
            world,
            selected,
            &mut state.action_graph_editor,
            action_bus,
            notifier,
        ),
        UiLogicEditorTab::DataAndTokens => emit_data_tokens_controls(
            bar,
            selected,
            &mut state.binding_editor,
            &mut state.theme_loc_editor,
            drafts,
            action_bus,
            notifier,
        ),
    }
}

fn emit_logic_panel_inner(
    panel: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named("UiLogicHeader", logic_header_style(), |bar| {
        emit_logic_header(bar, world, selected, state, drafts, action_bus, notifier)
    });
    match state.active_logic_tab {
        UiLogicEditorTab::StateMachine => {
            emit_sm_tab_body(panel, &mut state.state_machine_editor, notifier)
        }
        UiLogicEditorTab::ActionGraph => {
            emit_ag_tab_body(panel, &mut state.action_graph_editor, drafts, notifier)
        }
        UiLogicEditorTab::DataAndTokens => emit_data_tokens_body(
            panel,
            &mut state.binding_editor,
            &mut state.theme_loc_editor,
            drafts,
            action_bus,
            notifier,
        ),
    }
}

/// Renders the bottom State Machine / `.aeuiaction` Rule Graph dock pane when
/// `state.show_logic_pane` is `true`.
pub fn build_logic_editors_pane(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    designer: &mut UiDesignerPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_logic_pane {
        return;
    }
    emit_horizontal_drawer_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_LOGIC,
        &mut designer.drawer_heights.logic,
        notifier,
    );
    scope.container_tagged(
        "UiDesignerLogicPanel",
        logic_panel_style(designer.drawer_heights.logic),
        WidgetRole::Default,
        UI_DESIGNER_TAG_LOGIC_PANEL,
        |panel| {
            emit_logic_panel_inner(
                panel,
                world,
                selected,
                state,
                &mut designer.drafts,
                action_bus,
                notifier,
            )
        },
    );
}
