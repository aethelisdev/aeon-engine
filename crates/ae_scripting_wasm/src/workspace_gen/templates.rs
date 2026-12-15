// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `#![no_std]` Rust WebAssembly starter crate generator with synchronous workspace manifest
//! and `rust-project.json` IDE configuration refresh.

use super::ide_configs::{
    RUST_CRATE_TO_SDK_REL, generate_workspace_manifests, regenerate_ide_configs,
};
use super::paths::{
    ScriptWorkspacePaths, WorkspaceGenError, validate_script_ident, write_if_missing,
};
use super::sdk_sync::sync_embedded_rust_sdk;
use crate::toolchain::CompiledScriptLanguage;
use std::path::PathBuf;

/// Outcome describing paths initialized for a newly created guest WASM script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedScriptFiles {
    /// Sanitized ASCII identifier used for directory/file naming.
    pub identifier: String,
    /// Target script source language.
    pub language: CompiledScriptLanguage,
    /// Main editable Rust script source file (`src/lib.rs`).
    pub primary_source: PathBuf,
    /// Member manifest file created alongside `primary_source` (e.g. Rust `Cargo.toml`), if any.
    pub manifest_file: Option<PathBuf>,
    /// True when `primary_source` was freshly written (false if an existing script was preserved).
    pub created_source: bool,
}

/// Initializes a starter script in `language` inside `<project_root>/Scripts`, ensures workspace
/// manifests (`Cargo.toml`, `.cargo/config.toml`) exist, and refreshes IDE configs.
///
/// Existing user source files are never overwritten (`created_source == false`).
pub fn create_script_from_template(
    paths: &ScriptWorkspacePaths,
    language: CompiledScriptLanguage,
    raw_name: &str,
) -> Result<GeneratedScriptFiles, WorkspaceGenError> {
    let ident = validate_script_ident(raw_name)?;
    generate_workspace_manifests(paths)?;

    let (primary_source, manifest_file, created_source) = match language {
        CompiledScriptLanguage::Rust => {
            sync_embedded_rust_sdk(paths)?;
            create_rust_crate(paths, &ident)?
        }
    };

    regenerate_ide_configs(paths, None)?;

    Ok(GeneratedScriptFiles {
        identifier: ident,
        language,
        primary_source,
        manifest_file,
        created_source,
    })
}

fn create_rust_crate(
    paths: &ScriptWorkspacePaths,
    ident: &str,
) -> Result<(PathBuf, Option<PathBuf>, bool), WorkspaceGenError> {
    let crate_dir = paths.rust_crates_dir().join(ident);
    let cargo_toml = crate_dir.join("Cargo.toml");
    let lib_rs = crate_dir.join("src").join("lib.rs");

    let manifest_body = format!(
        r#"[package]
name = "{ident}"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
aeon_wasm_sdk = {{ path = "{RUST_CRATE_TO_SDK_REL}" }}
"#
    );
    let src_body = render_rust_template(ident);

    write_if_missing(&cargo_toml, &manifest_body)?;
    let created = write_if_missing(&lib_rs, &src_body)?;
    Ok((lib_rs, Some(cargo_toml), created))
}

fn render_rust_template(ident: &str) -> String {
    format!(
        r#"#![no_std]

use aeon_wasm_sdk::prelude::*;

aeon_wasm_sdk::export_runtime_buffers!();

#[unsafe(no_mangle)]
pub extern "C" fn ae_on_start(_entity: u64) {{
    aeon_wasm_sdk::log_info("{ident} initialized");
}}

#[unsafe(no_mangle)]
pub extern "C" fn ae_on_update(entity: u64, dt: f32) {{
    let frame = aeon_wasm_sdk::frame_context();
    let dx = frame.move_xy[0] * 4.0 * dt;
    aeon_wasm_sdk::translate(entity, dx, 0.0, 0.0);
}}
"#
    )
}
