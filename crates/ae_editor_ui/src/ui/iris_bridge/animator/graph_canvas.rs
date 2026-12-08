// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator State-Machine Node Graph Canvas (`PanZoomViewport`)
//!
//! Renders interactive state nodes, `AnyState`, `Entry`, `Exit`, `SubStateMachine` cards,
//! parallel-offset bidirectional transition arrows, `Mute`/`Solo`/diagnostic badges, rubber-band
//! `box_select` multi-node selection, Play Auto Live Link highlights, and `F` bounds framing
//! completely free of production `let` statements.

use super::graph_edges::{render_transition_edge, state_center_by_guid};
use super::types::{
    ANIMATOR_TAG_BOX_SELECT, ANIMATOR_TAG_CANVAS, ANIMATOR_TAG_VIEWPORT, AnimatorPanelState,
    AnimatorSelection, indexed_tag,
};
use crate::ui::panel_layout::PanelId;
use ae_animator::{
    DiagnosticSeverity, StableMachineId, StableNodeId, StateMachineAsset, StateMotionAsset,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

pub(super) const NODE_WIDTH: f32 = 164.0;
pub(super) const NODE_HEIGHT: f32 = 60.0;
pub(super) const HUB_WIDTH: f32 = 112.0;
pub(super) const HUB_HEIGHT: f32 = 42.0;
const GRAPH_VIRTUAL_SIZE: Size = Size::new(2000.0, 1400.0);
pub(super) const ANY_STATE_POS: [f32; 2] = [80.0, 80.0];
pub(super) const ENTRY_POS: [f32; 2] = [80.0, 230.0];
pub(super) const EXIT_POS: [f32; 2] = [760.0, 230.0];

#[derive(Clone, Copy)]
pub(super) struct LiveGraphPlayState {
    pub(super) active_state_guid: Option<StableNodeId>,
    pub(super) active_norm_time: f32,
    pub(super) transition_progress: Option<f32>,
    pub(super) transition_target_guid: Option<StableNodeId>,
}

impl LiveGraphPlayState {
    fn from_animator(
        doc: &GraphCanvasDoc<'_>,
        live_anim: Option<&ae_plugin_api::Animator>,
        is_editing: bool,
        machine_guid: StableMachineId,
    ) -> Self {
        if is_editing || !doc.play_live_link {
            return Self {
                active_state_guid: None,
                active_norm_time: 0.0,
                transition_progress: None,
                transition_target_guid: None,
            };
        }
        live_anim
            .and_then(|anim| anim.runtime.as_ref())
            .and_then(|rt| rt.layers.get(doc.selected_layer_idx))
            .and_then(|layer_rt| {
                layer_rt
                    .stack
                    .iter()
                    .find(|frame| {
                        doc.compiled
                            .state_machines
                            .get(frame.machine_id.0 as usize)
                            .is_some_and(|cm| cm.guid == machine_guid)
                    })
                    .map(|frame| Self {
                        active_state_guid: doc
                            .compiled
                            .state_machines
                            .get(frame.machine_id.0 as usize)
                            .and_then(|cm| cm.states.get(frame.state_id.0 as usize))
                            .map(|cs| cs.guid),
                        active_norm_time: frame.normalized_time,
                        transition_progress: layer_rt
                            .transition
                            .as_ref()
                            .filter(|tr| tr.duration > 0.001)
                            .map(|tr| (tr.elapsed / tr.duration).clamp(0.0, 1.0)),
                        transition_target_guid: layer_rt.transition.as_ref().and_then(|tr| {
                            doc.compiled
                                .state_machines
                                .get(frame.machine_id.0 as usize)
                                .and_then(|cm| cm.states.get(tr.target_state.0 as usize))
                                .map(|cs| cs.guid)
                        }),
                    })
            })
            .unwrap_or(Self {
                active_state_guid: None,
                active_norm_time: 0.0,
                transition_progress: None,
                transition_target_guid: None,
            })
    }
}

pub(super) struct GraphCanvasDoc<'a> {
    pub(super) controller: &'a mut ae_animator::AnimatorControllerAsset,
    pub(super) compiled: &'a ae_animator::CompiledAnimatorController,
    pub(super) diagnostics: &'a [ae_animator::CompileDiagnostic],
    pub(super) selection: &'a mut AnimatorSelection,
    pub(super) machine_stack: &'a mut Vec<StableMachineId>,
    pub(super) active_blend2d_state: &'a mut Option<StableNodeId>,
    pub(super) selected_layer_idx: usize,
    pub(super) play_live_link: bool,
}

impl GraphCanvasDoc<'_> {
    fn current_machine_guid(&self) -> Option<StableMachineId> {
        self.machine_stack.last().copied().or_else(|| {
            self.controller
                .layers
                .get(self.selected_layer_idx)
                .map(|l| l.root_machine_guid)
        })
    }

    fn current_machine(&self) -> Option<&StateMachineAsset> {
        self.current_machine_guid()
            .and_then(|mg| self.controller.state_machines.iter().find(|m| m.guid == mg))
    }
}

/// Renders the interactive Animator state-machine node graph inside [`UiScope::pan_zoom_viewport`].
pub fn build_animator_graph_canvas(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if scope.shortcut_char_pressed('f') {
        state.pending_frame_selected = true;
    }

    if state.pending_frame_selected || state.pending_frame_all {
        apply_frame_bounds(scope, state);
        state.pending_frame_selected = false;
        state.pending_frame_all = false;
    }

    render_graph_viewport_split(
        scope,
        &mut state.graph_cam,
        &mut state.box_select_anchor,
        &mut GraphCanvasDoc {
            controller: &mut state.controller,
            compiled: &state.compiled,
            diagnostics: &state.diagnostics,
            selection: &mut state.selection,
            machine_stack: &mut state.machine_stack,
            active_blend2d_state: &mut state.active_blend2d_state,
            selected_layer_idx: state.selected_layer_idx,
            play_live_link: state.play_live_link,
        },
        live_anim,
        is_editing,
        notifier,
    );
}

fn render_graph_viewport_split(
    scope: &mut UiScope<'_>,
    cam: &mut super::types::GraphCameraState,
    box_select_anchor: &mut Option<[f32; 2]>,
    doc: &mut GraphCanvasDoc<'_>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope
        .pan_zoom_viewport(
            PanZoomSpec::new(
                ANIMATOR_TAG_VIEWPORT,
                ANIMATOR_TAG_CANVAS,
                GRAPH_VIRTUAL_SIZE,
                &mut cam.zoom,
                &mut cam.pan,
            )
            .with_names("AnimatorGraphViewport", "AnimatorGraphCanvas")
            .grid(true, 48.0)
            .show_dimensions_badge(false),
            |pz| {
                pz.box_select(BoxSelectSpec::new(
                    ANIMATOR_TAG_BOX_SELECT,
                    box_select_anchor,
                ))
                .on_selection_end(|rect| {
                    apply_marquee_box_selection(
                        doc.controller,
                        doc.current_machine_guid(),
                        doc.selection,
                        rect,
                        notifier,
                    );
                })
                .on_empty_click(|| {
                    *doc.selection = AnimatorSelection::None;
                    notifier.tag_redraw(PanelId::Animator);
                });

                render_active_machine_into_pz(pz, doc, live_anim, is_editing, notifier);
            },
        )
        .on_view_changed(|| notifier.tag_redraw(PanelId::Animator));
}

fn apply_frame_bounds(scope: &UiScope<'_>, state: &mut AnimatorPanelState) {
    state
        .current_machine()
        .and_then(|machine| compute_machine_frame_bounds(state, machine))
        .into_iter()
        .for_each(|bounds| {
            apply_computed_fit(
                state,
                PanZoomTransform::fit_bounds(
                    scope
                        .resolve_anchor_rect(ANIMATOR_TAG_VIEWPORT)
                        .filter(|r| r.width > 10.0 && r.height > 10.0)
                        .unwrap_or_else(|| Rect::new(0.0, 0.0, 800.0, 500.0)),
                    GRAPH_VIRTUAL_SIZE,
                    32.0,
                    bounds,
                    60.0,
                    0.25,
                    2.5,
                ),
            );
        });
}

fn apply_computed_fit(state: &mut AnimatorPanelState, fitted: (f32, [f32; 2])) {
    state.graph_cam.zoom = fitted.0;
    state.graph_cam.pan = fitted.1;
}

fn compute_machine_frame_bounds(
    state: &AnimatorPanelState,
    machine: &StateMachineAsset,
) -> Option<[f32; 4]> {
    match (&state.selection, state.pending_frame_all) {
        (AnimatorSelection::Nodes(selected), false) if !selected.is_empty() => machine
            .states
            .iter()
            .filter(|s| selected.contains(&s.guid))
            .fold(None, |acc: Option<[f32; 4]>, s| {
                Some(union_node_bounds(acc, s.editor_pos))
            }),
        _ => machine
            .states
            .iter()
            .fold(None, |acc, s| Some(union_node_bounds(acc, s.editor_pos))),
    }
}

fn union_node_bounds(acc: Option<[f32; 4]>, pos: [f32; 2]) -> [f32; 4] {
    match acc {
        None => [pos[0], pos[1], pos[0] + NODE_WIDTH, pos[1] + NODE_HEIGHT],
        Some(b) => [
            b[0].min(pos[0]),
            b[1].min(pos[1]),
            b[2].max(pos[0] + NODE_WIDTH),
            b[3].max(pos[1] + NODE_HEIGHT),
        ],
    }
}

fn apply_marquee_box_selection(
    controller: &ae_animator::AnimatorControllerAsset,
    machine_guid: Option<StableMachineId>,
    selection: &mut AnimatorSelection,
    marquee: [f32; 4],
    notifier: &mut DeferredNotifier<PanelId>,
) {
    machine_guid
        .and_then(|mg| controller.state_machines.iter().find(|m| m.guid == mg))
        .map(|machine| {
            machine
                .states
                .iter()
                .filter(|s| {
                    rects_overlap_virtual(
                        marquee,
                        [
                            s.editor_pos[0],
                            s.editor_pos[1],
                            s.editor_pos[0] + NODE_WIDTH,
                            s.editor_pos[1] + NODE_HEIGHT,
                        ],
                    )
                })
                .map(|s| s.guid)
                .collect::<Vec<_>>()
        })
        .into_iter()
        .for_each(|selected| {
            *selection = AnimatorSelection::Nodes(selected);
            notifier.tag_redraw(PanelId::Animator);
        });
}

fn render_active_machine_into_pz(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    doc.current_machine()
        .cloned()
        .into_iter()
        .for_each(|machine| {
            render_machine_contents(pz, doc, &machine, live_anim, is_editing, notifier);
        });
}

fn render_machine_contents(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    render_entry_arrow(pz, machine);
    render_hub_boxes(pz, machine);

    (0..machine.transitions.len()).for_each(|idx| {
        render_transition_edge(
            pz,
            doc,
            machine,
            idx,
            LiveGraphPlayState::from_animator(doc, live_anim, is_editing, machine.guid),
            notifier,
        );
    });

    (0..machine.states.len()).for_each(|idx| {
        render_state_card(
            pz,
            doc,
            machine,
            idx,
            LiveGraphPlayState::from_animator(doc, live_anim, is_editing, machine.guid),
            notifier,
        );
    });
}

fn render_entry_arrow(pz: &mut PanZoomScope<'_, '_>, machine: &StateMachineAsset) {
    machine
        .entry_state_guid
        .and_then(|g| state_center_by_guid(machine, g))
        .into_iter()
        .for_each(|entry_pos| {
            pz.draw_transition_arrow(
                TransitionArrowSpec::new(
                    indexed_tag("animator.entry.arrow", machine.guid.0),
                    [
                        ENTRY_POS[0] + HUB_WIDTH * 0.5,
                        ENTRY_POS[1] + HUB_HEIGHT * 0.5,
                    ],
                    entry_pos,
                )
                .colors(
                    Color::rgba(0.25, 0.85, 0.45, 0.85),
                    Color::rgba(0.35, 0.95, 0.55, 1.0),
                    false,
                ),
            );
        });
}

fn draw_hub_card(
    pz: &mut PanZoomScope<'_, '_>,
    name: &'static str,
    tag: u64,
    pos: [f32; 2],
    label: &str,
    fill: Color,
    border: Color,
) {
    pz.draw_filled_rect_virtual(
        [pos[0], pos[1], pos[0] + HUB_WIDTH, pos[1] + HUB_HEIGHT],
        fill,
        Some(border),
        1.5,
        6.0,
    );
    pz.draw_text_virtual(
        Point::new(pos[0] + HUB_WIDTH * 0.5, pos[1] + HUB_HEIGHT * 0.34),
        label,
        11.0,
        Color::WHITE,
        TextAlign::Center,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        name,
        tag,
        [pos[0], pos[1], pos[0] + HUB_WIDTH, pos[1] + HUB_HEIGHT],
        false,
    ));
}

fn render_hub_boxes(pz: &mut PanZoomScope<'_, '_>, machine: &StateMachineAsset) {
    draw_hub_card(
        pz,
        "AnyStateHub",
        indexed_tag("animator.hub.anystate", machine.guid.0),
        ANY_STATE_POS,
        "Any State",
        Color::rgba(0.10, 0.34, 0.42, 0.88),
        Color::rgba(0.20, 0.82, 0.95, 0.85),
    );
    draw_hub_card(
        pz,
        "EntryHub",
        indexed_tag("animator.hub.entry", machine.guid.0),
        ENTRY_POS,
        "Entry",
        Color::rgba(0.11, 0.32, 0.18, 0.88),
        Color::rgba(0.25, 0.88, 0.48, 0.85),
    );
    draw_hub_card(
        pz,
        "ExitHub",
        indexed_tag("animator.hub.exit", machine.guid.0),
        EXIT_POS,
        "Exit",
        Color::rgba(0.34, 0.14, 0.16, 0.88),
        Color::rgba(0.92, 0.36, 0.36, 0.85),
    );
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

fn render_state_card(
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
        state_card_fill(machine, idx, live),
        Some(state_card_border(
            doc.selection,
            machine,
            idx,
            live,
            node_diagnostic_severity(doc, machine.states[idx].guid),
        )),
        if live.active_state_guid == Some(machine.states[idx].guid) {
            2.5
        } else {
            1.6
        },
        6.0,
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
        Color::WHITE,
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
                machine.guid,
                machine.states[idx].guid,
                delta,
                notifier,
            );
        });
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
        matches!(selection, AnimatorSelection::Nodes(v) if v.contains(&machine.states[idx].guid)),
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

fn state_card_fill(machine: &StateMachineAsset, idx: usize, live: LiveGraphPlayState) -> Color {
    if live.active_state_guid == Some(machine.states[idx].guid) {
        Color::rgba(0.10, 0.30, 0.24, 0.94)
    } else if matches!(
        machine.states[idx].motion,
        StateMotionAsset::SubStateMachine(_)
    ) {
        Color::rgba(0.18, 0.16, 0.28, 0.92)
    } else if machine.entry_state_guid == Some(machine.states[idx].guid) {
        Color::rgba(0.24, 0.19, 0.12, 0.92)
    } else {
        Color::rgba(0.12, 0.14, 0.19, 0.92)
    }
}

fn state_card_border(
    selection: &AnimatorSelection,
    machine: &StateMachineAsset,
    idx: usize,
    live: LiveGraphPlayState,
    diag: Option<DiagnosticSeverity>,
) -> Color {
    if matches!(selection, AnimatorSelection::Nodes(v) if v.contains(&machine.states[idx].guid)) {
        Color::rgba(0.24, 0.85, 1.0, 1.0)
    } else if diag.is_some() {
        Color::rgba(1.0, 0.78, 0.18, 0.98)
    } else if live.active_state_guid == Some(machine.states[idx].guid) {
        Color::rgba(0.20, 0.95, 0.58, 1.0)
    } else {
        Color::rgba(0.32, 0.38, 0.48, 0.85)
    }
}

fn apply_state_node_drag(
    controller: &mut ae_animator::AnimatorControllerAsset,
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
        .and_then(|machine| machine.states.iter_mut().find(|n| n.guid == node_guid))
        .into_iter()
        .for_each(|s| {
            s.editor_pos[0] = (s.editor_pos[0] + delta_virtual.x).clamp(0.0, 1820.0);
            s.editor_pos[1] = (s.editor_pos[1] + delta_virtual.y).clamp(0.0, 1320.0);
            notifier.tag_redraw(PanelId::Animator);
        });
}