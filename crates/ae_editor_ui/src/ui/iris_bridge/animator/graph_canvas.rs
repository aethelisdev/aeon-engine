// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator State-Machine Node Graph Canvas (`PanZoomViewport`)
//!
//! Coordinates viewport camera transforms, rubber-band `box_select`, `F` bounds framing, entry
//! arrow routing, and delegates hub/state node cards (`graph_nodes`) and transition edges
//! (`graph_edges`) cleanly without production `let` statements.

use super::graph_edges::{render_transition_edge, state_center_by_guid};
use super::graph_nodes::{render_hub_boxes, render_state_card};
use super::types::{
    ANIMATOR_TAG_BOX_SELECT, ANIMATOR_TAG_CANVAS, ANIMATOR_TAG_VIEWPORT, AnimatorPanelState,
    AnimatorSelection, MachineHubLayout, indexed_tag,
};
use crate::ui::panel_layout::PanelId;
use ae_animator::{StableMachineId, StableNodeId, StateMachineAsset};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use std::collections::HashMap;

pub(super) const NODE_WIDTH: f32 = 164.0;
pub(super) const NODE_HEIGHT: f32 = 58.0;
pub(super) const HUB_WIDTH: f32 = 112.0;
pub(super) const HUB_HEIGHT: f32 = 40.0;
const GRAPH_VIRTUAL_SIZE: Size = Size::new(2000.0, 1400.0);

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
    pub(super) hub_layouts: &'a mut HashMap<StableMachineId, MachineHubLayout>,
    pub(super) selected_layer_idx: usize,
    pub(super) play_live_link: bool,
    pub(super) theme: Theme,
}

impl GraphCanvasDoc<'_> {
    pub(super) fn current_machine_guid(&self) -> Option<StableMachineId> {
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

    pub(super) fn hubs_for(&self, machine_guid: StableMachineId) -> MachineHubLayout {
        self.hub_layouts
            .get(&machine_guid)
            .copied()
            .unwrap_or_default()
    }
}

/// Renders the interactive Animator state-machine node graph inside [`UiScope::pan_zoom_viewport`].
pub fn build_animator_graph_canvas(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &mut ActionBus<crate::ui::types::EngineUiAction>,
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

    scope.container_named(
        "AnimatorGraphColumn",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .min_width(180.0)
            .min_height(0.0),
        |col| {
            super::toolbar::render_graph_sub_toolbar(col, state, action_bus, notifier);
            render_graph_viewport_split(
                col,
                &mut state.graph_cam,
                &mut state.box_select_anchor,
                &mut GraphCanvasDoc {
                    controller: &mut state.controller,
                    compiled: &state.compiled,
                    diagnostics: &state.diagnostics,
                    selection: &mut state.selection,
                    machine_stack: &mut state.machine_stack,
                    active_blend2d_state: &mut state.active_blend2d_state,
                    hub_layouts: &mut state.hub_layouts,
                    selected_layer_idx: state.selected_layer_idx,
                    play_live_link: state.play_live_link,
                    theme: col.theme(),
                },
                live_anim,
                is_editing,
                notifier,
            );
        },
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
            .themed(&doc.theme)
            .grid(true, 48.0)
            .show_dimensions_badge(false),
            |pz| {
                pz.box_select(
                    BoxSelectSpec::new(ANIMATOR_TAG_BOX_SELECT, box_select_anchor)
                        .themed(&doc.theme),
                )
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
                Some(union_rect_bounds(
                    acc,
                    s.editor_pos,
                    NODE_WIDTH,
                    NODE_HEIGHT,
                ))
            }),
        (AnimatorSelection::Hub { machine_guid, kind }, false) if *machine_guid == machine.guid => {
            Some(union_rect_bounds(
                None,
                state.hub_layout(machine.guid).pos(*kind),
                HUB_WIDTH,
                HUB_HEIGHT,
            ))
        }
        _ => [
            state.hub_layout(machine.guid).any_state_pos,
            state.hub_layout(machine.guid).entry_pos,
            state.hub_layout(machine.guid).exit_pos,
        ]
        .into_iter()
        .fold(
            machine.states.iter().fold(None, |acc, s| {
                Some(union_rect_bounds(
                    acc,
                    s.editor_pos,
                    NODE_WIDTH,
                    NODE_HEIGHT,
                ))
            }),
            |acc, hpos| Some(union_rect_bounds(acc, hpos, HUB_WIDTH, HUB_HEIGHT)),
        ),
    }
}

fn union_rect_bounds(acc: Option<[f32; 4]>, pos: [f32; 2], w: f32, h: f32) -> [f32; 4] {
    match acc {
        None => [pos[0], pos[1], pos[0] + w, pos[1] + h],
        Some(b) => [
            b[0].min(pos[0]),
            b[1].min(pos[1]),
            b[2].max(pos[0] + w),
            b[3].max(pos[1] + h),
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
    render_entry_arrow(pz, doc, machine);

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

    render_hub_boxes(pz, doc, machine, notifier);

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

fn render_entry_arrow(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
) {
    machine
        .entry_state_guid
        .and_then(|g| state_center_by_guid(machine, g))
        .into_iter()
        .for_each(|entry_pos| {
            pz.draw_transition_arrow(
                TransitionArrowSpec::new(
                    indexed_tag("animator.entry.arrow", machine.guid.0),
                    [
                        doc.hubs_for(machine.guid).entry_pos[0] + HUB_WIDTH * 0.5,
                        doc.hubs_for(machine.guid).entry_pos[1] + HUB_HEIGHT * 0.5,
                    ],
                    entry_pos,
                )
                .colors(
                    doc.theme.success,
                    Color::rgba(
                        doc.theme.success.r,
                        doc.theme.success.g,
                        doc.theme.success.b,
                        1.0,
                    ),
                    false,
                ),
            );
        });
}
