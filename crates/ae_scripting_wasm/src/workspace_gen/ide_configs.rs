// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generators for `Scripts/Cargo.toml`, `Scripts/.cargo/config.toml`, and unified single-root
//! `Scripts/rust-project.json`.

use super::paths::{
    ScriptWorkspacePaths, WorkspaceGenError, normalize_rel_posix_path, write_if_changed,
};
use serde::Serialize;
use std::fs;
use std::path::Path;

/// Relative SDK path from `Scripts/` root to the Rust SDK crate root module.
pub const RUST_SDK_LIB_REL: &str = ".aeon/sdk/rust/aeon_wasm_sdk/src/lib.rs";

/// Relative SDK path from `Scripts/crates/<member>/` to the Rust SDK crate directory.
pub const RUST_CRATE_TO_SDK_REL: &str = "../../.aeon/sdk/rust/aeon_wasm_sdk";

const WORKSPACE_CARGO_TOML: &str = r#"[workspace]
resolver = "2"
members = ["crates/*"]
exclude = [".aeon"]

[profile.dev]
opt-level = 1
incremental = true
lto = false
panic = "abort"

[profile.release]
opt-level = 1
incremental = true
lto = false
panic = "abort"
"#;

const WORKSPACE_CARGO_CONFIG_TOML: &str = r#"[build]
target = "wasm32-unknown-unknown"
target-dir = "../Intermediate/script_target"
"#;

#[derive(Serialize)]
struct RustProjectFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    sysroot_src: Option<String>,
    crates: Vec<RustProjectCrate>,
}

#[derive(Serialize)]
struct RustProjectCrate {
    display_name: String,
    root_module: String,
    edition: &'static str,
    deps: Vec<RustProjectDep>,
    is_workspace_member: bool,
}

#[derive(Serialize)]
struct RustProjectDep {
    #[serde(rename = "crate")]
    crate_index: usize,
    name: &'static str,
}

/// Ensures `Scripts/Cargo.toml` and `Scripts/.cargo/config.toml` exist with fast WASM dev profiles
/// (`incremental = true`, `opt-level = 1`, `lto = false`, `target-dir = "../Intermediate/script_target"`).
pub fn generate_workspace_manifests(paths: &ScriptWorkspacePaths) -> Result<(), WorkspaceGenError> {
    paths.ensure_base_dirs()?;
    write_if_changed(&paths.cargo_workspace_toml(), WORKSPACE_CARGO_TOML)?;
    write_if_changed(&paths.cargo_config_toml(), WORKSPACE_CARGO_CONFIG_TOML)?;
    Ok(())
}

/// Regenerates unified single-root `Scripts/rust-project.json` deterministically from discovered
/// Rust guest script crates.
pub fn regenerate_ide_configs(
    paths: &ScriptWorkspacePaths,
    rust_sysroot_src: Option<&Path>,
) -> Result<(), WorkspaceGenError> {
    paths.ensure_base_dirs()?;
    let rust_json = build_rust_project_json(paths, rust_sysroot_src)?;
    write_if_changed(&paths.rust_project_json(), &rust_json)?;
    Ok(())
}

fn build_rust_project_json(
    paths: &ScriptWorkspacePaths,
    rust_sysroot_src: Option<&Path>,
) -> Result<String, WorkspaceGenError> {
    let mut crates = Vec::new();
    let sdk_abs = paths.scripts_dir().join(RUST_SDK_LIB_REL);
    let has_sdk = sdk_abs.is_file();
    if has_sdk {
        crates.push(RustProjectCrate {
            display_name: "aeon_wasm_sdk".to_owned(),
            root_module: RUST_SDK_LIB_REL.to_owned(),
            edition: "2024",
            deps: Vec::new(),
            is_workspace_member: false,
        });
    }

    for (member_name, rel_root_mod) in discover_rust_member_crates(&paths.scripts_dir()) {
        let deps = if has_sdk {
            vec![RustProjectDep {
                crate_index: 0,
                name: "aeon_wasm_sdk",
            }]
        } else {
            Vec::new()
        };
        crates.push(RustProjectCrate {
            display_name: member_name,
            root_module: rel_root_mod,
            edition: "2024",
            deps,
            is_workspace_member: true,
        });
    }

    let doc = RustProjectFile {
        sysroot_src: rust_sysroot_src.map(normalize_rel_posix_path),
        crates,
    };
    let mut json = serde_json::to_string_pretty(&doc)?;
    json.push('\n');
    Ok(json)
}

fn discover_rust_member_crates(scripts_dir: &Path) -> Vec<(String, String)> {
    let crates_dir = scripts_dir.join("crates");
    let Ok(rd) = fs::read_dir(&crates_dir) else {
        return Vec::new();
    };
    let mut members = Vec::new();
    for entry in rd.flatten() {
        let crate_dir = entry.path();
        if !crate_dir.is_dir() {
            continue;
        }
        let lib_rs = crate_dir.join("src").join("lib.rs");
        let cargo_toml = crate_dir.join("Cargo.toml");
        if !(lib_rs.is_file() && cargo_toml.is_file()) {
            continue;
        }
        let Some(name) = crate_dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let rel =
            normalize_rel_posix_path(lib_rs.strip_prefix(scripts_dir).unwrap_or(lib_rs.as_path()));
        members.push((name.to_owned(), rel));
    }
    members.sort_by(|a, b| a.0.cmp(&b.0));
    members
}
