// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronizes the bundled `#![no_std]` `aeon_wasm_sdk` and `aeon_wasm_sdk_macros` crates
//! into `<project_root>/Scripts/.aeon/sdk/rust/` so generated Rust WASM script workspaces
//! compile out of the box without requiring external registry downloads.

use super::paths::{ScriptWorkspacePaths, WorkspaceGenError, create_dir_all_ctx, write_if_changed};
use std::path::Path;

const EMBEDDED_RUST_SDK_FILES: &[(&str, &str)] = &[
    (
        "aeon_wasm_sdk/Cargo.toml",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/Cargo.toml"),
    ),
    (
        "aeon_wasm_sdk/src/lib.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/lib.rs"),
    ),
    (
        "aeon_wasm_sdk/src/animator.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/animator.rs"),
    ),
    (
        "aeon_wasm_sdk/src/physics_2d.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/physics_2d.rs"),
    ),
    (
        "aeon_wasm_sdk/src/sprite.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/sprite.rs"),
    ),
    (
        "aeon_wasm_sdk/src/line.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/line.rs"),
    ),
    (
        "aeon_wasm_sdk/src/scene.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/scene.rs"),
    ),
    (
        "aeon_wasm_sdk/src/session.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/session.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ui.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ui.rs"),
    ),
    (
        "aeon_wasm_sdk/src/prelude.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/prelude.rs"),
    ),
    (
        "aeon_wasm_sdk/src/runtime.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/runtime.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_sprite_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_sprite_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_line_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_line_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_animator_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_animator_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_ui_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_ui_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_scene_host_stub.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_scene_host_stub.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_sprite_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_sprite_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_line_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_line_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_animator_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_animator_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_ui_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_ui_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/ffi_scene_wasm32.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/ffi_scene_wasm32.rs"),
    ),
    (
        "aeon_wasm_sdk/src/gameplay.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/gameplay.rs"),
    ),
    (
        "aeon_wasm_sdk/src/timer.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/timer.rs"),
    ),
    (
        "aeon_wasm_sdk/src/wire.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/wire.rs"),
    ),
    (
        "aeon_wasm_sdk/src/world.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk/src/world.rs"),
    ),
    (
        "aeon_wasm_sdk_macros/Cargo.toml",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk_macros/Cargo.toml"),
    ),
    (
        "aeon_wasm_sdk_macros/src/lib.rs",
        include_str!("../../../../sdk/rust/aeon_wasm_sdk_macros/src/lib.rs"),
    ),
];

/// Materializes or updates the bundled Rust guest SDK inside
/// `<project_root>/Scripts/.aeon/sdk/rust/`, preserving unchanged file mtimes.
///
/// # Errors
/// Returns [`WorkspaceGenError`] if any parent directory or SDK source file cannot be written.
pub fn sync_embedded_rust_sdk(paths: &ScriptWorkspacePaths) -> Result<(), WorkspaceGenError> {
    let rust_sdk_root = paths.sdk_dir().join("rust");
    sync_sdk_files_at(&rust_sdk_root)
}

fn sync_sdk_files_at(rust_sdk_root: &Path) -> Result<(), WorkspaceGenError> {
    for &(rel_path, contents) in EMBEDDED_RUST_SDK_FILES {
        let dest = rust_sdk_root.join(rel_path);
        if let Some(parent) = dest.parent() {
            create_dir_all_ctx(parent)?;
        }
        // Embedded SDK crates live beneath `Scripts/` and inherit its `[workspace]` root;
        // keeping standalone `[workspace]` tables inside `.aeon/sdk/rust/*` causes Cargo to abort
        // with "multiple workspace roots found in the same workspace".
        let adjusted = if rel_path.ends_with("Cargo.toml") {
            strip_standalone_workspace_header(contents)
        } else {
            None
        };
        let payload = adjusted.as_deref().unwrap_or(contents);
        write_if_changed(&dest, payload)?;
    }
    Ok(())
}

fn strip_standalone_workspace_header(manifest: &str) -> Option<String> {
    let mut out = String::with_capacity(manifest.len());
    let mut stripped = false;
    for line in manifest.lines() {
        if line.trim() == "[workspace]" {
            stripped = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    stripped.then_some(out)
}
