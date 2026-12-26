// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Panel Root Builder
//!
//! Assembles the complete UI Designer panel hierarchy in the Iris UI tree,
//! including the 34px elevated toolbar, virtual pan/zoom canvas, and anchored dropdown
//! popups purely using declarative [`UiScope`] containers and 64-bit semantic tags.

use super::canvas::build_designer_canvas;
use super::editors::{build_anim_timeline_pane, build_logic_editors_pane};
use super::layout_actions::build_layout_action_strip;
use super::nine_slice_editor::build_nine_slice_editor_panel;
use super::outliner::build_ui_outliner_panel;
use super::panes::audit::AuditPaneCtx;
use super::panes::{
    build_designer_audit_pane, build_diff_preview_pane, build_live_debugger_pane,
    build_prototype_pane,
};
use super::popups::build_add_element_popup;
use super::toolbar::build_designer_toolbar;
use super::types::{UiDesignerPanelState, UiDesignerState};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

impl UiDesignerPanelState {
    /// Entrypoint invoked directly by [`irisui::workbench::ScopedPanelRegistry`].
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        self.last_transform = build_ui_designer_panel(
            scope,
            ctx.data.world,
            ctx.data.editor_state.selected_entities.as_slice(),
            ctx.data.ui_designer_state,
            self,
            ctx.action_bus,
            ctx.notifier,
        );
    }
}

fn emit_audit_pane_in_body(
    body: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    designer: &mut UiDesignerPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    build_designer_audit_pane(
        body,
        &mut AuditPaneCtx {
            world,
            selected,
            state,
            drafts: &mut designer.drafts,
            pane_width: &mut designer.pane_widths.audit,
            action_bus,
            notifier,
        },
    );
}

/// Assembles the complete 2D Visual UI Designer panel tree (toolbar, outliner, canvas, popups).
pub fn build_ui_designer_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    designer: &mut UiDesignerPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> PanZoomTransform {
    build_designer_toolbar(
        scope,
        selected.len(),
        state,
        &mut designer.debugger.enabled,
        action_bus,
        notifier,
    );
    build_layout_action_strip(scope, world, selected, state, action_bus, notifier);
    scope.container_named(
        "UiDesignerBodyRow",
        Style::new()
            .flex_row()
            .flex_grow(1.0)
            .min_height(0.0)
            .clip_children(true),
        |body| {
            build_ui_outliner_panel(body, world, selected, state, designer, action_bus, notifier);
            designer.last_transform = build_designer_canvas(
                body,
                world,
                selected,
                state,
                &designer.debugger,
                action_bus,
                notifier,
            );
            build_nine_slice_editor_panel(body, world, selected, state, action_bus, notifier);
            emit_audit_pane_in_body(body, world, selected, state, designer, action_bus, notifier);
            build_prototype_pane(
                body,
                state,
                &mut designer.drafts,
                &mut designer.pane_widths.prototype,
                action_bus,
                notifier,
            );
            build_diff_preview_pane(
                body,
                state,
                &mut designer.pane_widths.diff,
                action_bus,
                notifier,
            );
            build_live_debugger_pane(
                body,
                selected,
                &mut designer.debugger,
                &mut designer.pane_widths.debugger,
                action_bus,
                notifier,
            );
        },
    );
    build_anim_timeline_pane(
        scope,
        world,
        selected,
        state,
        &mut designer.drafts,
        action_bus,
        notifier,
    );
    build_logic_editors_pane(
        scope,
        world,
        selected,
        state,
        &mut designer.drafts,
        action_bus,
        notifier,
    );
    build_ui_designer_overlays(scope, action_bus, notifier);
    designer.last_transform
}

/// Builds top-level floating popups (`Add Element` palette) on `UiLayer::Popup` via [`UiScope`].
pub fn build_ui_designer_overlays(
    scope: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    build_add_element_popup(scope, action_bus, notifier);
}
