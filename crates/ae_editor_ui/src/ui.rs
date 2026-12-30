// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Editor UI Subsystem
//!
//! Root module orchestrating editor panels, docking layouts, Iris UI overlays,
//! themes, modal dialogs, and the [`EngineUi`] consumer facade.

pub mod editor_ui;
mod editor_ui_inspect;
pub mod icons;
pub mod iris_bridge;
pub mod line_renderer_types;
pub mod panel_layout;
pub mod panel_registry;
pub mod physics_2d_types;
pub mod scripting_types;
pub mod secondary_windows;
pub mod types;

// Re-exports for engine consumption
pub use editor_ui::EngineUi;
pub use iris_bridge::hierarchy::HierarchyRow;
pub use line_renderer_types::{LineRendererEditorState, LineUiAction};
pub use panel_layout::PanelId;
pub use physics_2d_types::{EditorPhysics2DContext, Physics2DUiAction};
pub use scripting_types::{
    CreateScriptLanguage, EditorScriptingContext, EditorScriptingStatus, ScriptDataInspectorEntry,
    ScriptInspectorAction,
};
pub use secondary_windows::{
    SECONDARY_WIN_TAG_CLOSE, SECONDARY_WIN_TAG_DOCK_BACK, SECONDARY_WIN_TAG_FULLSCREEN,
    SECONDARY_WIN_TAG_MAXIMIZE, SECONDARY_WIN_TAG_MINIMIZE, SecondaryWindowHostData,
};
pub use types::{
    AnimatorUiAction, ConsoleEntry, EditorTelemetrySnapshot, EditorUiRenderParams, EngineUiAction,
    UiAssetImportKind, UiDesignerAssetKind, UiDesignerHostAction, UiElementType,
};
