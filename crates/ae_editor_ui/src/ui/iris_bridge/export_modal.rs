// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular `File -> Export Project...` window exposing full `ae_export` capabilities
//! (target metadata, world selection, 7-category budgets, toolchain preflight, and cook reports).

pub mod scenes_tab;
pub mod styles;
pub mod tabs;
pub mod types;
pub mod view;

#[cfg(test)]
mod tests;

pub use ae_export::{ProjectSceneManifestState, SceneManifestEntryDraft};
pub use types::{
    EXPORT_ICON_PREVIEW_TEXTURE_ID, EXPORT_MODAL_TAG, EXPORT_WINDOW_ID, ExportDialogState,
    ExportReportSummary, ExportToolchainSnapshot, ExportUiAction, ExportWorldOption,
    export_window_spec,
};
pub use view::{render_export_project_body, render_export_project_modal};
