// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator State-Machine Transition Arrow & Diagnostic Rendering
//!
//! Renders directed transition edges with perpendicular parallel separation for bidirectional
//! pairs, `Mute`/`Solo`/condition counts, amber compiler diagnostic badges, and Play Live Link
//! active highlights cleanly without production `let` statements.

use super::graph_canvas::{
    ANY_STATE_POS, EXIT_POS, GraphCanvasDoc, HUB_HEIGHT, HUB_WIDTH, LiveGraphPlayState,
    NODE_HEIGHT, NODE_WIDTH,
};
use super::types::{AnimatorSelection, indexed_tag};
use crate::ui::panel_layout::PanelId;
use ae_animator::{StableNodeId, StateMachineAsset, TransitionDestination, TransitionOrigin};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

/// Computes the virtual center point of state node `guid` inside `machine`.
pub(super) fn state_center_by_guid(
    machine: &StateMachineAsset,
    guid: StableNodeId,
) -> Option<[f32; 2]> {
    machine.states.iter().find(|s| s.guid == guid).map(|s| {
        [
            s.editor_pos[0] + NODE_WIDTH * 0.5,
            s.editor_pos[1] + NODE_HEIGHT * 0.5,
        ]
    })
}

fn has_reverse_transition(machine: &StateMachineAsset, tr_idx: usize) -> bool {
    match (
        machine.transitions[tr_idx].origin,
        machine.transitions[tr_idx].destination,
    ) {
        (TransitionOrigin::State(src), TransitionDestination::State(dst)) if src != dst => {
            machine.transitions.iter().enumerate().any(|(i, other)| {
                i != tr_idx
                    && other.origin == TransitionOrigin::State(dst)
                    && other.destination == TransitionDestination::State(src)
            })
        }
        _ => false,
    }
}

/// Emits one directed transition arrow (and selectable midpoint badge hitbox) into `pz`.
pub(super) fn render_transition_edge(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
    live: LiveGraphPlayState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match machine.transitions[tr_idx].origin {
        TransitionOrigin::State(g) => state_center_by_guid(machine, g),
        TransitionOrigin::AnyState => Some([
            ANY_STATE_POS[0] + HUB_WIDTH * 0.5,
            ANY_STATE_POS[1] + HUB_HEIGHT * 0.5,
        ]),
    }
    .zip(match machine.transitions[tr_idx].destination {
        TransitionDestination::State(g) => state_center_by_guid(machine, g),
        TransitionDestination::Exit => Some([
            EXIT_POS[0] + HUB_WIDTH * 0.5,
            EXIT_POS[1] + HUB_HEIGHT * 0.5,
        ]),
    })
    .into_iter()
    .for_each(|(from_pt, to_pt)| {
        pz.draw_transition_arrow(build_transition_arrow_spec(
            doc, machine, tr_idx, from_pt, to_pt, live,
        ))
        .on_click(|| {
            *doc.selection = AnimatorSelection::Transition {
                machine_guid: machine.guid,
                index: tr_idx,
            };
            notifier.tag_redraw(PanelId::Animator);
        });
    });
}

fn build_transition_arrow_spec<'a>(
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
    from_pt: [f32; 2],
    to_pt: [f32; 2],
    live: LiveGraphPlayState,
) -> TransitionArrowSpec<'a> {
    TransitionArrowSpec::new(
        indexed_tag("animator.transition", machine.guid.0 ^ (tr_idx as u64 + 1)),
        from_pt,
        to_pt,
    )
    .parallel_offset(if has_reverse_transition(machine, tr_idx) {
        18.0
    } else {
        0.0
    })
    .colors(
        transition_edge_color(machine, tr_idx, live),
        Color::rgba(0.24, 0.82, 1.0, 1.0),
        *doc.selection
            == AnimatorSelection::Transition {
                machine_guid: machine.guid,
                index: tr_idx,
            },
    )
    .badge(
        transition_badge_text(doc, machine, tr_idx),
        transition_badge_bg(doc, machine, tr_idx),
    )
}

fn transition_edge_color(
    machine: &StateMachineAsset,
    tr_idx: usize,
    live: LiveGraphPlayState,
) -> Color {
    if machine.transitions[tr_idx].mute {
        Color::rgba(0.45, 0.45, 0.50, 0.45)
    } else if machine.transitions[tr_idx].solo {
        Color::rgba(0.95, 0.80, 0.20, 0.95)
    } else if live.transition_progress.is_some()
        && matches!(
            machine.transitions[tr_idx].destination,
            TransitionDestination::State(g) if live.transition_target_guid == Some(g)
        )
    {
        Color::rgba(0.20, 0.95, 0.65, 1.0)
    } else {
        Color::rgba(0.70, 0.76, 0.86, 0.88)
    }
}

fn transition_has_diagnostic(
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
) -> bool {
    match machine.transitions[tr_idx].destination {
        TransitionDestination::State(dst) => doc.diagnostics.iter().any(|d| {
            d.location.machine_guid == Some(machine.guid)
                && (d.location.node_guid == Some(dst)
                    || matches!(
                        machine.transitions[tr_idx].origin,
                        TransitionOrigin::State(src) if d.location.node_guid == Some(src)
                    ))
        }),
        TransitionDestination::Exit => false,
    }
}

fn transition_badge_text(
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
) -> &'static str {
    if transition_has_diagnostic(doc, machine, tr_idx) {
        "⚠"
    } else if machine.transitions[tr_idx].mute {
        "MUTE"
    } else if machine.transitions[tr_idx].solo {
        "SOLO"
    } else {
        match machine.transitions[tr_idx].conditions.len() {
            0 => "auto",
            1 => "1 cond",
            2 => "2 cond",
            _ => "3+ cond",
        }
    }
}

fn transition_badge_bg(
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
) -> Color {
    if transition_has_diagnostic(doc, machine, tr_idx) {
        Color::rgba(0.92, 0.68, 0.14, 0.88)
    } else if machine.transitions[tr_idx].mute {
        Color::rgba(0.28, 0.28, 0.34, 0.88)
    } else if machine.transitions[tr_idx].solo {
        Color::rgba(0.80, 0.60, 0.12, 0.92)
    } else {
        Color::rgba(0.14, 0.18, 0.25, 0.92)
    }
}