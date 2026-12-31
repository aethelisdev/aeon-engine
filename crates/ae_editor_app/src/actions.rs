// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side editor UI action dispatcher and I/O adapters.
//!
//! Consumes [`ae_editor_ui::ui::EngineUiAction`] commands emitted by UI panels and wires
//! [`ae_scene`], [`ae_editor`], [`ae_assets`], and OS dialogs onto [`crate::session::EditorSession`].

pub mod animator;
pub mod asset_import;
pub mod dialogs;
pub mod dispatcher;
pub mod export;
mod io_dispatch;
pub mod line_renderer;
pub mod physics_2d;
pub mod play_session;
pub mod scene_io;
pub mod scripting;
pub mod spawning;
pub mod ui_designer;
mod ui_dialogs;
pub mod ui_import_export;
#[cfg(test)]
mod ui_import_export_tests;
pub mod ui_live_push;

pub use dispatcher::process_ui_actions;
