// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Graph Hub & State Node Cards (`graph_nodes`)
//!
//! Renders freely movable `AnyState`, `Entry`, `Exit`, `State`, `SubStateMachine`, and
//! `PoseGraph` cards themed cleanly via [`Theme`], group marquee dragging, and Play progress bars
//! without production `let` statements.

use super::graph_canvas::{
    GraphCanvasDoc, HUB_HEIGHT, HUB_WIDTH, LiveGraphPlayState, NODE_HEIGHT, NODE_WIDTH,
};
use super::types::{AnimatorSelection, MachineHubKind, MachineHubLayout, indexed_tag};
use crate::ui::panel_layout::PanelId;
use ae_animator::{
    DiagnosticSeverity, StableMachineId, StableNodeId, StateMachineAsset, StateMotionAsset,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct HubCardSpec {
    kind: MachineHubKind,
    name: &'static str,
    tag_salt: &'static str,
    label: &'static str,
    fill: Color,
    accent: Color,
    pos: [f32; 2],
    selected: bool,
    machine_guid: StableMachineId,
}

fn render_hub_card(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    notifier: &mut DeferredNotifier<PanelId>,
    hub: HubCardSpec,
) {
    pz.draw_filled_rect_virtual(
        [
            hub.pos[0],
            hub.pos[1],
            hub.pos[0] + HUB_WIDTH,
            hub.pos[1] + HUB_HEIGHT,
        ],
        hub.fill,
        Some(if hub.selected {
            doc.theme.accent
        } else {
            hub.accent
        }),
        if hub.selected { 2.0 } else { 1.4 },
        5.0,
    );
    pz.draw_filled_rect_virtual(
        [
            hub.pos[0],
            hub.pos[1],
            hub.pos[0] + 4.0,
            hub.pos[1] + HUB_HEIGHT,
        ],
        hub.accent,
        None,
        0.0,
        2.0,
    );
    pz.draw_text_virtual(
        Point::new(hub.pos[0] + HUB_WIDTH * 0.5, hub.pos[1] + HUB_HEIGHT * 0.34),
        hub.label,
        11.0,
        doc.theme.text_primary,
        TextAlign::Center,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        hub.name,
        indexed_tag(hub.tag_salt, hub.machine_guid.0),
        [
            hub.pos[0],
            hub.pos[1],
            hub.pos[0] + HUB_WIDTH,
            hub.pos[1] + HUB_HEIGHT,
        ],
        hub.selected,
    ))
    .on_click(|| {
        *doc.selection = AnimatorSelection::Hub {
            machine_guid: hub.machine_guid,
            kind: hub.kind,
        };
        notifier.tag_redraw(PanelId::Animator);
    })
    .on_drag_virtual(|delta| {
        apply_hub_drag(doc.hub_layouts, hub.machine_guid, hub.kind, delta, notifier);
    });
}

/// Renders freely movable `AnyState`, `Entry`, and `Exit` hub cards onto `pz`.
pub(super) fn render_hub_boxes(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    [
        (
            MachineHubKind::AnyState,
            "AnyStateHub",
            "animator.hub.anystate",
            "Any State",
            tint_surface(doc.theme.card_bg, doc.theme.info, 0.16),
            doc.theme.info,
        ),
        (
            MachineHubKind::Entry,
            "EntryHub",
            "animator.hub.entry",
            "Entry",
            tint_surface(doc.theme.card_bg, doc.theme.success, 0.22),
            doc.theme.success,
        ),
        (
            MachineHubKind::Exit,
            "ExitHub",
            "animator.hub.exit",
            "Exit",
            tint_surface(doc.theme.card_bg, doc.theme.danger, 0.22),
            doc.theme.danger,
        ),
    ]
    .into_iter()
    .for_each(|(kind, name, tag_salt, label, fill, accent)| {
        render_hub_card(
            pz,
            doc,
            notifier,
            HubCardSpec {
                kind,
                name,
                tag_salt,
                label,
                fill,
                accent,
                pos: doc.hubs_for(machine.guid).pos(kind),
                selected: *doc.selection
                    == (AnimatorSelection::Hub {
                        machine_guid: machine.guid,
                        kind,
                    }),
                machine_guid: machine.guid,
            },
        );
    });
}

fn node_diagnostic_severity(
    doc: &GraphCanvasDoc<'_>,
    node_guid: StableNodeId,
) -> Option<DiagnosticSeverity> {
    doc.diagnostics
        .iter()
        .find(|d| d.location.node_guid == Some(node_guid))
        .map(|d| d.severity)
}

/// Renders one movable state/sub-machine/pose-graph card with semantic accent stripe and live bar.
pub(super) fn render_state_card(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pz.draw_filled_rect_virtual(
        [
            machine.states[idx].editor_pos[0],
            machine.states[idx].editor_pos[1],
            machine.states[idx].editor_pos[0] + NODE_WIDTH,
            machine.states[idx].editor_pos[1] + NODE_HEIGHT,
        ],
        state_card_fill(doc.theme, machine, idx, live),
        Some(state_card_border(
            doc.theme,
            doc.selection,
            machine,
            idx,
            live,
            node_diagnostic_severity(doc, machine.states[idx].guid),
        )),
        if live.active_state_guid == Some(machine.states[idx].guid)
            || is_state_selected(doc.selection, machine.states[idx].guid)
        {
            2.0
        } else {
            1.4
        },
        5.0,
    );
    pz.draw_filled_rect_virtual(
        [
            machine.states[idx].editor_pos[0],
            machine.states[idx].editor_pos[1],
            machine.states[idx].editor_pos[0] + 4.0,
            machine.states[idx].editor_pos[1] + NODE_HEIGHT,
        ],
        state_card_accent(doc.theme, machine, idx, live),
        None,
        0.0,
        2.0,
    );
    pz.when_active_progress(
        live.active_state_guid == Some(machine.states[idx].guid),
        machine.states[idx].editor_pos,
        live.active_norm_time,
        doc.theme.success,
    );
    pz.draw_text_virtual(
        Point::new(
            machine.states[idx].editor_pos[0] + NODE_WIDTH * 0.5,
            machine.states[idx].editor_pos[1] + NODE_HEIGHT * 0.36,
        ),
        format_state_card_label(
            machine,
            idx,
            live,
            node_diagnostic_severity(doc, machine.states[idx].guid),
        )
        .as_str(),
        11.0,
        doc.theme.text_primary,
        TextAlign::Center,
    );
    pz.draggable_box(build_state_box_spec(doc.selection, machine, idx))
        .on_click(|| {
            match machine.states[idx].motion {
                StateMotionAsset::SubStateMachine(sub_guid)
                    if *doc.selection
                        == AnimatorSelection::Nodes(vec![machine.states[idx].guid]) =>
                {
                    doc.machine_stack.push(sub_guid);
                    *doc.selection = AnimatorSelection::None;
                }
                _ => {
                    *doc.selection = AnimatorSelection::Nodes(vec![machine.states[idx].guid]);
                    if matches!(
                        machine.states[idx].motion,
                        StateMotionAsset::BlendTree2D { .. }
                    ) {
                        *doc.active_blend2d_state = Some(machine.states[idx].guid);
                    }
                }
            }
            notifier.tag_redraw(PanelId::Animator);
        })
        .on_drag_virtual(|delta| {
            apply_state_node_drag(
                doc.controller,
                doc.selection,
                machine.guid,
                machine.states[idx].guid,
                delta,
                notifier,
            );
        });
}

trait PanZoomProgressExt {
    fn when_active_progress(&mut self, active: bool, pos: [f32; 2], norm_t: f32, color: Color);
}

impl PanZoomProgressExt for PanZoomScope<'_, '_> {
    fn when_active_progress(&mut self, active: bool, pos: [f32; 2], norm_t: f32, color: Color) {
        if active {
            self.draw_filled_rect_virtual(
                [
                    pos[0] + 4.0,
                    pos[1] + NODE_HEIGHT - 4.0,
                    pos[0] + 4.0 + (NODE_WIDTH - 4.0) * norm_t.clamp(0.0, 1.0),
                    pos[1] + NODE_HEIGHT,
                ],
                color,
                None,
                0.0,
                1.0,
            );
        }
    }
}

fn is_state_selected(selection: &AnimatorSelection, guid: StableNodeId) -> bool {
    matches!(selection, AnimatorSelection::Nodes(v) if v.contains(&guid))
}

fn build_state_box_spec(
    selection: &AnimatorSelection,
    machine: &StateMachineAsset,
    idx: usize,
) -> PanZoomBoxSpec {
    PanZoomBoxSpec::new(
        "AnimatorStateNode",
        indexed_tag("animator.state.node", machine.states[idx].guid.0),
        [
            machine.states[idx].editor_pos[0],
            machine.states[idx].editor_pos[1],
            machine.states[idx].editor_pos[0] + NODE_WIDTH,
            machine.states[idx].editor_pos[1] + NODE_HEIGHT,
        ],
        is_state_selected(selection, machine.states[idx].guid),
    )
}

fn format_state_card_label(
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
    diag: Option<DiagnosticSeverity>,
) -> String {
    format!(
        "{}{}{}{}{}",
        if diag.is_some() { "⚠ " } else { "" },
        machine.states[idx].name,
        match machine.states[idx].motion {
            StateMotionAsset::Clip(_) => "",
            StateMotionAsset::BlendTree1D { .. } => " [1D]",
            StateMotionAsset::BlendTree2D { .. } => " [2D]",
            StateMotionAsset::BlendTreeDirect { .. } => " [Dir]",
            StateMotionAsset::SubStateMachine(_) => " [SubFSM]",
            StateMotionAsset::PoseGraph { .. } => " [Graph]",
        },
        if machine.entry_state_guid == Some(machine.states[idx].guid) {
            " ★"
        } else {
            ""
        },
        if live.active_state_guid == Some(machine.states[idx].guid) {
            format!(" ({:.0}%)", live.active_norm_time * 100.0)
        } else {
            String::new()
        }
    )
}

#[inline]
pub(super) fn tint_surface(base: Color, tint: Color, amount: f32) -> Color {
    Color::rgba(
        base.r + (tint.r - base.r) * amount,
        base.g + (tint.g - base.g) * amount,
        base.b + (tint.b - base.b) * amount,
        0.95,
    )
}

fn state_card_accent(
    theme: Theme,
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
) -> Color {
    if live.active_state_guid == Some(machine.states[idx].guid) {
        theme.success
    } else if machine.entry_state_guid == Some(machine.states[idx].guid) {
        theme.warning
    } else if matches!(
        machine.states[idx].motion,
        StateMotionAsset::SubStateMachine(_) | StateMotionAsset::PoseGraph { .. }
    ) {
        theme.accent
    } else {
        theme.card_border
    }
}

fn state_card_fill(
    theme: Theme,
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
) -> Color {
    if live.active_state_guid == Some(machine.states[idx].guid) {
        tint_surface(theme.card_bg, theme.success, 0.18)
    } else if matches!(
        machine.states[idx].motion,
        StateMotionAsset::SubStateMachine(_)
    ) {
        theme.card_header_bg
    } else if machine.entry_state_guid == Some(machine.states[idx].guid) {
        tint_surface(theme.card_bg, theme.warning, 0.16)
    } else {
        theme.card_bg
    }
}

fn state_card_border(
    theme: Theme,
    selection: &AnimatorSelection,
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
    diag: Option<DiagnosticSeverity>,
) -> Color {
    if is_state_selected(selection, machine.states[idx].guid) {
        theme.accent
    } else if diag.is_some() {
        theme.warning
    } else if live.active_state_guid == Some(machine.states[idx].guid) {
        theme.success
    } else if machine.entry_state_guid == Some(machine.states[idx].guid) {
        Color::rgba(theme.warning.r, theme.warning.g, theme.warning.b, 0.72)
    } else {
        theme.card_border
    }
}

fn shift_hub_slot(slot: &mut [f32; 2], delta: Point) {
    slot[0] = (slot[0] + delta.x).clamp(0.0, 1870.0);
    slot[1] = (slot[1] + delta.y).clamp(0.0, 1340.0);
}

fn apply_hub_drag(
    hub_layouts: &mut HashMap<StableMachineId, MachineHubLayout>,
    machine_guid: StableMachineId,
    kind: MachineHubKind,
    delta_virtual: Point,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if delta_virtual.x.abs() <= f32::EPSILON && delta_virtual.y.abs() <= f32::EPSILON {
        return;
    }
    shift_hub_slot(
        hub_layouts.entry(machine_guid).or_default().pos_mut(kind),
        delta_virtual,
    );
    notifier.tag_redraw(PanelId::Animator);
}

fn apply_state_node_drag(
    controller: &mut ae_animator::AnimatorControllerAsset,
    selection: &AnimatorSelection,
    machine_guid: StableMachineId,
    node_guid: StableNodeId,
    delta_virtual: Point,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if delta_virtual.x.abs() <= f32::EPSILON && delta_virtual.y.abs() <= f32::EPSILON {
        return;
    }
    controller
        .state_machines
        .iter_mut()
        .find(|m| m.guid == machine_guid)
        .into_iter()
        .for_each(|machine| {
            machine
                .states
                .iter_mut()
                .filter(|s| {
                    s.guid == node_guid
                        || matches!(selection, AnimatorSelection::Nodes(v) if v.contains(&node_guid) && v.contains(&s.guid))
                })
                .for_each(|s| {
                    s.editor_pos[0] = (s.editor_pos[0] + delta_virtual.x).clamp(0.0, 1820.0);
                    s.editor_pos[1] = (s.editor_pos[1] + delta_virtual.y).clamp(0.0, 1320.0);
                });
            notifier.tag_redraw(PanelId::Animator);
        });
}
