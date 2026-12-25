// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # State Machine Selected Node & Transition Property Inspector
//!
//! Renders the compact right-hand inspector strip inside the State Machine editor tab for
//! editing the selected node's snapshot (`alpha`, `scale`) and the selected transition's
//! `duration_sec` and [`UiEasing`] curve using pure declarative [`UiScope`] bindings.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::panes::audit::label_text;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{UiAnimCurvePreset, UiStateMachineGraph, UiStateSnapshot, visual_state_label};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

const SM_INSPECTOR_WIDTH: f32 = 224.0;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_SM_TR_EASING, UI_DESIGNER_TAG_SM_TR_NEXT,
};

#[must_use]
fn inspector_style() -> Style {
    Style::new()
        .width(SM_INSPECTOR_WIDTH)
        .flex_shrink(0.0)
        .flex_col()
        .gap(4.0)
        .padding_insets(Insets::new(4.0, 8.0, 4.0, 8.0))
        .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.75))
}

#[must_use]
fn selected_snapshot(graph: &UiStateMachineGraph) -> Option<UiStateSnapshot> {
    graph
        .selected_node_idx
        .and_then(|idx| graph.nodes.get(idx))
        .map(|n| n.snapshot)
}

fn emit_node_snapshot_controls(
    col: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    graph
        .selected_node_idx
        .and_then(|idx| graph.nodes.get(idx))
        .map(|n| visual_state_label(&n.state).to_string())
        .into_iter()
        .for_each(|lbl| {
            label_text(
                col,
                "UiSmSelNodeLabel",
                StackString::<48>::from_args(format_args!("Node: {lbl}")).as_str(),
                10.0,
                Color::rgba(0.68, 0.86, 0.96, 0.95),
            );
        });
    selected_snapshot(graph).into_iter().for_each(|snap| {
        col.prop_f32_val("Alpha", snap.alpha, 0.0..=1.0, 0.02, |v| {
            graph.set_selected_node_alpha(v).ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Scale X", snap.scale[0], 0.05..=8.0, 0.02, |v| {
            graph.set_selected_node_scale([v, snap.scale[1]]).ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Scale Y", snap.scale[1], 0.05..=8.0, 0.02, |v| {
            graph.set_selected_node_scale([snap.scale[0], v]).ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Move X", snap.translation[0], -2000.0..=2000.0, 1.0, |v| {
            graph
                .set_selected_node_translation([v, snap.translation[1]])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Move Y", snap.translation[1], -2000.0..=2000.0, 1.0, |v| {
            graph
                .set_selected_node_translation([snap.translation[0], v])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Rot°", snap.rotation_deg, -360.0..=360.0, 1.0, |v| {
            graph.set_selected_node_rotation_deg(v).ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Tint R", snap.color[0], 0.0..=1.0, 0.02, |v| {
            graph
                .set_selected_node_color([v, snap.color[1], snap.color[2], snap.color[3]])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Tint G", snap.color[1], 0.0..=1.0, 0.02, |v| {
            graph
                .set_selected_node_color([snap.color[0], v, snap.color[2], snap.color[3]])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Tint B", snap.color[2], 0.0..=1.0, 0.02, |v| {
            graph
                .set_selected_node_color([snap.color[0], snap.color[1], v, snap.color[3]])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        col.prop_f32_val("Tint A", snap.color[3], 0.0..=1.0, 0.02, |v| {
            graph
                .set_selected_node_color([snap.color[0], snap.color[1], snap.color[2], v])
                .ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_transition_header(
    col: &mut UiScope<'_>,
    idx: usize,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        label_text(
            r,
            "UiSmSelTrLabel",
            StackString::<32>::from_args(format_args!("Edge #{idx}")).as_str(),
            10.0,
            Color::rgba(0.76, 0.82, 0.94, 0.95),
        );
        r.add(
            ToolbarButton::new("Next")
                .tag(UI_DESIGNER_TAG_SM_TR_NEXT)
                .tooltip("Select next transition edge"),
        )
        .on_click(|| {
            graph.selected_transition_idx =
                (!graph.transitions.is_empty()).then_some((idx + 1) % graph.transitions.len());
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_single_transition_controls(
    col: &mut UiScope<'_>,
    idx: usize,
    duration_sec: f32,
    easing: ae_uidesign::UiEasing,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_transition_header(col, idx, graph, notifier);
    col.prop_f32_val("Duration", duration_sec, 0.0..=5.0, 0.01, |v| {
        graph.set_transition_duration(idx, v).ok();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    col.add(
        ToolbarButton::from_args(format_args!(
            "Easing: {}",
            UiAnimCurvePreset::from_easing(easing).label()
        ))
        .tag(UI_DESIGNER_TAG_SM_TR_EASING)
        .tooltip("Cycle easing curve on selected transition edge"),
    )
    .on_click(|| {
        graph.cycle_selected_transition_easing();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_transition_controls(
    col: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    graph
        .selected_transition_idx
        .and_then(|idx| {
            graph
                .transitions
                .get(idx)
                .map(|tr| (idx, tr.duration_sec, tr.easing))
        })
        .into_iter()
        .for_each(|(idx, dur, easing)| {
            emit_single_transition_controls(col, idx, dur, easing, graph, notifier)
        });
}

/// Renders the selected node snapshot & transition inspector beside the State Machine canvas.
pub(super) fn emit_sm_inspector(
    row: &mut UiScope<'_>,
    graph: &mut UiStateMachineGraph,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named("UiSmInspector", inspector_style(), |col| {
        col.scroll_area(
            "UiSmInspectorScroll",
            super::super::tags::UI_DESIGNER_TAG_SM_INSPECTOR_SCROLL,
            None,
            |s| {
                emit_node_snapshot_controls(s, graph, notifier);
                s.divider_themed();
                emit_transition_controls(s, graph, notifier);
            },
        );
    });
}
