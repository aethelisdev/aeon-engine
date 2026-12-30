// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Inspector State
//!
//! Encapsulates the lightweight view-model entity name scratch buffer for the Scene Inspector panel.
//! Submenu, popup, Euler gimbal, hex string, HSV picker, saved palette swatches, rename sync,
//! and rename edit sessions are owned natively by `irisui::core::UiTree` and `UiScope::prop_text_synced`.

use crate::ui::scripting_types::ScriptDataInspectorEntry;
use std::path::PathBuf;

/// Lightweight persistent view-model state for the Scene Inspector panel.
#[derive(Default)]
pub struct InspectorPanelState {
    /// Current display name edit buffer of the inspected entity (synchronized automatically via [`irisui::prelude::UiScope::prop_text_synced`]).
    pub inspected_entity_name: String,
    /// Latest `(entity_bits, component_digest)` observed when drawing or polling the inspected entity.
    pub last_entity_fingerprint: Option<(u64, u64)>,
    /// Monotonic timestamp of the most recent throttled live ECS digest poll.
    pub last_live_poll_at: Option<std::time::Instant>,
    /// Working editable draft of the currently inspected `.aedata` shared data asset.
    pub aedata_draft: Option<(PathBuf, ae_plugin_api::ScriptDataAsset)>,
    /// Pending new field key input for adding fields inside the `.aedata` editor.
    pub aedata_new_field_key: String,
    /// Pending new field value type index inside the `.aedata` editor (`0..=8`).
    pub aedata_new_field_kind_idx: usize,
    /// Shared widget reflection registry synchronized from the host runtime (includes app widgets).
    pub ui_widget_registry: Option<std::sync::Arc<ae_ui::core::reflection::UiWidgetRegistry>>,
    /// Persistent curve and gradient editor selection/drag state for the `LineRenderer` card.
    pub line_editor: crate::ui::line_renderer_types::LineRendererEditorState,
}

impl InspectorPanelState {
    /// Computes `(entity_bits, component_digest)` for `selected` when alive in `world`.
    /// without resetting in-progress edits on the same file across redraws.
    pub fn sync_script_data_draft(&mut self, entry: &ScriptDataInspectorEntry) {
        match entry.asset {
            Ok(ref asset)
                if self
                    .aedata_draft
                    .as_ref()
                    .is_none_or(|(p, _)| p != &entry.path) =>
            {
                self.aedata_draft = Some((entry.path.clone(), asset.clone()));
                self.aedata_new_field_key.clear();
            }
            _ => {}
        }
    }
    /// Computes `(entity_bits, component_digest)` for `selected` when alive in `world`.
    #[must_use]
    pub fn capture_fingerprint(
        world: &ae_ecs::World,
        selected: Option<ae_ecs::Entity>,
        registry: &ae_ecs::ComponentRegistry,
    ) -> Option<(u64, u64)> {
        selected.and_then(|e| {
            registry
                .hash_entity(world, e)
                .map(|h| (e.to_bits().get(), h))
        })
    }

    /// Detects in-place component mutations (such as Play-mode physics or live plugins) on the
    /// inspected entity without requiring structural or undo-history changes.
    ///
    /// Enforces `min_interval` between digest evaluations when previously polled, updating the
    /// stored fingerprint and returning `true` only when the component state changed.
    pub fn sync_live_changes_at(
        &mut self,
        world: &ae_ecs::World,
        selected: Option<ae_ecs::Entity>,
        registry: &ae_ecs::ComponentRegistry,
        now: std::time::Instant,
        min_interval: std::time::Duration,
    ) -> bool {
        if self
            .last_live_poll_at
            .is_some_and(|prev| now.saturating_duration_since(prev) < min_interval)
        {
            return false;
        }
        self.last_live_poll_at = Some(now);
        match Self::capture_fingerprint(world, selected, registry) {
            next if next != self.last_entity_fingerprint => {
                self.last_entity_fingerprint = next;
                true
            }
            _ => false,
        }
    }
}

/// Semantic alias for [`InspectorPanelState`].
pub type InspectorState = InspectorPanelState;

/// Synchronizes visible Inspector live component polling (`33 ms` in Edit, `250 ms` in Play/Paused)
/// without intermediate bindings in callers.
pub(crate) fn sync_inspector_live_changes(
    host: &mut irisui::workbench::WorkbenchHost<crate::ui::panel_registry::EditorPanelApp>,
    params: &crate::ui::types::EditorUiRenderParams<'_>,
) {
    if host.is_panel_visible(&crate::ui::panel_layout::PanelId::Inspector)
        && !host.wants_keyboard_input()
        && !host.ui_inspection_summary().popup_active
        && host
            .panel_state_mut::<InspectorPanelState>(&crate::ui::panel_layout::PanelId::Inspector)
            .is_some_and(|inspector| {
                inspector.sync_live_changes_at(
                    params.world,
                    params.editor_state.primary_selected(),
                    params.editor_state.component_registry,
                    std::time::Instant::now(),
                    if *params.mode == ae_core::modules::EngineMode::Edit {
                        std::time::Duration::from_millis(33)
                    } else {
                        std::time::Duration::from_millis(250)
                    },
                )
            })
    {
        host.tag_redraw(crate::ui::panel_layout::PanelId::Inspector);
    }
}
