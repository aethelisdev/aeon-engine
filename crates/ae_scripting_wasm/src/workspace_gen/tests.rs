// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Workspace generation, Rust script template, IDE JSON schema, and negative boundary tests.

use super::ide_configs::{RUST_SDK_LIB_REL, generate_workspace_manifests, regenerate_ide_configs};
use super::paths::{ScriptWorkspacePaths, WorkspaceGenError, validate_script_ident};
use super::templates::create_script_from_template;
use crate::toolchain::CompiledScriptLanguage;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

fn temp_project_root(label: &str) -> PathBuf {
    let seq = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ae_wasm_ws_{label}_{seq}"))
}

#[test]
fn test_validate_script_ident_accepts_clean_and_rejects_malformed() {
    assert_eq!(
        validate_script_ident("Player-Controller").expect("normalized"),
        "player_controller"
    );
    assert_eq!(
        validate_script_ident("  enemy_ai_2 ").expect("trimmed"),
        "enemy_ai_2"
    );

    // Negative / security boundary inputs must fail cleanly without panicking.
    for bad in [
        "",
        "   ",
        "../escape",
        "dir/sub",
        "123robot",
        "match",
        "fn",
        "bad name",
        "turkish_ç",
        &"a".repeat(65),
    ] {
        assert!(
            matches!(
                validate_script_ident(bad),
                Err(WorkspaceGenError::InvalidScriptName { .. })
            ),
            "expected InvalidScriptName for '{bad}'"
        );
    }
}

#[test]
fn test_workspace_manifests_and_rust_template_with_ide_configs() {
    let root = temp_project_root("rust_ws");
    let _ = fs::remove_dir_all(&root);
    let paths = ScriptWorkspacePaths::new(&root);

    // Seed fake Rust SDK entry so rust-project.json binds crate index 0 cleanly.
    let sdk_lib = paths.scripts_dir().join(RUST_SDK_LIB_REL);
    fs::create_dir_all(sdk_lib.parent().expect("sdk parent")).expect("mkdir sdk");
    fs::write(&sdk_lib, "#![no_std]\n").expect("write stub sdk");

    // Seed derived/excluded file inside Intermediate that MUST NOT affect rust-project.json.
    let derived_rs = paths
        .intermediate_script_target_dir()
        .join("generated_stub.rs");
    fs::create_dir_all(derived_rs.parent().expect("int parent")).expect("mkdir int");
    fs::write(&derived_rs, "pub fn dummy() {}\n").expect("write derived rs");

    let r1 = create_script_from_template(&paths, CompiledScriptLanguage::Rust, "player_move")
        .expect("rust template");
    assert!(r1.created_source);
    assert!(r1.primary_source.is_file());
    assert!(r1.manifest_file.as_ref().is_some_and(|p| p.is_file()));
    let generated_src = fs::read_to_string(&r1.primary_source).expect("read template");
    assert!(generated_src.contains("frame.move_xy[0]"));

    let cargo_toml = fs::read_to_string(paths.cargo_workspace_toml()).expect("Cargo.toml");
    assert!(cargo_toml.contains("members = [\"crates/*\"]"));
    assert!(cargo_toml.contains("opt-level = 1"));
    assert!(cargo_toml.contains("incremental = true"));
    assert!(cargo_toml.contains("lto = false"));

    let cargo_cfg = fs::read_to_string(paths.cargo_config_toml()).expect("config.toml");
    assert!(cargo_cfg.contains("target = \"wasm32-unknown-unknown\""));
    assert!(cargo_cfg.contains("target-dir = \"../Intermediate/script_target\""));

    // Verify valid JSON & exclusion boundary for rust-project.json.
    let rust_proj_raw = fs::read_to_string(paths.rust_project_json()).expect("rust-project.json");
    let rust_proj: Value = serde_json::from_str(&rust_proj_raw).expect("valid rust-project JSON");
    let crates = rust_proj["crates"].as_array().expect("crates array");
    assert_eq!(crates.len(), 2);
    assert_eq!(crates[0]["display_name"], "aeon_wasm_sdk");
    assert_eq!(crates[0]["is_workspace_member"], false);
    assert_eq!(crates[1]["display_name"], "player_move");
    assert_eq!(crates[1]["is_workspace_member"], true);
    assert_eq!(crates[1]["deps"][0]["crate"], 0);

    // Non-destructive protection: user edits must survive template re-invocation & IDE refresh.
    fs::write(&r1.primary_source, "// custom edited script\n").expect("edit script");
    let r1_again = create_script_from_template(&paths, CompiledScriptLanguage::Rust, "player_move")
        .expect("re-invoke without overwrite");
    assert!(!r1_again.created_source);
    assert_eq!(
        fs::read_to_string(&r1.primary_source).expect("read edited"),
        "// custom edited script\n"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_empty_workspace_produces_valid_empty_ide_configs() {
    let root = temp_project_root("empty_ws");
    let _ = fs::remove_dir_all(&root);
    let paths = ScriptWorkspacePaths::new(&root);

    generate_workspace_manifests(&paths).expect("manifests");
    regenerate_ide_configs(&paths, None).expect("ide configs");

    let rust_proj: Value = serde_json::from_str(
        &fs::read_to_string(paths.rust_project_json()).expect("rust-project.json"),
    )
    .expect("valid json");
    assert_eq!(rust_proj["crates"].as_array().expect("arr").len(), 0);
    assert!(rust_proj.get("sysroot_src").is_none());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_create_rust_script_populates_embedded_sdk_idempotently() {
    let root = temp_project_root("sdk_sync");
    let _ = fs::remove_dir_all(&root);
    let paths = ScriptWorkspacePaths::new(&root);

    let generated = create_script_from_template(&paths, CompiledScriptLanguage::Rust, "wave_ai")
        .expect("rust template");
    assert!(generated.created_source);

    let sdk_manifest = paths.sdk_dir().join("rust/aeon_wasm_sdk/Cargo.toml");
    let sdk_src_dir = paths.sdk_dir().join("rust/aeon_wasm_sdk/src");
    let sdk_lib = paths.scripts_dir().join(RUST_SDK_LIB_REL);
    let macros_manifest = paths.sdk_dir().join("rust/aeon_wasm_sdk_macros/Cargo.toml");
    assert!(sdk_manifest.is_file());
    assert!(sdk_lib.is_file());
    assert!(macros_manifest.is_file());
    for req in [
        "ui.rs",
        "ffi_ui_wasm32.rs",
        "ffi_ui_host_stub.rs",
        "sprite.rs",
        "animator.rs",
        "physics_2d.rs",
    ] {
        assert!(
            sdk_src_dir.join(req).is_file(),
            "missing embedded SDK module file {req}"
        );
    }

    let mtime_before = fs::metadata(&sdk_manifest)
        .and_then(|m| m.modified())
        .expect("mtime before");
    super::sdk_sync::sync_embedded_rust_sdk(&paths).expect("idempotent resync");
    let mtime_after = fs::metadata(&sdk_manifest)
        .and_then(|m| m.modified())
        .expect("mtime after");
    assert_eq!(mtime_before, mtime_after);

    let _ = fs::remove_dir_all(&root);
}
