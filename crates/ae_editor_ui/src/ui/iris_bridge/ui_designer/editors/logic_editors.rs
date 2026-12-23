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
use super::super::types::{
    UiDesignerAssetKind, UiDesignerDraftInputs, UiDesignerHostAction, UiDesignerState,
};
use super::data_tokens_tab::{
    UI_DESIGNER_TAG_LOGIC_TAB_DATA, emit_data_tokens_body, emit_data_tokens_controls,
};
use super::sm_inspector::emit_sm_inspector;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{
    STATE_NODE_SIZE, UiActionGraphEditorState, UiActionTriggerPreset, UiEasing, UiLogicEditorTab,
    UiStateGraphBody, UiStateMachineGraph, UiStateNode, UiStateSnapshot, UiStateTransitionSpec,
    action_summary, next_standard_state, resolve_entity_guid, trigger_label, visual_state_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const LOGIC_PANEL_HEIGHT: f32 = 198.0;
const GRAPH_VIRTUAL_SIZE: Size = Size::new(560.0, 160.0);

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

const UI_DESIGNER_TAG_SM_VP: u64 = UiTag::from_str("ui_designer.sm.vp").raw();
const UI_DESIGNER_TAG_SM_BOARD: u64 = UiTag::from_str("ui_designer.sm.board").raw();
const UI_DESIGNER_TAG_SM_NODE_BASE: UiTag = UiTag::from_str("ui_designer.sm.node");
const UI_DESIGNER_TAG_AG_RULE_BASE: UiTag = UiTag::from_str("ui_designer.ag.rule");

/// Deterministic semantic tag for visual state node `idx`.
#[inline]
#[must_use]
pub const fn make_sm_node_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_SM_NODE_BASE.indexed(idx as u64).raw()
}

/// Deterministic semantic tag for action rule row `idx`.
#[inline]
#[must_use]
pub const fn make_ag_rule_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_AG_RULE_BASE.indexed(idx as u64).raw()
}

#[must_use]
fn logic_panel_style() -> Style {
    Style::new()
        .height(LOGIC_PANEL_HEIGHT)
        .flex_shrink(0.0)
        .flex_col()
        .background(Color::rgba(0.068, 0.074, 0.094, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.90))
}

#[must_use]
fn logic_header_style() -> Style {
    Style::new()
        .height(30.0)
        .flex_shrink(0.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(5.0)
        .padding_insets(Insets::new(3.0, 8.0, 3.0, 8.0))
        .background(Color::rgba(0.082, 0.090, 0.114, 0.98))
        .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.85))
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

fn node_center(node: &UiStateNode) -> [f32; 2] {
    [
        node.position[0] + STATE_NODE_SIZE[0] * 0.5,
        node.position[1] + STATE_NODE_SIZE[1] * 0.5,
    ]
}

fn draw_single_transition(
    pz: &mut PanZoomScope<'_, '_>,
    nodes: &[UiStateNode],
    tr: &UiStateTransitionSpec,
) {
    nodes
        .iter()
        .find(|n| n.state == tr.to)
        .into_iter()
        .for_each(|dst| draw_transition_from_source(pz, nodes, tr, dst));
}

fn draw_transition_from_source(
    pz: &mut PanZoomScope<'_, '_>,
    nodes: &[UiStateNode],
    tr: &UiStateTransitionSpec,
    dst: &UiStateNode,
) {
    pz.draw_line_virtual(
        tr.from
            .as_ref()
            .and_then(|src| nodes.iter().find(|n| &n.state == src))
            .map_or([12.0, 80.0], node_center),
        node_center(dst),
        Color::rgba(0.32, 0.78, 0.96, 0.82),
        1.5,
    );
}

fn draw_state_node_interactive(
    pz: &mut PanZoomScope<'_, '_>,
    idx: usize,
    body: &mut UiStateGraphBody<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    draw_state_node_visual(
        pz,
        body.nodes[idx].position,
        visual_state_label(&body.nodes[idx].state),
        *body.selected_node_idx == Some(idx),
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiSmNodeBox",
        make_sm_node_tag(idx),
        [
            body.nodes[idx].position[0],
            body.nodes[idx].position[1],
            body.nodes[idx].position[0] + STATE_NODE_SIZE[0],
            body.nodes[idx].position[1] + STATE_NODE_SIZE[1],
        ],
        *body.selected_node_idx == Some(idx),
    ))
    .on_click(|| {
        *body.selected_node_idx = Some(idx);
        body.end_drag();
        notifier.tag_redraw(PanelId::UiDesigner);
    })
    .on_drag_total_virtual(|d| {
        body.drag_node(idx, [d.x, d.y]);
        notifier.tag_redraw(PanelId::UiDesigner);
    })
    .on_drag_end(|| body.end_drag());
}

fn draw_state_node_visual(
    pz: &mut PanZoomScope<'_, '_>,
    pos: [f32; 2],
    label: &str,
    is_selected: bool,
) {
    pz.draw_filled_rect_virtual(
        [
            pos[0],
            pos[1],
            pos[0] + STATE_NODE_SIZE[0],
            pos[1] + STATE_NODE_SIZE[1],
        ],
        if is_selected {
            Color::rgba(0.14, 0.36, 0.54, 0.95)
        } else {
            Color::rgba(0.12, 0.14, 0.20, 0.95)
        },
        Some(if is_selected {
            Color::rgba(0.38, 0.86, 1.0, 1.0)
        } else {
            Color::rgba(0.30, 0.35, 0.45, 0.90)
        }),
        if is_selected { 2.0 } else { 1.0 },
        5.0,
    );
    pz.draw_text_virtual(
        Point::new(pos[0] + 10.0, pos[1] + 14.0),
        label,
        11.0,
        Color::WHITE,
        TextAlign::Left,
    );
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

fn add_edge_to_selected_state(
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    graph
        .selected_node_idx
        .and_then(|idx| graph.nodes.get(idx))
        .map(|n| n.state.clone())
        .into_iter()
        .for_each(|target| {
            graph
                .add_transition(None, target, 0.14, UiEasing::CubicOut)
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

fn emit_sm_viewport(
    wrap: &mut UiScope<'_>,
    zoom: &mut f32,
    pan: &mut [f32; 2],
    mut body: UiStateGraphBody<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    wrap.pan_zoom_viewport(
        PanZoomSpec::new(
            UI_DESIGNER_TAG_SM_VP,
            UI_DESIGNER_TAG_SM_BOARD,
            GRAPH_VIRTUAL_SIZE,
            zoom,
            pan,
        )
        .with_names("UiSmGraphViewport", "UiSmGraphBoard")
        .grid(true, 32.0)
        .show_dimensions_badge(false),
        |pz| emit_sm_canvas_items(pz, &mut body, notifier),
    )
    .on_view_changed(|| notifier.tag_redraw(PanelId::UiDesigner));
}

fn emit_sm_canvas_items(
    pz: &mut PanZoomScope<'_, '_>,
    body: &mut UiStateGraphBody<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.transitions
        .iter()
        .for_each(|tr| draw_single_transition(pz, body.nodes, tr));
    (0..body.nodes.len()).for_each(|i| draw_state_node_interactive(pz, i, body, notifier));
}

fn emit_sm_viewport_wrap(
    row: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named(
        "UiSmBody",
        Style::new().flex_grow(1.0).min_height(0.0).flex_col(),
        |wrap| {
            graph.with_graph_viewport_mut(|zoom, pan, body| {
                emit_sm_viewport(wrap, zoom, pan, body, notifier)
            })
        },
    );
}

fn emit_sm_tab_body(
    panel: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiSmBodyRow",
        Style::new().flex_row().flex_grow(1.0).min_height(0.0),
        |row| {
            emit_sm_viewport_wrap(row, graph, notifier);
            emit_sm_inspector(row, graph, notifier);
        },
    );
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

fn emit_ag_io_buttons(
    bar: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("Save")
            .tag(UI_DESIGNER_TAG_AG_SAVE)
            .tooltip("Save active .aeuiaction graph to disk"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::OpenSaveDialog(UiDesignerAssetKind::ActionGraph),
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("Open")
            .tag(UI_DESIGNER_TAG_AG_OPEN)
            .tooltip("Load a .aeuiaction graph from disk"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::OpenLoadDialog(UiDesignerAssetKind::ActionGraph),
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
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
        editor.selected_rule_idx = Some(idx);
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
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiAgRuleList",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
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
            emit_ag_tab_body(panel, &mut state.action_graph_editor, notifier)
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
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_logic_pane {
        return;
    }
    scope.container_tagged(
        "UiDesignerLogicPanel",
        logic_panel_style(),
        WidgetRole::Default,
        UI_DESIGNER_TAG_LOGIC_PANEL,
        |panel| emit_logic_panel_inner(panel, world, selected, state, drafts, action_bus, notifier),
    );
}
