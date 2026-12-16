// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular UI script extension boundary (`UiReadCache`, `UiWriteShadow`, `UiScriptCommand`,
//! `UiScriptEvent`) riding solely on `ExtensionReadRegistry`, `ExtensionCommandQueue`, and
//! `invoke_extension_hook`.

/// Capacity-retaining sorted read cache and intra-tick overlay resolvers.
pub mod cache;
/// Deferred FIFO UI command payloads implementing [`crate::ExtensionCommand`].
pub mod commands;
/// Per-lane write-through shadow overlay preserving deterministic intra-tick read continuity.
pub mod shadow;
#[cfg(test)]
mod tests;
/// POD UI script value/enum/event contracts shared cleanly across scripting backends.
pub mod types;

pub use cache::{
    MAX_UI_FOCUS_PLAYERS, UiReadCache, UiVirtualListSnapshot, resolve_ui_collection_len,
    resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale, resolve_ui_screen_depth,
    resolve_ui_theme, resolve_ui_top_screen, resolve_ui_virtual_list_count, resolve_ui_vm_prop,
    resolve_ui_vm_prop_ref, resolve_ui_widget_prop, resolve_ui_widget_prop_ref,
};
pub use commands::UiScriptCommand;
pub use shadow::UiWriteShadow;
pub use types::{
    UiScriptDragKind, UiScriptEvent, UiScriptLayerKind, UiScriptPropKind, UiScriptValue,
    sanitize_ui_color,
};
