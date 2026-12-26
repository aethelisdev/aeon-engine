// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Hierarchy Panel Orchestrator & Viewport Lifecycle
//!
//! Assembles the Scene Hierarchy root container, header toolbar with bound search input,
//! virtualized DFS entity rows, footer status bar, and cascading add menu using pure
//! declarative [`UiScope`] composition.

use super::add_menu::draw_hierarchy_add_menu;
use super::footer::build_hierarchy_footer;
use super::header::build_hierarchy_header;
use super::rows::build_hierarchy_rows;
use super::types::HierarchyPanelState;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Computes the combined authoritative revision key driving retained Hierarchy and domain panel invalidation.
///
/// Couples `world.structural_revision()` (monotonic across entity spawn/despawn/reparent/clear and
/// `World::new()` epochs) with `editor_state.history_revision` (undo/redo & in-place edits).
#[inline]
#[must_use]
pub const fn scene_domain_revision(
    world: &ae_ecs::World,
    editor_state: &ae_editor::editor_state::EditorState,
) -> u64 {
    world.structural_revision()
        ^ editor_state
            .history_revision
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Retained visibility-gated and Play-throttled scene domain revision tracker for [`EngineUi`].
#[derive(Debug, Default)]
pub(crate) struct DomainRevisionTracker {
    pub(crate) last_revision: u64,
    last_sync: Option<std::time::Instant>,
}

impl DomainRevisionTracker {
    /// Updates and returns cached domain revision, skipping hidden `Hierarchy` passes and
    /// throttling Play/Paused recalculations to `250 ms`.
    pub(crate) fn update(
        &mut self,
        is_visible: bool,
        world: &ae_ecs::World,
        editor_state: &ae_editor::editor_state::EditorState,
        mode: ae_core::modules::EngineMode,
        now: std::time::Instant,
    ) {
        if !is_visible {
            return;
        }
        if mode != ae_core::modules::EngineMode::Edit
            && self.last_sync.is_some_and(|prev| {
                now.duration_since(prev) < std::time::Duration::from_millis(250)
            })
        {
            return;
        }
        self.last_sync = Some(now);
        self.last_revision = scene_domain_revision(world, editor_state);
    }
}

impl HierarchyPanelState {
    /// Entrypoint invoked directly by [`irisui::workbench::ScopedPanelRegistry`].
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        build_hierarchy_panel(
            scope,
            ctx.data.world,
            scene_domain_revision(ctx.data.world, ctx.data.editor_state),
            ctx.data.editor_state.primary_selected(),
            ctx.data.is_2d_mode,
            self,
            ctx.action_bus,
        );
    }
}

/// Builds the complete Scene Hierarchy panel tree purely using declarative [`UiScope`].
pub fn build_hierarchy_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    revision: u64,
    selected_entity: Option<ae_ecs::Entity>,
    is_2d: bool,
    state: &mut HierarchyPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    build_hierarchy_header(
        scope,
        &mut state.search_input,
        &mut state.filter,
        selected_entity,
        action_bus,
    );
    build_hierarchy_footer(
        build_hierarchy_rows(
            scope,
            world,
            revision ^ (state.filter as u64).wrapping_mul(0x517C_C1B7_2722_0A95),
            state.search_input.text(),
            state.filter,
            selected_entity,
            action_bus,
        ),
        selected_entity.is_some(),
        scope,
    );
    draw_hierarchy_add_menu(scope, is_2d, action_bus);
}
