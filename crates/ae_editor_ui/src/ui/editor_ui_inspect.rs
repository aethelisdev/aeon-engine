// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read-only inspection and layout query helpers on [`super::EngineUi`], keeping
//! `editor_ui.rs` focused on frame rendering and strictly under module line limits.

use super::editor_ui::EngineUi;
use super::panel_layout::PanelId;

impl EngineUi {
    /// Returns a concise read-only telemetry summary of the retained UI without exposing `UiTree`.
    #[must_use]
    pub fn ui_inspection_summary(&self) -> irisui::workbench::UiInspectionSummary {
        self.host.ui_inspection_summary()
    }

    /// Captures a filtered node & tag-bounds snapshot of the active UI for automation or diagnostics.
    #[must_use]
    pub fn inspect_ui_nodes(
        &self,
        filter: &irisui::workbench::UiDumpFilter<'_>,
    ) -> irisui::workbench::UiTreeDump {
        self.host.inspect_ui_nodes(filter)
    }

    /// Resolves the bounding rectangle for a semantic widget `tag`, if laid out with non-zero size.
    #[must_use]
    pub fn resolve_tag_rect(&self, tag: u64) -> Option<irisui::core::Rect> {
        self.host.resolve_tag_rect(tag)
    }

    /// Resolves the non-zero bounding rectangle for the `index`-th widget matching `name` or text.
    #[must_use]
    pub fn resolve_widget_rect(&self, name: &str, index: usize) -> Option<irisui::core::Rect> {
        self.host.resolve_widget_rect(name, index)
    }

    /// Returns resolved logical viewport dimensions `[width, height]`, if initialized.
    #[must_use]
    pub fn logical_screen_size(&self) -> Option<[f32; 2]> {
        self.host.logical_screen_size()
    }

    /// Returns an immutable reference to the authoritative dock state.
    #[must_use]
    pub fn dock_state(&self) -> &irisui::dock::DockState<PanelId> {
        self.host.dock_state()
    }

    /// Returns `true` when the diagnostic Stats panel is currently docked open.
    #[must_use]
    pub fn is_stats_panel_open(&self) -> bool {
        self.host.is_panel_open(&PanelId::Stats)
    }
}
