// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Bridge (`iris_bridge::ui_designer`)
//!
//! Renders the interactive virtual canvas HUD & UI Designer studio using
//! `irisui_widgets::PanZoomViewport` and direct `ActionBus<EngineUiAction>` dispatch.
//!
//! Semantic tag constants and constructors are centralized in [`tags`] and re-exported below.

pub mod canvas;
pub mod editors;
pub mod layout_actions;
pub mod nine_slice_editor;
pub mod outliner;
pub mod panel;
pub mod panes;
pub mod popups;
pub mod tags;
#[cfg(test)]
mod tests;
pub mod toolbar;
pub mod types;

pub use panel::build_ui_designer_panel;
pub use tags::*;
pub use types::{
    CanvasAspectRatio, UiAssetImportKind, UiDesignerAssetKind, UiDesignerDraftInputs,
    UiDesignerHostAction, UiDesignerPanelState, UiDesignerState, UiDragState, UiElementType,
};
