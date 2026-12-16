// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular UI script extension boundary (`UiReadCache`, `UiWriteShadow`, `UiScriptCommand`,
//! `UiScriptEvent`) riding solely on `ExtensionReadRegistry`, `ExtensionCommandQueue`, and
//! `invoke_extension_hook`.

pub mod cache;
pub mod commands;
pub mod shadow;
#[cfg(test)]
mod tests;
pub mod types;

pub use cache::{
    MAX_UI_FOCUS_PLAYERS, UiReadCache, UiVirtualListSnapshot, resolve_ui_collection_len,
    resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale, resolve_ui_screen_depth,
    resolve_ui_theme, resolve_ui_top_screen, resolve_ui_virtual_list_count, resolve_ui_vm_prop,
    resolve_ui_widget_prop,
};
pub use commands::UiScriptCommand;
pub use shadow::UiWriteShadow;
pub use types::{
    UiScriptDragKind, UiScriptEvent, UiScriptLayerKind, UiScriptPropKind, UiScriptValue,
    sanitize_ui_color,
};
