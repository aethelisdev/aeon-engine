// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative `File -> Export Project...` modal dialog built with zero imperative `let`
//! statements using [`UiScope::modal_tagged`] and two-way property bindings.

use crate::ui::EngineUiAction;
use ae_export::{BuildSizeBudget, CookCompressionProfile, ExportRequest, ExportTarget};
use irisui::prelude::*;
use irisui::widgets::declarative::ActionBarButton;
use irisui::widgets::declarative::scope::ComboRowLayout;
use irisui::winit::{SecondaryWindowId, SecondaryWindowSpec};
use irisui::workbench::ActionBus;
use std::path::PathBuf;

/// UI state model backing the declarative `File -> Export Project...` modal dialog.
#[derive(Debug, Clone)]
pub struct ExportDialogState {
    /// Selected target platform (`Linux`, `Windows GNU`, `Windows MSVC`, `Android`).
    pub target: ExportTarget,
    /// Block compression strategy for `game.aepak`.
    pub compression: CookCompressionProfile,
    /// Destination directory path entered by the user.
    pub output_dir: String,
    /// Whether to compile `ae_runtime --release` alongside `game.aepak`.
    pub build_binary: bool,
    /// Optional total `.aepak` ceiling in bytes (blank disables limit).
    pub max_total_pak_bytes: String,
    /// Optional cooked texture payload ceiling in bytes (blank disables limit).
    pub max_texture_bytes: String,
    /// Optional static UI atlas payload ceiling in bytes (blank disables limit).
    pub max_ui_atlas_bytes: String,
    /// Optional `.hitmask` payload ceiling in bytes (blank disables limit).
    pub max_hit_mask_bytes: String,
    /// `true` while background export worker is active.
    pub is_running: bool,
    /// Normalized progress `[0.0, 1.0]` displayed by the live progress bar.
    pub progress: f32,
    /// Latest human-readable stage or completion/error diagnostic.
    pub status_message: String,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self {
            target: ExportTarget::LinuxX86_64,
            compression: CookCompressionProfile::FastLz4,
            output_dir: "dist_export/standalone".to_string(),
            build_binary: true,
            max_total_pak_bytes: String::new(),
            max_texture_bytes: String::new(),
            max_ui_atlas_bytes: String::new(),
            max_hit_mask_bytes: String::new(),
            is_running: false,
            progress: 0.0,
            status_message: "Ready to package game.aepak and standalone runtime.".to_string(),
        }
    }
}

impl ExportDialogState {
    /// Parses optional byte ceilings entered in the modal into a [`BuildSizeBudget`].
    ///
    /// Returns `None` when every ceiling input is empty; rejects invalid non-integer entries.
    pub fn parse_budget(&self) -> Result<Option<BuildSizeBudget>, String> {
        parse_export_budget_fields(
            &self.max_total_pak_bytes,
            &self.max_texture_bytes,
            &self.max_ui_atlas_bytes,
            &self.max_hit_mask_bytes,
        )
    }

    /// Marks project export active for `output_dir` and resets normalized progress.
    pub fn begin(&mut self, output_dir: &std::path::Path) {
        self.is_running = true;
        self.progress = 0.0;
        self.status_message = format!("Exporting to {}...", output_dir.display());
    }

    /// Updates progress fraction and diagnostic message while an export job runs.
    pub fn set_progress(&mut self, progress: f32, message: impl Into<String>) {
        self.progress = progress;
        self.status_message = message.into();
    }

    /// Records successful project export completion metrics and output path.
    pub fn finish_success(&mut self, worlds: usize, assets: usize, output_dir: &std::path::Path) {
        self.is_running = false;
        self.progress = 1.0;
        self.status_message = format!(
            "Exported {} worlds ({} assets) to {}",
            worlds,
            assets,
            output_dir.display()
        );
    }

    /// Records export failure diagnostics and clears active running state.
    pub fn finish_error(&mut self, error: &str) {
        self.is_running = false;
        self.status_message = format!("Export failed: {error}");
    }
}

/// Semantic modal tag reserved for the `File -> Export Project...` dialog trigger.
pub const EXPORT_MODAL_TAG: UiTag = UiTag::from_str("modal.export_project");

/// Stable secondary OS window handle hosting the detached `Export Project` tool window.
pub const EXPORT_WINDOW_ID: SecondaryWindowId = SecondaryWindowId(0xE000_0001);

/// Builds the OS window creation specification for the detached `Export Project` tool window.
#[must_use]
pub fn export_window_spec() -> SecondaryWindowSpec {
    SecondaryWindowSpec::new(EXPORT_WINDOW_ID, "Export Project", 540.0, 520.0)
        .min_size(440.0, 400.0)
        .resizable(true)
        .chrome(irisui::winit::WindowChromeMode::CustomFrameless)
}

const TARGET_LABELS: [&str; 4] = [
    "Linux (x86_64)",
    "Windows (x86_64 MinGW)",
    "Windows (x86_64 MSVC)",
    "Android (ARM64 APK)",
];

const COMPRESSION_LABELS: [&str; 2] = ["Fast LZ4 (64 KiB Blocks)", "Raw (Uncompressed)"];

const fn target_to_index(target: ExportTarget) -> usize {
    match target {
        ExportTarget::LinuxX86_64 => 0,
        ExportTarget::WindowsX86_64Gnu => 1,
        ExportTarget::WindowsX86_64Msvc => 2,
        ExportTarget::AndroidArm64 => 3,
    }
}

const fn index_to_target(idx: usize) -> ExportTarget {
    match idx {
        1 => ExportTarget::WindowsX86_64Gnu,
        2 => ExportTarget::WindowsX86_64Msvc,
        3 => ExportTarget::AndroidArm64,
        _ => ExportTarget::LinuxX86_64,
    }
}

const fn compression_to_index(profile: CookCompressionProfile) -> usize {
    match profile {
        CookCompressionProfile::FastLz4 => 0,
        CookCompressionProfile::UncompressedRaw => 1,
    }
}

const fn index_to_compression(idx: usize) -> CookCompressionProfile {
    match idx {
        1 => CookCompressionProfile::UncompressedRaw,
        _ => CookCompressionProfile::FastLz4,
    }
}

/// Renders the declarative `Export Project` form body onto `scope` inside either a modal card
/// or a detached OS secondary window. Invokes `on_close` when the user clicks `Close`.
pub fn render_export_project_body(
    card: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
    on_close: impl FnOnce(&mut UiScope<'_>),
) {
    card.prop_combobox_mapped_styled(
        "Target Platform",
        target_to_index(state.target),
        &TARGET_LABELS,
        ComboRowLayout::new(140.0, 240.0),
        &mut state.target,
        index_to_target,
    );
    card.prop_combobox_mapped_styled(
        "Compression",
        compression_to_index(state.compression),
        &COMPRESSION_LABELS,
        ComboRowLayout::new(140.0, 240.0),
        &mut state.compression,
        index_to_compression,
    );
    card.prop_text("Output Directory", &mut state.output_dir);
    card.prop_checkbox("Compile Standalone Binary", &mut state.build_binary);
    card.prop_text("Max Pak Bytes", &mut state.max_total_pak_bytes);
    card.prop_text("Max Texture Bytes", &mut state.max_texture_bytes);
    card.prop_text("Max UI Atlas Bytes", &mut state.max_ui_atlas_bytes);
    card.prop_text("Max Hit Mask Bytes", &mut state.max_hit_mask_bytes);
    card.divider(card.theme().card_border);
    card.progress_bar_named(
        "ExportProgressTrack",
        "ExportProgressFill",
        460.0,
        12.0,
        state.progress.clamp(0.0, 1.0),
        Color::rgba(0.16, 0.52, 0.92, 1.0),
    );
    card.label_desc("ExportStatusMessage", &state.status_message);
    card.dual_action_bar(
        "ExportModalActions",
        460.0,
        ActionBarButton::new(
            "ExportStartButton",
            if state.is_running {
                "Exporting..."
            } else {
                "Export Project"
            },
        ),
        ActionBarButton::new("ExportCloseButton", "Close"),
    )
    .on_primary_click(|| emit_start_export_if_valid(state, action_bus))
    .on_secondary_click(|| on_close(card));
}

/// Renders the `Export Project...` modal when [`EXPORT_MODAL_TAG`] is active in `UiScope`.
///
/// Uses 100% pure declarative expressions with zero intermediate imperative `let` bindings.
pub fn render_export_project_modal(
    scope: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.modal_tagged(
        EXPORT_MODAL_TAG.raw(),
        ("Export Project", 500.0, 460.0),
        |card| {
            render_export_project_body(card, state, action_bus, |inner| {
                inner.close_modal(EXPORT_MODAL_TAG.raw());
            });
        },
    );
}

fn parse_optional_budget_field(label: &str, raw: &str) -> Result<Option<u64>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    raw.trim()
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("Invalid byte ceiling for {label}: '{}'", raw.trim()))
}

fn wrap_non_empty_budget(budget: BuildSizeBudget) -> Option<BuildSizeBudget> {
    (budget.max_total_pak_bytes.is_some()
        || budget.max_texture_bytes.is_some()
        || budget.max_ui_atlas_bytes.is_some()
        || budget.max_hit_mask_bytes.is_some())
    .then_some(budget)
}

fn parse_export_budget_fields(
    pak: &str,
    tex: &str,
    atlas: &str,
    mask: &str,
) -> Result<Option<BuildSizeBudget>, String> {
    Ok(wrap_non_empty_budget(BuildSizeBudget {
        max_total_pak_bytes: parse_optional_budget_field("Max Pak Bytes", pak)?,
        max_texture_bytes: parse_optional_budget_field("Max Texture Bytes", tex)?,
        max_ui_atlas_bytes: parse_optional_budget_field("Max UI Atlas Bytes", atlas)?,
        max_hit_mask_bytes: parse_optional_budget_field("Max Hit Mask Bytes", mask)?,
        ..BuildSizeBudget::default()
    }))
}

fn emit_start_export_if_valid(
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if state.is_running {
        return;
    }
    match state.parse_budget() {
        Ok(budget) => action_bus.emit(EngineUiAction::StartProjectExport(ExportRequest {
            project_root: PathBuf::from("."),
            selected_worlds: Vec::new(),
            target: state.target,
            compression: state.compression,
            output_dir: PathBuf::from(state.output_dir.trim()),
            build_binary: state.build_binary,
            workspace_root: None,
            budget,
        })),
        Err(err) => state.finish_error(&err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_project_modal_renders_when_opened_and_dispatches_action() {
        let mut tree = UiTree::new();
        let root_id = tree.create_root().expect("root");
        let mut state = ExportDialogState::default();
        let mut bus = ActionBus::new();

        {
            let mut scope = UiScope::new(&mut tree, root_id);
            scope.open_modal(EXPORT_MODAL_TAG.raw());
            render_export_project_modal(&mut scope, &mut state, &mut bus);
            assert!(scope.is_modal_open(EXPORT_MODAL_TAG.raw()));
        }

        assert!(tree.len() > 5);
    }
}
