// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Studio Top Toolbar & Breadcrumb Navigation
//!
//! Renders sub-view tabs (`Graph`, `2D Blend`, `Overrides`, `Rig/Mask`), hierarchical
//! `SubStateMachine` breadcrumb pills, node creation actions, `Frame (F)` focus control,
//! Play Auto Live Link toggle, and compiler diagnostic status without `let` statements.

use super::types::{
    AnimatorPanelState, AnimatorSelection, AnimatorSubView, AnimatorUiAction, indexed_tag,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::{
    BlendPoint2DAsset, StableClipId, StableMachineId, StableNodeId, StateAsset, StateMachineAsset,
    StateMotionAsset,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const SUBVIEW_TABS: [(AnimatorSubView, &str); 4] = [
    (AnimatorSubView::StateGraph, "Graph"),
    (AnimatorSubView::BlendSpace2D, "2D Blend"),
    (AnimatorSubView::Overrides, "Overrides"),
    (AnimatorSubView::RigAndMasks, "Rig & Masks"),
];

/// Emits the top Animator toolbar and sub-state-machine breadcrumb strip cleanly without `let`.
pub fn build_animator_toolbar(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    _action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "AnimatorToolbar",
        Style::new()
            .height(32.0)
            .flex_shrink(0.0)
            .flex_row()
            .align_items(AlignItems::Center)
            .padding_insets(Insets::new(3.0, 6.0, 3.0, 6.0))
            .gap(4.0)
            .background(scope.theme().toolbar_bg)
            .border(1.0, scope.theme().divider),
        WidgetRole::Default,
        indexed_tag("animator.toolbar", 1),
        |tb| {
            SUBVIEW_TABS
                .iter()
                .enumerate()
                .for_each(|(idx, &(view, label))| {
                    tb.add(
                        ToolbarButton::new(label)
                            .active(state.active_view == view)
                            .tag(indexed_tag("animator.tab", idx as u64))
                            .tooltip("Switch Animator workspace tab"),
                    )
                    .on_click(|| {
                        state.active_view = view;
                        notifier.tag_redraw(PanelId::Animator);
                    });
                });

            tb.empty_box(Style::new().flex_grow(1.0));

            tb.when(state.active_view == AnimatorSubView::StateGraph, |g_tb| {
                g_tb.add(
                    ToolbarButton::new("Layers")
                        .active(state.show_layers_panel)
                        .tag(indexed_tag("animator.toolbar.layers", 1))
                        .tooltip("Toggle Layers & Parameters sidebar"),
                )
                .on_click(|| {
                    state.show_layers_panel = !state.show_layers_panel;
                    notifier.tag_redraw(PanelId::Animator);
                });

                g_tb.add(
                    ToolbarButton::new("Inspector")
                        .active(
                            state.show_inspector_panel
                                || !matches!(state.selection, AnimatorSelection::None),
                        )
                        .tag(indexed_tag("animator.toolbar.inspector", 1))
                        .tooltip("Toggle State & Transition Inspector sidebar"),
                )
                .on_click(|| {
                    if matches!(state.selection, AnimatorSelection::None) {
                        state.show_inspector_panel = !state.show_inspector_panel;
                    } else {
                        state.selection = AnimatorSelection::None;
                        state.show_inspector_panel = false;
                    }
                    notifier.tag_redraw(PanelId::Animator);
                });
            });

            tb.add(
                ToolbarButton::new("Frame (F)")
                    .tag(indexed_tag("animator.toolbar.frame", 1))
                    .tooltip("Frame selected nodes or full state machine (F)"),
            )
            .on_click(|| {
                state.pending_frame_selected = true;
                notifier.tag_redraw(PanelId::Animator);
            });

            tb.add(
                ToolbarButton::new(if state.play_live_link {
                    "Live: ON"
                } else {
                    "Live: OFF"
                })
                .active(state.play_live_link)
                .tag(indexed_tag("animator.toolbar.live", 1))
                .tooltip("Automatically mirror active Play entity states and blend weights"),
            )
            .on_click(|| {
                state.play_live_link = !state.play_live_link;
                notifier.tag_redraw(PanelId::Animator);
            });

            render_diagnostics_badge(tb, state);
        },
    );
}

/// Emits the compact graph-canvas sub-bar with machine breadcrumbs and node creation controls.
pub(super) fn render_graph_sub_toolbar(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "AnimatorGraphSubToolbar",
        Style::new()
            .height(28.0)
            .flex_shrink(0.0)
            .flex_row()
            .align_items(AlignItems::Center)
            .padding_insets(Insets::new(2.0, 6.0, 2.0, 6.0))
            .gap(4.0)
            .background(scope.theme().card_header_bg)
            .border(1.0, scope.theme().divider),
        WidgetRole::Default,
        indexed_tag("animator.graph.subtoolbar", 1),
        |tb| {
            render_breadcrumbs(tb, state, notifier);
            tb.empty_box(Style::new().flex_grow(1.0));
            render_add_node_controls(tb, state, action_bus, notifier);
        },
    );
}

fn render_breadcrumbs(
    tb: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    (0..state.machine_stack.len()).for_each(|depth| {
        tb.when(depth < state.machine_stack.len(), |row_s| {
            row_s.when(depth > 0, |s| {
                s.text_colored(">", s.theme().text_muted);
            });
            row_s.when_some(
                state.machine_stack.get(depth).copied().and_then(|mg| {
                    state
                        .controller
                        .state_machines
                        .iter()
                        .find(|m| m.guid == mg)
                        .map(|m| m.name.clone())
                }),
                |s, machine_name| {
                    s.add(
                        ToolbarButton::new(machine_name.as_str())
                            .active(depth + 1 == state.machine_stack.len())
                            .tag(indexed_tag("animator.breadcrumb", depth as u64)),
                    )
                    .on_click(|| {
                        state.machine_stack.truncate(depth + 1);
                        state.selection = AnimatorSelection::None;
                        notifier.tag_redraw(PanelId::Animator);
                    });
                },
            );
        });
    });
}

fn render_add_node_controls(
    tb: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.add(
        ToolbarButton::new("+ State")
            .tag(indexed_tag("animator.add.state", 1))
            .tooltip("Append a new animation state node to active machine"),
    )
    .on_click(|| {
        append_state_node(state, false);
        emit_controller_sync(state, action_bus);
        notifier.tag_redraw(PanelId::Animator);
    });

    tb.add(
        ToolbarButton::new("+ Blend2D")
            .tag(indexed_tag("animator.add.blend2d", 1))
            .tooltip("Append a new 2D Delaunay Blend Space state node"),
    )
    .on_click(|| {
        append_state_node(state, true);
        emit_controller_sync(state, action_bus);
        notifier.tag_redraw(PanelId::Animator);
    });

    tb.add(
        ToolbarButton::new("+ SubFSM")
            .tag(indexed_tag("animator.add.subfsm", 1))
            .tooltip("Append a nested SubStateMachine node and child state machine"),
    )
    .on_click(|| {
        append_sub_machine_node(state);
        emit_controller_sync(state, action_bus);
        notifier.tag_redraw(PanelId::Animator);
    });
}

fn render_diagnostics_badge(tb: &mut UiScope<'_>, state: &AnimatorPanelState) {
    tb.branch(
        state.diagnostics.is_empty(),
        |s| s.status_badge("Valid", s.theme().success),
        |s| {
            s.status_badge(
                format!("{} diag", state.diagnostics.len()),
                s.theme().warning,
            );
        },
    );
}

fn append_state_node(state: &mut AnimatorPanelState, is_blend_2d: bool) {
    state.push_generated_state(is_blend_2d);
    state.recompile();
}

fn append_sub_machine_node(state: &mut AnimatorPanelState) {
    state.push_generated_sub_machine();
    state.recompile();
}

/// Emits [`AnimatorUiAction::SyncControllerAsset`] when a valid controller GUID exists.
pub(super) fn emit_controller_sync(
    state: &AnimatorPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    action_bus.emit(EngineUiAction::Animator(
        AnimatorUiAction::SyncControllerAsset {
            guid: ae_plugin_api::AssetGuid::from_raw(u128::from(state.controller.guid)),
            asset: Box::new(state.controller.clone()),
        },
    ));
}

impl AnimatorPanelState {
    fn push_generated_state(&mut self, is_blend_2d: bool) {
        self.next_guid_counter = self.next_guid_counter.wrapping_add(1).max(1);
        self.push_state_with_guid(
            StableNodeId(0xAE00_0000_0000_0000 ^ self.next_guid_counter),
            self.controller
                .clip_slots
                .first()
                .map_or(StableClipId(1), |c| c.guid),
            (
                self.controller
                    .parameters
                    .first()
                    .map_or(ae_animator::StableParamId(1), |p| p.guid),
                self.controller
                    .parameters
                    .get(1)
                    .or_else(|| self.controller.parameters.first())
                    .map_or(ae_animator::StableParamId(2), |p| p.guid),
            ),
            is_blend_2d,
        );
    }

    fn push_state_with_guid(
        &mut self,
        node_guid: StableNodeId,
        clip_guid: StableClipId,
        params: (ae_animator::StableParamId, ae_animator::StableParamId),
        is_blend_2d: bool,
    ) {
        self.push_state_asset(StateAsset {
            guid: node_guid,
            name: if is_blend_2d {
                format!("Blend2D_{}", node_guid.0 & 0xFF)
            } else {
                format!("State_{}", node_guid.0 & 0xFF)
            },
            motion: if is_blend_2d {
                StateMotionAsset::BlendTree2D {
                    param_x_guid: params.0,
                    param_y_guid: params.1,
                    sync_group: None,
                    points: vec![
                        BlendPoint2DAsset {
                            clip_guid,
                            position: [0.0, 0.0],
                            speed: 1.0,
                        },
                        BlendPoint2DAsset {
                            clip_guid,
                            position: [1.0, 0.0],
                            speed: 1.0,
                        },
                        BlendPoint2DAsset {
                            clip_guid,
                            position: [0.0, 1.0],
                            speed: 1.0,
                        },
                    ],
                }
            } else {
                StateMotionAsset::Clip(clip_guid)
            },
            speed: 1.0,
            speed_param_guid: None,
            motion_time_param_guid: None,
            cycle_offset: 0.0,
            cycle_offset_param_guid: None,
            mirror: false,
            mirror_param_guid: None,
            looping: true,
            sync_group: None,
            root_motion_mode: ae_animator::RootMotionMode::default(),
            warp_target: None,
            events: Vec::new(),
            event_windows: Vec::new(),
            curves: Vec::new(),
            warp_windows: Vec::new(),
            editor_pos: [320.0 + ((node_guid.0 & 7) as f32) * 32.0, 260.0],
        });
    }

    fn push_state_asset(&mut self, state_asset: StateAsset) {
        if matches!(state_asset.motion, StateMotionAsset::BlendTree2D { .. }) {
            self.active_blend2d_state = Some(state_asset.guid);
        }
        self.selection = AnimatorSelection::Nodes(vec![state_asset.guid]);
        match self.current_machine_mut() {
            Some(m) => {
                if m.entry_state_guid.is_none() {
                    m.entry_state_guid = Some(state_asset.guid);
                }
                m.states.push(state_asset);
            }
            None => self.selection = AnimatorSelection::None,
        }
    }

    fn push_generated_sub_machine(&mut self) {
        self.next_guid_counter = self.next_guid_counter.wrapping_add(3).max(3);
        self.push_sub_machine_ids(
            StableMachineId(0xAE00_0000_0000_0000 ^ self.next_guid_counter.wrapping_sub(2)),
            StableNodeId(0xAE00_0000_0000_0000 ^ self.next_guid_counter.wrapping_sub(1)),
            StableNodeId(0xAE00_0000_0000_0000 ^ self.next_guid_counter),
            self.controller
                .clip_slots
                .first()
                .map_or(StableClipId(1), |c| c.guid),
        );
    }

    fn push_sub_machine_ids(
        &mut self,
        sub_guid: StableMachineId,
        sub_node_guid: StableNodeId,
        child_entry_guid: StableNodeId,
        clip_guid: StableClipId,
    ) {
        self.controller.state_machines.push(StateMachineAsset {
            guid: sub_guid,
            name: format!("SubFSM_{}", sub_guid.0 & 0xFF),
            entry_state_guid: Some(child_entry_guid),
            states: vec![StateAsset {
                guid: child_entry_guid,
                name: "EntryState".to_string(),
                motion: StateMotionAsset::Clip(clip_guid),
                speed: 1.0,
                speed_param_guid: None,
                motion_time_param_guid: None,
                cycle_offset: 0.0,
                cycle_offset_param_guid: None,
                mirror: false,
                mirror_param_guid: None,
                looping: true,
                sync_group: None,
                root_motion_mode: ae_animator::RootMotionMode::default(),
                warp_target: None,
                events: Vec::new(),
                event_windows: Vec::new(),
                curves: Vec::new(),
                warp_windows: Vec::new(),
                editor_pos: [260.0, 220.0],
            }],
            transitions: Vec::new(),
        });
        self.push_state_asset(StateAsset {
            guid: sub_node_guid,
            name: format!("SubFSM_{}", sub_guid.0 & 0xFF),
            motion: StateMotionAsset::SubStateMachine(sub_guid),
            speed: 1.0,
            speed_param_guid: None,
            motion_time_param_guid: None,
            cycle_offset: 0.0,
            cycle_offset_param_guid: None,
            mirror: false,
            mirror_param_guid: None,
            looping: true,
            sync_group: None,
            root_motion_mode: ae_animator::RootMotionMode::default(),
            warp_target: None,
            events: Vec::new(),
            event_windows: Vec::new(),
            curves: Vec::new(),
            warp_windows: Vec::new(),
            editor_pos: [340.0, 320.0],
        });
    }
}
