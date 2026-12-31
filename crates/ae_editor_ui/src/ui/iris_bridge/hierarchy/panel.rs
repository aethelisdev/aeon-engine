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
        build_hierarchy_panel_with_scenes(
            scope,
            ctx.data.world,
            HierarchyPanelSceneParams {
                revision: scene_domain_revision(ctx.data.world, ctx.data.editor_state),
                selected_entity: ctx.data.editor_state.primary_selected(),
                is_2d: ctx.data.is_2d_mode,
                is_editing: ctx.data.is_editing,
                loaded_scenes: ctx.data.loaded_scenes,
            },
            self,
            ctx.action_bus,
        );
    }
}

/// View parameters configuring [`build_hierarchy_panel_with_scenes`].
pub struct HierarchyPanelSceneParams<'a> {
    /// Domain revision hash for cached tree flattening.
    pub revision: u64,
    /// Currently selected entity, if any.
    pub selected_entity: Option<ae_ecs::Entity>,
    /// Whether the editor is in 2D authoring mode.
    pub is_2d: bool,
    /// Whether the editor is currently in Edit mode (disabling Play-mode grouping).
    pub is_editing: bool,
    /// Loaded runtime scene summaries for Play-mode multi-scene grouping.
    pub loaded_scenes: &'a [ae_scripting::SceneSummary],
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
    build_hierarchy_panel_with_scenes(
        scope,
        world,
        HierarchyPanelSceneParams {
            revision,
            selected_entity,
            is_2d,
            is_editing: true,
            loaded_scenes: &[],
        },
        state,
        action_bus,
    );
}

/// Builds the Scene Hierarchy panel, switching to collapsible `Active` / `Persistent` scene
/// groups during Play mode when multiple scenes or persistent entities are present.
pub fn build_hierarchy_panel_with_scenes(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    params: HierarchyPanelSceneParams<'_>,
    state: &mut HierarchyPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    build_hierarchy_header(
        scope,
        &mut state.search_input,
        &mut state.filter,
        params.selected_entity,
        action_bus,
    );
    build_hierarchy_footer(
        if super::scene_groups::should_group_by_scene(
            params.is_editing,
            world,
            params.loaded_scenes,
        ) {
            super::scene_groups::build_grouped_hierarchy_rows(
                scope,
                world,
                super::scene_groups::GroupedHierarchyParams {
                    loaded_scenes: params.loaded_scenes,
                    search_query: state.search_input.text(),
                    filter: state.filter,
                    selected_entity: params.selected_entity,
                    collapsed: &mut state.collapsed_scene_groups,
                    scratch: &mut state.grouped_scratch,
                },
                action_bus,
            )
        } else {
            build_hierarchy_rows(
                scope,
                world,
                params.revision ^ (state.filter as u64).wrapping_mul(0x517C_C1B7_2722_0A95),
                state.search_input.text(),
                state.filter,
                params.selected_entity,
                action_bus,
            )
        },
        params.selected_entity.is_some(),
        scope,
    );
    draw_hierarchy_add_menu(scope, params.is_2d, action_bus);
}
