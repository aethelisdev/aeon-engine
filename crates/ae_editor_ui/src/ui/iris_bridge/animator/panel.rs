// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Studio Panel Orchestrator (`PanelId::Animator`)
//!
//! Coordinates the [`AnimatorPanelState::draw_panel`] and [`AnimatorPanelState::refresh_panel`]
//! callbacks registered on [`ScopedPanelRegistry`](irisui::workbench::ScopedPanelRegistry),
//! switching cleanly across `StateGraph`, `BlendSpace2D`, `Overrides`, and `RigAndMasks`
//! sub-views with Play Auto Live Link diff detection and zero `let` statements.

use super::blend_space_view::build_blend_space_2d_view;
use super::graph_canvas::build_animator_graph_canvas;
use super::inspector_side::build_animator_inspector_sidebar;
use super::layers_params::build_layers_params_sidebar;
use super::rig_mask_panel::{build_overrides_view, build_rig_mask_view};
use super::toolbar::build_animator_toolbar;
use super::types::{AnimatorPanelState, AnimatorSelection, AnimatorSubView, indexed_tag};
use crate::ui::iris_bridge::ui_designer::panes::splitter::{
    PaneSplitterSpec, emit_vertical_pane_splitter_for_panel,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

impl AnimatorPanelState {
    /// Renders the Animator Studio dock panel via Iris UI workbench context without `let`.
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        self.sync_entity_skeleton(ctx.data.world, ctx.data.editor_state.primary_selected());
        build_animator_panel(
            scope,
            self,
            ctx.data.world,
            ctx.data.editor_state.primary_selected(),
            ctx.data.is_editing,
            ctx.action_bus,
            ctx.notifier,
        );
    }

    /// Detects Play-mode live state changes (`AnimatorInstance`) and flags redraws cleanly.
    pub(crate) fn refresh_panel(
        &mut self,
        _scope: &mut UiScope<'_>,
        ctx: &mut EditorPanelContext<'_>,
    ) {
        if ctx.data.is_editing || !self.play_live_link {
            return;
        }
        match compute_live_runtime_digest(
            ctx.data.world,
            ctx.data.editor_state.primary_selected(),
            self.selected_layer_idx,
        ) {
            Some(digest) if digest != self.last_live_digest => {
                self.last_live_digest = digest;
                ctx.notifier.tag_redraw(PanelId::Animator);
            }
            _ => {}
        }
    }
}

fn compute_live_runtime_digest(
    world: &ae_ecs::World,
    entity: Option<ae_ecs::Entity>,
    layer_idx: usize,
) -> Option<u64> {
    entity
        .and_then(|ent| world.get_cloned::<ae_plugin_api::Animator>(ent).ok())
        .and_then(|anim| anim.runtime)
        .and_then(|rt| rt.layers.get(layer_idx).cloned())
        .map(|layer| {
            layer.stack.last().map_or(0, |f| {
                (f.state_id.0 as u64).rotate_left(16)
                    ^ (f.normalized_time * 1000.0) as u64
                    ^ layer.transition.as_ref().map_or(0, |tr| {
                        (tr.target_state.0 as u64).rotate_left(32) ^ (tr.elapsed * 1000.0) as u64
                    })
            })
        })
}

/// Assembles the full declarative Animator Studio panel hierarchy cleanly without `let`.
pub fn build_animator_panel(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    build_animator_toolbar(scope, state, action_bus, notifier);

    match selected_entity.and_then(|e| world.get_cloned::<ae_plugin_api::Animator>(e).ok()) {
        None => render_body(
            scope,
            state,
            selected_entity,
            None,
            is_editing,
            action_bus,
            notifier,
        ),
        Some(anim_copy) => render_body(
            scope,
            state,
            selected_entity,
            Some(&anim_copy),
            is_editing,
            action_bus,
            notifier,
        ),
    }
}

fn render_body(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match state.active_view {
        AnimatorSubView::StateGraph => {
            scope.container_named(
                "AnimatorStateGraphBody",
                Style::new()
                    .flex_row()
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .min_width(0.0),
                |body| {
                    build_layers_params_sidebar(
                        body,
                        state,
                        live_entity,
                        live_anim,
                        is_editing,
                        action_bus,
                        notifier,
                    );
                    body.when(state.show_layers_panel, |s| {
                        emit_vertical_pane_splitter_for_panel(
                            s,
                            PaneSplitterSpec {
                                name: "AnimatorLayersSplitter",
                                tag: indexed_tag("animator.splitter.layers", 1),
                                min_width: 240.0,
                                max_width: 540.0,
                                grow_on_left_drag: false,
                                panel_id: PanelId::Animator,
                            },
                            &mut state.layers_sidebar_width,
                            notifier,
                        );
                    });
                    build_animator_graph_canvas(
                        body, state, live_anim, is_editing, action_bus, notifier,
                    );
                    body.when(
                        state.show_inspector_panel
                            || !matches!(state.selection, AnimatorSelection::None),
                        |s| {
                            emit_vertical_pane_splitter_for_panel(
                                s,
                                PaneSplitterSpec {
                                    name: "AnimatorInspectorSplitter",
                                    tag: indexed_tag("animator.splitter.inspector", 1),
                                    min_width: 220.0,
                                    max_width: 540.0,
                                    grow_on_left_drag: true,
                                    panel_id: PanelId::Animator,
                                },
                                &mut state.inspector_sidebar_width,
                                notifier,
                            );
                        },
                    );
                    build_animator_inspector_sidebar(
                        body,
                        state,
                        live_entity,
                        action_bus,
                        notifier,
                    );
                },
            );
        }
        AnimatorSubView::BlendSpace2D => {
            build_blend_space_2d_view(
                scope,
                state,
                live_entity,
                live_anim,
                is_editing,
                action_bus,
                notifier,
            );
        }
        AnimatorSubView::Overrides => {
            build_overrides_view(scope, state, action_bus, notifier);
        }
        AnimatorSubView::RigAndMasks => {
            build_rig_mask_view(scope, state, notifier);
        }
    }
}
