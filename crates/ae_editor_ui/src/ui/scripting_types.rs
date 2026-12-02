// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scripting editor UI status snapshots and script creation descriptors.

/// Supported guest script languages created via the editor Asset Browser menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CreateScriptLanguage {
    /// Compiled `#![no_std]` Rust WebAssembly component crate under `Scripts/crates/`.
    Rust,
    /// Dynamic interpreted Rhai behavior script (`.rhai`).
    Rhai,
}

/// Live scripting toolchain & Play-pause state forwarded per frame to the top menu bar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorScriptingStatus {
    /// `true` when editor Play simulation is locked paused via the top-bar Pause button.
    pub is_play_paused: bool,
    /// `true` while a background `Scripts/` Rust-to-WASM compilation pass is running.
    pub is_script_compiling: bool,
}