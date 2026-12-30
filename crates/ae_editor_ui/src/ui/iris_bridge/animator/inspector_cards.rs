// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Inspector Hub & Edit-Mode Scrubber Cards
//!
//! Provides card-framed inspector panels for movable graph hub nodes (`AnyState`, `Entry`,
//! `Exit`) and the Edit-mode scene preview scrubber, aligned to the shared Animator card
//! style with zero production `let` statements.

use super::layers_params::section_card_style;
use super::types::{AnimatorPanelState, AnimatorUiAction, MachineHubKind, indexed_tag};
use crate::ui::iris_bridge::inspector::component_edit::emit_action_opt;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::StableMachineId;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

pub(super) const INSP_LABEL_W: f32 = 96.0;
pub(super) const INSP_BOX_W: f32 = 80.0;

#[inline]
pub(super) fn insp_f32(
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

/// Renders the card-framed inspector for a selected movable graph hub node.
pub(super) fn render_hub_inspector(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    machine_guid: StableMachineId,
    kind: MachineHubKind,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(section_card_style(scope.theme()), |card| {
        card.row(|r| {
            r.heading(match kind {
                MachineHubKind::AnyState => "Any State Hub",
                MachineHubKind::Entry => "Entry Hub",
                MachineHubKind::Exit => "Exit Hub",
            });
            r.empty_box(Style::new().flex_grow(1.0));
            r.status_badge("Movable", r.theme().accent);
        });
        card.divider_themed();
        card.on_any_change_with(
            state,
            |s, st| {
                insp_f32(
                    s,
                    "Canvas X",
                    &mut st.hub_layout_mut(machine_guid).pos_mut(kind)[0],
                    0.0..=1870.0,
                    2.0,
                );
                insp_f32(
                    s,
                    "Canvas Y",
                    &mut st.hub_layout_mut(machine_guid).pos_mut(kind)[1],
                    0.0..=1340.0,
                    2.0,
                );
            },
            |_| notifier.tag_redraw(PanelId::Animator),
        );
        card.add(
            ToolbarButton::new("Reset Hub Position").tag(indexed_tag("animator.hub.reset_pos", 1)),
        )
        .on_click(|| {
            *state.hub_layout_mut(machine_guid).pos_mut(kind) =
                super::types::MachineHubLayout::default().pos(kind);
            notifier.tag_redraw(PanelId::Animator);
        });
    });
}

/// Renders the card-framed Edit-mode scene preview scrubber with responsive fill bar.
pub(super) fn render_edit_scrub_card(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(section_card_style(scope.theme()), |card| {
        card.heading("Scene Scrubber");
        card.divider_themed();
        insp_f32(
            card,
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
        card.segmented_bar(&[(
            (state.edit_scrub_time / 2.5).clamp(0.0, 1.0),
            card.theme().accent,
        )]);
    });
}
