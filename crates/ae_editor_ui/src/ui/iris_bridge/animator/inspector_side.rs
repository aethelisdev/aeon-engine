// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator State & Transition Right Inspector Sidebar
//!
//! Renders the contextual inspector for selected state nodes (Clip/Blend motion selection,
//! speed/loop/mirror toggles, entry flag, outgoing transition builder, Edit-mode scene
//! scrubbing) and transition edges (`Mute`/`Solo`, `ExitTime`, duration overlap bar,
//! `TransitionBlendMode`, `InterruptionSource`, `BlendProfile`, and Condition list) with
//! zero production `let` statements.

use super::toolbar::emit_controller_sync;
use super::types::{
    ANIMATOR_TAG_OVERLAP_CANVAS, AnimatorPanelState, AnimatorSelection, AnimatorUiAction,
    MachineHubKind, indexed_tag,
};
use crate::ui::iris_bridge::inspector::component_edit::emit_action_opt;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::{
    BlendCurve, ConditionMode, InterruptionSource, StableMachineId, StableNodeId, StateMotionAsset,
    TransitionAsset, TransitionBlendMode, TransitionConditionAsset, TransitionDestination,
    TransitionOrigin,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const INSP_LABEL_W: f32 = 96.0;
const INSP_BOX_W: f32 = 80.0;

#[inline]
fn insp_f32(
    scope: &mut UiScope<'_>,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f32,
) -> irisui::widgets::declarative::widget::ScalarResponse {
    scope.prop_f32_styled(
        label,
        value,
        range,
        speed,
        Some(INSP_LABEL_W),
        Some(INSP_BOX_W),
    )
}

const TRANSITION_BLEND_LABELS: [&str; 2] = ["Crossfade", "Inertialization"];
const CURVE_LABELS: [&str; 2] = ["Linear", "EaseInOut"];
const INTERRUPTION_LABELS: [&str; 5] = [
    "None",
    "CurrentState",
    "NextState",
    "CurrentThenNext",
    "NextThenCurrent",
];
const CONDITION_MODE_LABELS: [&str; 9] = [
    "Equals",
    "NotEquals",
    "Greater",
    "GreaterOrEqual",
    "Less",
    "LessOrEqual",
    "IfTrue",
    "IfFalse",
    "Trigger",
];

#[inline]
const fn blend_mode_index(mode: TransitionBlendMode) -> usize {
    match mode {
        TransitionBlendMode::Crossfade => 0,
        TransitionBlendMode::Inertialization => 1,
    }
}

#[inline]
const fn index_to_blend_mode(idx: usize) -> TransitionBlendMode {
    match idx {
        1 => TransitionBlendMode::Inertialization,
        _ => TransitionBlendMode::Crossfade,
    }
}

#[inline]
const fn curve_index(c: BlendCurve) -> usize {
    match c {
        BlendCurve::Linear => 0,
        BlendCurve::EaseInOut | BlendCurve::CustomCurve(_) => 1,
    }
}

#[inline]
const fn interruption_index(src: InterruptionSource) -> usize {
    match src {
        InterruptionSource::None => 0,
        InterruptionSource::CurrentState => 1,
        InterruptionSource::NextState => 2,
        InterruptionSource::CurrentThenNext => 3,
        InterruptionSource::NextThenCurrent => 4,
    }
}

#[inline]
const fn index_to_interruption(idx: usize) -> InterruptionSource {
    match idx {
        1 => InterruptionSource::CurrentState,
        2 => InterruptionSource::NextState,
        3 => InterruptionSource::CurrentThenNext,
        4 => InterruptionSource::NextThenCurrent,
        _ => InterruptionSource::None,
    }
}

#[inline]
const fn condition_mode_index(m: ConditionMode) -> usize {
    match m {
        ConditionMode::Equals => 0,
        ConditionMode::NotEquals => 1,
        ConditionMode::Greater => 2,
        ConditionMode::GreaterOrEqual => 3,
        ConditionMode::Less => 4,
        ConditionMode::LessOrEqual => 5,
        ConditionMode::IfTrue => 6,
        ConditionMode::IfFalse => 7,
        ConditionMode::Trigger => 8,
    }
}

#[inline]
const fn index_to_condition_mode(idx: usize) -> ConditionMode {
    match idx {
        0 => ConditionMode::Equals,
        1 => ConditionMode::NotEquals,
        2 => ConditionMode::Greater,
        3 => ConditionMode::GreaterOrEqual,
        4 => ConditionMode::Less,
        5 => ConditionMode::LessOrEqual,
        6 => ConditionMode::IfTrue,
        7 => ConditionMode::IfFalse,
        _ => ConditionMode::Trigger,
    }
}

/// Emits the 288px right contextual inspector sidebar cleanly with zero `let` statements.
pub fn build_animator_inspector_sidebar(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.when(
        state.show_inspector_panel || !matches!(state.selection, AnimatorSelection::None),
        |sidebar| {
            sidebar.container_tagged(
                "AnimatorRightInspector",
                Style::new()
                    .width(state.inspector_sidebar_width)
                    .flex_shrink(0.0)
                    .min_height(0.0)
                    .flex_col()
                    .gap(8.0)
                    .padding(8.0)
                    .clip_children(true)
                    .background(sidebar.theme().panel_bg)
                    .border(1.0, sidebar.theme().card_border),
                WidgetRole::Default,
                indexed_tag("animator.inspector.root", 1),
                |panel| {
                    ScrollAreaView::new("AnimatorInspectorScroll")
                        .scroll_key(indexed_tag("animator.inspector.scroll", 1))
                        .show_scrolled(panel, |col| {
                            match state.selection.clone() {
                                AnimatorSelection::None => {
                                    col.heading("Animator Inspector");
                                    col.empty_notice(
                                "AnimatorNoSelection",
                                "Select any node, hub, or transition arrow on the graph canvas.",
                            );
                                }
                                AnimatorSelection::Nodes(nodes) => {
                                    render_nodes_inspector(
                                        col,
                                        state,
                                        &nodes,
                                        live_entity,
                                        action_bus,
                                        notifier,
                                    );
                                }
                                AnimatorSelection::Hub { machine_guid, kind } => {
                                    render_hub_inspector(col, state, machine_guid, kind, notifier);
                                }
                                AnimatorSelection::Transition {
                                    machine_guid,
                                    index,
                                } => {
                                    render_transition_inspector(
                                        col,
                                        state,
                                        machine_guid,
                                        index,
                                        action_bus,
                                        notifier,
                                    );
                                }
                            }
                            col.divider_themed();
                            render_edit_scrub_card(col, state, live_entity, action_bus, notifier);
                        });
                },
            );
        },
    );
}

fn render_hub_inspector(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    machine_guid: StableMachineId,
    kind: MachineHubKind,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.heading(match kind {
            MachineHubKind::AnyState => "Any State Hub",
            MachineHubKind::Entry => "Entry Hub",
            MachineHubKind::Exit => "Exit Hub",
        });
        r.empty_box(Style::new().flex_grow(1.0));
        r.status_badge("Movable", r.theme().accent);
    });
    scope.on_any_change_with(
        state,
        |s, st| {
            s.prop_f32(
                "Canvas X",
                &mut st.hub_layout_mut(machine_guid).pos_mut(kind)[0],
                0.0..=1870.0,
                2.0,
            );
            s.prop_f32(
                "Canvas Y",
                &mut st.hub_layout_mut(machine_guid).pos_mut(kind)[1],
                0.0..=1340.0,
                2.0,
            );
        },
        |_| notifier.tag_redraw(PanelId::Animator),
    );
    scope
        .add(ToolbarButton::new("Reset Hub Position").tag(indexed_tag("animator.hub.reset_pos", 1)))
        .on_click(|| {
            *state.hub_layout_mut(machine_guid).pos_mut(kind) =
                super::types::MachineHubLayout::default().pos(kind);
            notifier.tag_redraw(PanelId::Animator);
        });
}

fn render_nodes_inspector(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    nodes: &[StableNodeId],
    _live_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match nodes.first().copied().and_then(|ng| {
        state
            .current_machine_guid()
            .and_then(|mg| find_machine_state_indices(state, mg, ng))
    }) {
        None => {
            scope.empty_notice(
                "AnimatorNodeMissing",
                "Selected state is not in active machine.",
            );
        }
        Some((m_idx, s_idx)) => {
            scope.row(|r| {
                r.heading("State Node");
                r.empty_box(Style::new().flex_grow(1.0));
                r.status_badge(
                    if nodes.len() > 1 {
                        "Multi-Select"
                    } else {
                        "Active"
                    },
                    r.theme().accent,
                );
            });

            scope.on_any_change_with(
                state,
                |s, st| {
                    s.prop_text(
                        "Name",
                        &mut st.controller.state_machines[m_idx].states[s_idx].name,
                    );
                    insp_f32(
                        s,
                        "Speed",
                        &mut st.controller.state_machines[m_idx].states[s_idx].speed,
                        0.0..=4.0,
                        0.02,
                    );
                    s.prop_bool(
                        "Looping",
                        &mut st.controller.state_machines[m_idx].states[s_idx].looping,
                    );
                    s.prop_bool(
                        "Mirror",
                        &mut st.controller.state_machines[m_idx].states[s_idx].mirror,
                    );
                },
                |st| {
                    st.recompile();
                    emit_controller_sync(st, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                },
            );

            scope.row(|r| {
                r.add(
                    ToolbarButton::new("Set Entry State")
                        .active(
                            state.controller.state_machines[m_idx].entry_state_guid
                                == Some(state.controller.state_machines[m_idx].states[s_idx].guid),
                        )
                        .tag(indexed_tag("animator.state.set_entry", 1)),
                )
                .on_click(|| {
                    state.controller.state_machines[m_idx].entry_state_guid =
                        Some(state.controller.state_machines[m_idx].states[s_idx].guid);
                    state.recompile();
                    emit_controller_sync(state, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                });

                r.when(
                    matches!(
                        state.controller.state_machines[m_idx].states[s_idx].motion,
                        StateMotionAsset::SubStateMachine(_)
                    ),
                    |sub_r| {
                        sub_r
                            .add(
                                ToolbarButton::new("Enter SubFSM")
                                    .tag(indexed_tag("animator.state.enter_sub", 1)),
                            )
                            .on_click(|| {
                                match state.controller.state_machines[m_idx].states[s_idx].motion {
                                    StateMotionAsset::SubStateMachine(sub_guid) => Some(sub_guid),
                                    _ => None,
                                }
                                .into_iter()
                                .for_each(|sub_guid| {
                                    state.machine_stack.push(sub_guid);
                                    state.selection = AnimatorSelection::None;
                                    notifier.tag_redraw(PanelId::Animator);
                                });
                            });
                    },
                );
            });

            render_add_transition_from_state(scope, state, m_idx, s_idx, action_bus, notifier);
        }
    }
}

fn render_add_transition_from_state(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.when(
        !state.controller.state_machines[m_idx].states.is_empty(),
        |s| {
            s.divider_themed();
            s.subheading("Create Transition");
            s.row(|r| {
                r.add(
                    ToolbarButton::new(format!(
                        "Target: {}",
                        state.controller.state_machines[m_idx].states[state
                            .new_transition_target_idx
                            .min(state.controller.state_machines[m_idx].states.len() - 1)]
                        .name
                    ))
                    .tag(indexed_tag("animator.tr.cycle_target", 1))
                    .tooltip("Cycle destination state in active state machine"),
                )
                .on_click(|| {
                    state.new_transition_target_idx = (state.new_transition_target_idx + 1)
                        % state.controller.state_machines[m_idx].states.len();
                    notifier.tag_redraw(PanelId::Animator);
                });

                r.add(
                    Button::new("+ Connect")
                        .fill(Color::rgba(0.18, 0.72, 0.96, 0.28))
                        .text_color(Color::rgba(0.30, 0.88, 1.0, 1.0))
                        .tag(indexed_tag("animator.tr.create", 1)),
                )
                .on_click(|| {
                    append_transition(state, m_idx, s_idx);
                    emit_controller_sync(state, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                });
            });
        },
    );
}

fn append_transition(state: &mut AnimatorPanelState, m_idx: usize, s_idx: usize) {
    state.push_transition_to_target_idx(m_idx, s_idx);
    state.recompile();
}

impl AnimatorPanelState {
    fn push_transition_to_target_idx(&mut self, m_idx: usize, s_idx: usize) {
        push_transition_into_machine(
            &mut self.controller.state_machines[m_idx],
            s_idx,
            self.new_transition_target_idx,
        );
        self.selection = AnimatorSelection::Transition {
            machine_guid: self.controller.state_machines[m_idx].guid,
            index: self.controller.state_machines[m_idx].transitions.len() - 1,
        };
    }
}

fn push_transition_into_machine(
    machine: &mut ae_animator::StateMachineAsset,
    s_idx: usize,
    target_idx: usize,
) {
    machine.transitions.push(TransitionAsset {
        origin: TransitionOrigin::State(machine.states[s_idx].guid),
        destination: TransitionDestination::State(
            machine.states[target_idx.min(machine.states.len() - 1)].guid,
        ),
        has_exit_time: false,
        exit_time: 0.9,
        duration: 0.2,
        can_transition_to_self: false,
        priority: 0,
        mute: false,
        solo: false,
        interruption_source: InterruptionSource::None,
        ordered_interruption: true,
        blend_mode: TransitionBlendMode::Crossfade,
        blend_curve: BlendCurve::Linear,
        blend_profile: None,
        conditions: Vec::new(),
    });
}

fn render_transition_inspector(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    machine_guid: StableMachineId,
    tr_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match find_machine_index(state, machine_guid)
        .filter(|&m_idx| tr_idx < state.controller.state_machines[m_idx].transitions.len())
    {
        None => {
            scope.empty_notice("TransitionMissing", "Selected transition no longer exists.");
        }
        Some(m_idx) => {
            scope.row(|r| {
                r.heading("Transition");
                r.empty_box(Style::new().flex_grow(1.0));
                r.add(
                    ToolbarButton::new("Mute")
                        .active(state.controller.state_machines[m_idx].transitions[tr_idx].mute)
                        .tag(indexed_tag("animator.tr.mute", tr_idx as u64)),
                )
                .on_click(|| {
                    state.controller.state_machines[m_idx].transitions[tr_idx].mute =
                        !state.controller.state_machines[m_idx].transitions[tr_idx].mute;
                    state.recompile();
                    emit_controller_sync(state, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                });
                r.add(
                    ToolbarButton::new("Solo")
                        .active(state.controller.state_machines[m_idx].transitions[tr_idx].solo)
                        .tag(indexed_tag("animator.tr.solo", tr_idx as u64)),
                )
                .on_click(|| {
                    state.controller.state_machines[m_idx].transitions[tr_idx].solo =
                        !state.controller.state_machines[m_idx].transitions[tr_idx].solo;
                    state.recompile();
                    emit_controller_sync(state, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                });
            });

            render_crossfade_overlap_bar(
                scope,
                state.controller.state_machines[m_idx].transitions[tr_idx].duration,
                state.controller.state_machines[m_idx].transitions[tr_idx].exit_time,
                state.controller.state_machines[m_idx].transitions[tr_idx].blend_mode,
            );

            scope.on_any_change_with(
                state,
                |s, st| {
                    s.prop_bool(
                        "Has Exit Time",
                        &mut st.controller.state_machines[m_idx].transitions[tr_idx].has_exit_time,
                    );
                    insp_f32(
                        s,
                        "Exit Time",
                        &mut st.controller.state_machines[m_idx].transitions[tr_idx].exit_time,
                        0.0..=1.0,
                        0.01,
                    );
                    insp_f32(
                        s,
                        "Duration (s)",
                        &mut st.controller.state_machines[m_idx].transitions[tr_idx].duration,
                        0.0..=2.0,
                        0.01,
                    );
                    s.prop_i32(
                        "Priority",
                        &mut st.controller.state_machines[m_idx].transitions[tr_idx].priority,
                        -100..=100,
                    );
                    s.prop_combobox_select(
                        "Blend Strategy",
                        blend_mode_index(
                            st.controller.state_machines[m_idx].transitions[tr_idx].blend_mode,
                        ),
                        &TRANSITION_BLEND_LABELS,
                        |idx| {
                            st.controller.state_machines[m_idx].transitions[tr_idx].blend_mode =
                                index_to_blend_mode(idx);
                        },
                    );
                    s.prop_combobox_select(
                        "Blend Curve",
                        curve_index(
                            st.controller.state_machines[m_idx].transitions[tr_idx].blend_curve,
                        ),
                        &CURVE_LABELS,
                        |idx| {
                            st.controller.state_machines[m_idx].transitions[tr_idx].blend_curve =
                                if idx == 1 {
                                    BlendCurve::EaseInOut
                                } else {
                                    BlendCurve::Linear
                                };
                        },
                    );
                    s.prop_combobox_select(
                        "Interruption",
                        interruption_index(
                            st.controller.state_machines[m_idx].transitions[tr_idx]
                                .interruption_source,
                        ),
                        &INTERRUPTION_LABELS,
                        |idx| {
                            st.controller.state_machines[m_idx].transitions[tr_idx]
                                .interruption_source = index_to_interruption(idx);
                        },
                    );
                },
                |st| {
                    st.recompile();
                    emit_controller_sync(st, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                },
            );

            render_conditions_editor(scope, state, m_idx, tr_idx, action_bus, notifier);
        }
    }
}

fn render_crossfade_overlap_bar(
    scope: &mut UiScope<'_>,
    duration_secs: f32,
    exit_time: f32,
    blend_mode: TransitionBlendMode,
) {
    scope.immediate_canvas_styled(
        "CrossfadeOverlapPreview",
        ANIMATOR_TAG_OVERLAP_CANVAS,
        Style::new().height(34.0).width(268.0).border_radius(4.0),
        |canvas| {
            canvas.fill_styled_rect(
                Rect::new(0.0, 0.0, 268.0, 34.0),
                Color::rgba(0.055, 0.064, 0.084, 1.0),
                Color::rgba(0.20, 0.25, 0.34, 0.90),
                1.0,
                4.0,
            );
            canvas.fill_rect(
                Rect::new(6.0, 6.0, 150.0 * exit_time.clamp(0.15, 0.95), 9.0),
                Color::rgba(0.24, 0.72, 0.96, 0.78),
                2.0,
            );
            canvas.fill_rect(
                Rect::new(
                    (150.0 * exit_time.clamp(0.15, 0.95)
                        - (duration_secs * 60.0).clamp(12.0, 84.0))
                    .max(8.0),
                    19.0,
                    110.0,
                    9.0,
                ),
                match blend_mode {
                    TransitionBlendMode::Crossfade => Color::rgba(0.25, 0.90, 0.56, 0.82),
                    TransitionBlendMode::Inertialization => Color::rgba(0.95, 0.65, 0.22, 0.86),
                },
                2.0,
            );
        },
    );
}

fn render_conditions_editor(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    m_idx: usize,
    tr_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.divider_themed();
    scope.row(|r| {
        r.subheading("Conditions");
        r.empty_box(Style::new().flex_grow(1.0));
        r.add(
            ToolbarButton::new("+ Condition").tag(indexed_tag("animator.cond.add", tr_idx as u64)),
        )
        .on_click(|| {
            state
                .controller
                .parameters
                .first()
                .map(|p| p.guid)
                .into_iter()
                .for_each(|param_guid| {
                    state.controller.state_machines[m_idx].transitions[tr_idx]
                        .conditions
                        .push(TransitionConditionAsset {
                            param_guid,
                            mode: ConditionMode::IfTrue,
                            threshold: 1.0,
                        });
                    state.recompile();
                    emit_controller_sync(state, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                });
        });
    });

    (0..state.controller.state_machines[m_idx].transitions[tr_idx]
        .conditions
        .len())
        .for_each(|c_idx| {
            scope.with_id(c_idx as u64 + 800, |cs| {
                cs.on_any_change_with(
                    state,
                    |s, st| {
                        s.row(|r| {
                            r.label_fixed(
                                st.controller
                                    .parameters
                                    .iter()
                                    .find(|p| {
                                        p.guid
                                            == st.controller.state_machines[m_idx].transitions
                                                [tr_idx]
                                                .conditions[c_idx]
                                                .param_guid
                                    })
                                    .map_or("Missing Param", |p| p.name.as_str()),
                                11.0,
                                Color::WHITE,
                                92.0,
                                TextAlign::Left,
                            );
                            r.add(
                                ToolbarButton::new("Cycle Param")
                                    .tag(indexed_tag("animator.cond.param", c_idx as u64)),
                            )
                            .on_click(|| {
                                cycle_condition_param(st, m_idx, tr_idx, c_idx);
                            });
                        });
                        s.prop_combobox_select(
                            "Op",
                            condition_mode_index(
                                st.controller.state_machines[m_idx].transitions[tr_idx].conditions
                                    [c_idx]
                                    .mode,
                            ),
                            &CONDITION_MODE_LABELS,
                            |op_idx| {
                                st.controller.state_machines[m_idx].transitions[tr_idx]
                                    .conditions[c_idx]
                                    .mode = index_to_condition_mode(op_idx);
                            },
                        );
                        insp_f32(
                            s,
                            "Threshold",
                            &mut st.controller.state_machines[m_idx].transitions[tr_idx].conditions
                                [c_idx]
                                .threshold,
                            -100.0..=100.0,
                            0.05,
                        );
                    },
                    |st| {
                        st.recompile();
                        emit_controller_sync(st, action_bus);
                        notifier.tag_redraw(PanelId::Animator);
                    },
                );
            });
        });
}

fn render_edit_scrub_card(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.subheading("Edit-Mode Scene Scrubber");
    insp_f32(
        scope,
        "Preview Time",
        &mut state.edit_scrub_time,
        0.0..=2.5,
        0.01,
    )
    .on_change(|_| {
        emit_action_opt(
            action_bus,
            live_entity.map(|ent| {
                EngineUiAction::Animator(AnimatorUiAction::ScrubEditPreview {
                    entity: ent,
                    time_secs: state.edit_scrub_time.max(0.0),
                })
            }),
        );
        notifier.tag_redraw(PanelId::Animator);
    });
}

fn cycle_condition_param(
    state: &mut AnimatorPanelState,
    m_idx: usize,
    tr_idx: usize,
    c_idx: usize,
) {
    if state.controller.parameters.is_empty() {
        return;
    }
    state.controller.state_machines[m_idx].transitions[tr_idx].conditions[c_idx].param_guid =
        state.controller.parameters[state
            .controller
            .parameters
            .iter()
            .position(|p| {
                p.guid
                    == state.controller.state_machines[m_idx].transitions[tr_idx].conditions[c_idx]
                        .param_guid
            })
            .map_or(0, |pos| (pos + 1) % state.controller.parameters.len())]
        .guid;
}

fn find_machine_index(state: &AnimatorPanelState, machine_guid: StableMachineId) -> Option<usize> {
    state
        .controller
        .state_machines
        .iter()
        .position(|m| m.guid == machine_guid)
}

fn find_machine_state_indices(
    state: &AnimatorPanelState,
    machine_guid: StableMachineId,
    node_guid: StableNodeId,
) -> Option<(usize, usize)> {
    find_machine_index(state, machine_guid).and_then(|m_idx| {
        state.controller.state_machines[m_idx]
            .states
            .iter()
            .position(|s| s.guid == node_guid)
            .map(|s_idx| (m_idx, s_idx))
    })
}
