// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator State-Machine Transition Arrow & Diagnostic Rendering
//!
//! Renders directed transition edges anchored dynamically to movable hubs (`AnyState`, `Exit`)
//! and state nodes, with perpendicular parallel separation for bidirectional pairs, `Mute`/`Solo`/
//! diagnostic badges, theme-synced strokes, and Play Live Link highlights cleanly without `let`.

use super::graph_canvas::{
    GraphCanvasDoc, HUB_HEIGHT, HUB_WIDTH, LiveGraphPlayState, NODE_HEIGHT, NODE_WIDTH,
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

/// Emits one directed transition arrow (and selectable midpoint hitbox) into `pz`.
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
            doc.hubs_for(machine.guid).any_state_pos[0] + HUB_WIDTH * 0.5,
            doc.hubs_for(machine.guid).any_state_pos[1] + HUB_HEIGHT * 0.5,
        ]),
    }
    .zip(match machine.transitions[tr_idx].destination {
        TransitionDestination::State(g) => state_center_by_guid(machine, g),
        TransitionDestination::Exit => Some([
            doc.hubs_for(machine.guid).exit_pos[0] + HUB_WIDTH * 0.5,
            doc.hubs_for(machine.guid).exit_pos[1] + HUB_HEIGHT * 0.5,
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
    with_optional_badge(
        TransitionArrowSpec::new(
            indexed_tag("animator.transition", machine.guid.0 ^ (tr_idx as u64 + 1)),
            from_pt,
            to_pt,
        )
        .parallel_offset(if has_reverse_transition(machine, tr_idx) {
            16.0
        } else {
            0.0
        })
        .colors(
            transition_edge_color(doc.theme, machine, tr_idx, live),
            doc.theme.accent,
            *doc.selection
                == AnimatorSelection::Transition {
                    machine_guid: machine.guid,
                    index: tr_idx,
                },
        ),
        doc,
        machine,
        tr_idx,
    )
}

fn with_optional_badge<'a>(
    spec: TransitionArrowSpec<'a>,
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
) -> TransitionArrowSpec<'a> {
    match transition_badge_opt(doc, machine, tr_idx) {
        Some((label, bg)) => spec.badge(label, bg),
        None => spec,
    }
}

fn transition_edge_color(
    theme: Theme,
    machine: &StateMachineAsset,
    tr_idx: usize,
    live: LiveGraphPlayState,
) -> Color {
    if machine.transitions[tr_idx].mute {
        Color::rgba(
            theme.text_muted.r,
            theme.text_muted.g,
            theme.text_muted.b,
            0.45,
        )
    } else if machine.transitions[tr_idx].solo {
        theme.warning
    } else if live.transition_progress.is_some()
        && matches!(
            machine.transitions[tr_idx].destination,
            TransitionDestination::State(g) if live.transition_target_guid == Some(g)
        )
    {
        theme.success
    } else {
        Color::rgba(
            theme.text_secondary.r,
            theme.text_secondary.g,
            theme.text_secondary.b,
            0.68,
        )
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

fn transition_badge_opt(
    doc: &GraphCanvasDoc<'_>,
    machine: &StateMachineAsset,
    tr_idx: usize,
) -> Option<(&'static str, Color)> {
    if transition_has_diagnostic(doc, machine, tr_idx) {
        Some(("⚠", doc.theme.warning))
    } else if machine.transitions[tr_idx].mute {
        Some(("MUTE", doc.theme.card_header_bg))
    } else if machine.transitions[tr_idx].solo {
        Some(("SOLO", doc.theme.warning))
    } else if *doc.selection
        == (AnimatorSelection::Transition {
            machine_guid: machine.guid,
            index: tr_idx,
        })
    {
        Some((
            match machine.transitions[tr_idx].conditions.len() {
                0 => "auto",
                1 => "1 cond",
                2 => "2 cond",
                _ => "3+ cond",
            },
            doc.theme.card_bg,
        ))
    } else {
        None
    }
}
