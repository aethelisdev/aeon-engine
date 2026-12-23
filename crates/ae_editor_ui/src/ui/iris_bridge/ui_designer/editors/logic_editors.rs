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
use super::super::types::UiDesignerState;
use super::data_tokens_tab::{
    UI_DESIGNER_TAG_LOGIC_TAB_DATA, emit_data_tokens_body, emit_data_tokens_controls,
};
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    STATE_NODE_SIZE, UiActionGraphEditorState, UiActionTriggerPreset, UiEasing, UiLogicEditorTab,
    UiStateMachineGraph, UiStateNode, UiStateSnapshot, UiStateTransitionSpec, action_summary,
    default_toggle_visible_action, next_standard_state, resolve_entity_guid, trigger_label,
    visual_state_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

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
/// Tag adding a new `Trigger -> Action` rule.
pub const UI_DESIGNER_TAG_AG_ADD_RULE: u64 = UiTag::from_str("ui_designer.ag.add_rule").raw();
/// Tag removing the selected action rule.
pub const UI_DESIGNER_TAG_AG_DEL_RULE: u64 = UiTag::from_str("ui_designer.ag.del_rule").raw();
/// Tag toggling the selected action rule's enabled state.
pub const UI_DESIGNER_TAG_AG_TOGGLE_RULE: u64 = UiTag::from_str("ui_designer.ag.toggle").raw();
/// Tag cycling the selected action rule's trigger condition.
pub const UI_DESIGNER_TAG_AG_CYCLE_TRIGGER: u64 =
    UiTag::from_str("ui_designer.ag.cycle_trigger").raw();
/// Tag appending a default `ToggleVisible` action onto the selected rule.
pub const UI_DESIGNER_TAG_AG_ADD_ACTION: u64 = UiTag::from_str("ui_designer.ag.add_action").raw();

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

fn draw_state_node(
    pz: &mut PanZoomScope<'_, '_>,
    node: &UiStateNode,
    idx: usize,
    is_selected: bool,
) {
    pz.draw_filled_rect_virtual(
        [
            node.position[0],
            node.position[1],
            node.position[0] + STATE_NODE_SIZE[0],
            node.position[1] + STATE_NODE_SIZE[1],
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
        Point::new(node.position[0] + 10.0, node.position[1] + 14.0),
        visual_state_label(&node.state),
        11.0,
        Color::WHITE,
        TextAlign::Left,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiSmNodeBox",
        make_sm_node_tag(idx),
        [
            node.position[0],
            node.position[1],
            node.position[0] + STATE_NODE_SIZE[0],
            node.position[1] + STATE_NODE_SIZE[1],
        ],
        is_selected,
    ));
}

fn emit_sm_controls(
    bar: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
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
    nodes: &[UiStateNode],
    transitions: &[UiStateTransitionSpec],
    selected_idx: Option<usize>,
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
        |pz| emit_sm_canvas_items(pz, nodes, transitions, selected_idx),
    )
    .on_view_changed(|| notifier.tag_redraw(PanelId::UiDesigner));
}

fn emit_sm_canvas_items(
    pz: &mut PanZoomScope<'_, '_>,
    nodes: &[UiStateNode],
    transitions: &[UiStateTransitionSpec],
    selected_idx: Option<usize>,
) {
    transitions
        .iter()
        .for_each(|tr| draw_single_transition(pz, nodes, tr));
    nodes
        .iter()
        .enumerate()
        .for_each(|(i, n)| draw_state_node(pz, n, i, selected_idx == Some(i)));
}

fn emit_sm_tab_body(
    panel: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiSmBody",
        Style::new().flex_grow(1.0).min_height(0.0).flex_col(),
        |wrap| {
            graph.with_graph_viewport(|zoom, pan, nodes, trs, sel| {
                emit_sm_viewport(wrap, zoom, pan, nodes, trs, sel, notifier)
            })
        },
    );
}

fn emit_ag_controls(
    bar: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiActionGraphEditorState,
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
        ToolbarButton::new("+ Action")
            .tag(UI_DESIGNER_TAG_AG_ADD_ACTION)
            .tooltip("Append a ToggleVisible action onto selected rule"),
    )
    .on_click(|| append_toggle_action(world, selected, editor, notifier));
    emit_validation_pill(
        bar,
        "UiAgValidPill",
        "UiAgValidText",
        editor.validate().is_ok(),
        "Valid .aeuiaction",
        "Invalid",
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
        default_toggle_visible_action(selected_guid(world, selected)),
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

fn append_toggle_action(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiActionGraphEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_rule_idx.into_iter().for_each(|idx| {
        editor.add_action_to_rule(
            idx,
            default_toggle_visible_action(selected_guid(world, selected)),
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
            emit_sm_controls(bar, &mut state.state_machine_editor, notifier)
        }
        UiLogicEditorTab::ActionGraph => emit_ag_controls(
            bar,
            world,
            selected,
            &mut state.action_graph_editor,
            notifier,
        ),
        UiLogicEditorTab::DataAndTokens => emit_data_tokens_controls(
            bar,
            selected,
            &mut state.binding_editor,
            &mut state.theme_loc_editor,
            notifier,
        ),
    }
}

fn emit_logic_panel_inner(
    panel: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named("UiLogicHeader", logic_header_style(), |bar| {
        emit_logic_header(bar, world, selected, state, notifier)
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
        |panel| emit_logic_panel_inner(panel, world, selected, state, notifier),
    );
}
