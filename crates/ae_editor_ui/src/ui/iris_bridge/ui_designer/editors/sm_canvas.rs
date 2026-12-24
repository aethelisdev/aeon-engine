// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! State Machine graph canvas rendering, node dragging, and transition edge hit-testing.

use super::sm_inspector::emit_sm_inspector;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    STATE_NODE_SIZE, UiStateGraphBody, UiStateMachineGraph, UiStateNode, UiStateTransitionSpec,
    pick_transition_at, visual_state_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

const GRAPH_VIRTUAL_SIZE: Size = Size::new(560.0, 160.0);
const UI_DESIGNER_TAG_SM_VP: u64 = UiTag::from_str("ui_designer.sm.vp").raw();
const UI_DESIGNER_TAG_SM_BOARD: u64 = UiTag::from_str("ui_designer.sm.board").raw();
const UI_DESIGNER_TAG_SM_NODE_BASE: UiTag = UiTag::from_str("ui_designer.sm.node");

/// Deterministic semantic tag for visual state node `idx`.
#[inline]
#[must_use]
pub const fn make_sm_node_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_SM_NODE_BASE.indexed(idx as u64).raw()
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
    is_selected: bool,
) {
    nodes
        .iter()
        .find(|n| n.state == tr.to)
        .into_iter()
        .for_each(|dst| draw_transition_from_source(pz, nodes, tr, dst, is_selected));
}

fn draw_transition_from_source(
    pz: &mut PanZoomScope<'_, '_>,
    nodes: &[UiStateNode],
    tr: &UiStateTransitionSpec,
    dst: &UiStateNode,
    is_selected: bool,
) {
    pz.draw_line_virtual(
        tr.from
            .as_ref()
            .and_then(|src| nodes.iter().find(|n| &n.state == src))
            .map_or([12.0, 80.0], node_center),
        node_center(dst),
        if is_selected {
            Color::rgba(0.98, 0.78, 0.24, 1.0)
        } else {
            Color::rgba(0.32, 0.78, 0.96, 0.82)
        },
        if is_selected { 2.5 } else { 1.5 },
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

fn pick_edge_on_click(
    pz: &PanZoomScope<'_, '_>,
    body: &mut UiStateGraphBody<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !pz.is_tag_clicked(UI_DESIGNER_TAG_SM_VP) && !pz.is_tag_clicked(UI_DESIGNER_TAG_SM_BOARD) {
        return;
    }
    pz.pointer_virtual_pos()
        .and_then(|pt| pick_transition_at(body.nodes, body.transitions, [pt.x, pt.y], 10.0))
        .into_iter()
        .for_each(|edge_idx| {
            *body.selected_transition_idx = Some(edge_idx);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_sm_canvas_items(
    pz: &mut PanZoomScope<'_, '_>,
    body: &mut UiStateGraphBody<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.transitions.iter().enumerate().for_each(|(ti, tr)| {
        draw_single_transition(
            pz,
            body.nodes,
            tr,
            *body.selected_transition_idx == Some(ti),
        )
    });
    (0..body.nodes.len()).for_each(|i| draw_state_node_interactive(pz, i, body, notifier));
    pick_edge_on_click(pz, body, notifier);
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

/// Renders the State Machine graph viewport alongside its node/transition inspector.
pub(super) fn emit_sm_tab_body(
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
