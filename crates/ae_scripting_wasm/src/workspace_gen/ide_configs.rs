// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generators for `Scripts/Cargo.toml`, `Scripts/.cargo/config.toml`, single-root
//! `Scripts/rust-project.json`, and deterministic `Scripts/compile_commands.json`.

use super::paths::{
    EXCLUDED_SCRIPT_SCAN_DIRS, ScriptWorkspacePaths, WorkspaceGenError, normalize_rel_posix_path,
    write_if_changed,
};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// Relative SDK path from `Scripts/` root to the Rust SDK crate root module.
pub const RUST_SDK_LIB_REL: &str = ".aeon/sdk/rust/aeon_wasm_sdk/src/lib.rs";

/// Relative SDK path from `Scripts/crates/<member>/` to the Rust SDK crate directory.
pub const RUST_CRATE_TO_SDK_REL: &str = "../../.aeon/sdk/rust/aeon_wasm_sdk";

const WORKSPACE_CARGO_TOML: &str = r#"[workspace]
resolver = "2"
members = ["crates/*"]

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

#[derive(Serialize)]
struct CompileCommandEntry {
    directory: String,
    file: String,
    arguments: Vec<String>,
}

#[derive(Clone, Copy)]
enum NativeUnitKind {
    C,
    Cpp,
}

/// Ensures `Scripts/Cargo.toml` and `Scripts/.cargo/config.toml` exist with fast WASM dev profiles
/// (`incremental = true`, `opt-level = 1`, `lto = false`, `target-dir = "../Intermediate/script_target"`).
pub fn generate_workspace_manifests(paths: &ScriptWorkspacePaths) -> Result<(), WorkspaceGenError> {
    paths.ensure_base_dirs()?;
    write_if_changed(&paths.cargo_workspace_toml(), WORKSPACE_CARGO_TOML)?;
    write_if_changed(&paths.cargo_config_toml(), WORKSPACE_CARGO_CONFIG_TOML)?;
    Ok(())
}

/// Regenerates unified single-root IDE databases (`Scripts/rust-project.json` and
/// `Scripts/compile_commands.json`) deterministically from discovered script sources.
pub fn regenerate_ide_configs(
    paths: &ScriptWorkspacePaths,
    rust_sysroot_src: Option<&Path>,
) -> Result<(), WorkspaceGenError> {
    paths.ensure_base_dirs()?;
    let rust_json = build_rust_project_json(paths, rust_sysroot_src)?;
    write_if_changed(&paths.rust_project_json(), &rust_json)?;

    let compile_json = build_compile_commands_json(paths)?;
    write_if_changed(&paths.compile_commands_json(), &compile_json)?;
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

fn build_compile_commands_json(paths: &ScriptWorkspacePaths) -> Result<String, WorkspaceGenError> {
    let scripts_dir = paths.scripts_dir();
    let dir_str = fs::canonicalize(&scripts_dir)
        .unwrap_or_else(|_| scripts_dir.clone())
        .to_string_lossy()
        .into_owned();

    let units = discover_c_cpp_units(&scripts_dir);
    let mut entries = Vec::with_capacity(units.len());

    for (rel_file, kind) in units {
        let stem = Path::new(&rel_file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("script");
        let obj_rel = match kind {
            NativeUnitKind::C => format!("../Intermediate/script_target/c_obj/{stem}.o"),
            NativeUnitKind::Cpp => format!("../Intermediate/script_target/cpp_obj/{stem}.o"),
        };
        let arguments = match kind {
            NativeUnitKind::C => vec![
                "clang".to_owned(),
                "--target=wasm32".to_owned(),
                "-std=c11".to_owned(),
                "-O1".to_owned(),
                "-nostdlib".to_owned(),
                "-fno-builtin".to_owned(),
                "-Wall".to_owned(),
                "-Wextra".to_owned(),
                "-I".to_owned(),
                ".aeon/sdk/c".to_owned(),
                "-c".to_owned(),
                rel_file.clone(),
                "-o".to_owned(),
                obj_rel,
            ],
            NativeUnitKind::Cpp => vec![
                "clang++".to_owned(),
                "--target=wasm32".to_owned(),
                "-std=c++20".to_owned(),
                "-O1".to_owned(),
                "-nostdlib".to_owned(),
                "-fno-exceptions".to_owned(),
                "-fno-rtti".to_owned(),
                "-Wall".to_owned(),
                "-Wextra".to_owned(),
                "-I".to_owned(),
                ".aeon/sdk/cpp".to_owned(),
                "-I".to_owned(),
                ".aeon/sdk/c".to_owned(),
                "-c".to_owned(),
                rel_file.clone(),
                "-o".to_owned(),
                obj_rel,
            ],
        };
        entries.push(CompileCommandEntry {
            directory: dir_str.clone(),
            file: rel_file,
            arguments,
        });
    }

    let mut json = serde_json::to_string_pretty(&entries)?;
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

fn discover_c_cpp_units(scripts_dir: &Path) -> Vec<(String, NativeUnitKind)> {
    let mut found = Vec::new();
    collect_c_cpp_recursive(scripts_dir, scripts_dir, &mut found);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn collect_c_cpp_recursive(
    scripts_dir: &Path,
    dir: &Path,
    out: &mut Vec<(String, NativeUnitKind)>,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if path.is_dir() {
            let excluded = path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| EXCLUDED_SCRIPT_SCAN_DIRS.contains(&n));
            if !excluded {
                collect_c_cpp_recursive(scripts_dir, &path, out);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase);
        let kind = match ext.as_deref() {
            Some("c") => NativeUnitKind::C,
            Some("cpp" | "cc" | "cxx") => NativeUnitKind::Cpp,
            _ => continue,
        };
        let rel =
            normalize_rel_posix_path(path.strip_prefix(scripts_dir).unwrap_or(path.as_path()));
        out.push((rel, kind));
    }
}