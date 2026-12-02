// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-language WebAssembly starter templates (`Rust`, `C`, `C++`, `Zig`) with synchronous
//! workspace manifest and IDE configuration refresh.

use super::ide_configs::{
    RUST_CRATE_TO_SDK_REL, generate_workspace_manifests, regenerate_ide_configs,
};
use super::paths::{
    ScriptWorkspacePaths, WorkspaceGenError, validate_script_ident, write_if_missing,
};
use crate::toolchain::CompiledScriptLanguage;
use std::path::PathBuf;

/// Outcome describing paths initialized for a newly created guest WASM script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedScriptFiles {
    /// Sanitized ASCII identifier used for directory/file naming.
    pub identifier: String,
    /// Target script source language.
    pub language: CompiledScriptLanguage,
    /// Main editable script source file (`.rs`, `.c`, `.cpp`, or `.zig`).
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
        CompiledScriptLanguage::Rust => create_rust_crate(paths, &ident)?,
        CompiledScriptLanguage::C => create_c_unit(paths, &ident)?,
        CompiledScriptLanguage::Cpp => create_cpp_unit(paths, &ident)?,
        CompiledScriptLanguage::Zig => create_zig_unit(paths, &ident)?,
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

fn create_c_unit(
    paths: &ScriptWorkspacePaths,
    ident: &str,
) -> Result<(PathBuf, Option<PathBuf>, bool), WorkspaceGenError> {
    let path = paths.c_scripts_dir().join(format!("{ident}.c"));
    let created = write_if_missing(&path, &render_c_template(ident))?;
    Ok((path, None, created))
}

fn create_cpp_unit(
    paths: &ScriptWorkspacePaths,
    ident: &str,
) -> Result<(PathBuf, Option<PathBuf>, bool), WorkspaceGenError> {
    let path = paths.cpp_scripts_dir().join(format!("{ident}.cpp"));
    let created = write_if_missing(&path, &render_cpp_template(ident))?;
    Ok((path, None, created))
}

fn create_zig_unit(
    paths: &ScriptWorkspacePaths,
    ident: &str,
) -> Result<(PathBuf, Option<PathBuf>, bool), WorkspaceGenError> {
    let path = paths.zig_scripts_dir().join(format!("{ident}.zig"));
    let created = write_if_missing(&path, &render_zig_template(ident))?;
    Ok((path, None, created))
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
    let dx = frame.move_x * 4.0 * dt;
    aeon_wasm_sdk::translate(entity, dx, 0.0, 0.0);
}}
"#
    )
}

fn render_c_template(ident: &str) -> String {
    format!(
        r#"#include "aeon.h"

static AeonFrameContext AE_FRAME_SLAB;
static uint8_t AE_SCRATCH[65536];

int32_t ae_frame_context_ptr(void) {{
    return (int32_t)(uintptr_t)&AE_FRAME_SLAB;
}}

int32_t ae_host_scratch_ptr(void) {{
    return (int32_t)(uintptr_t)AE_SCRATCH;
}}

void ae_on_start(uint64_t entity) {{
    (void)entity;
    ae_log_info("{ident} initialized");
}}

void ae_on_update(uint64_t entity, float dt) {{
    float dx = AE_FRAME_SLAB.move_x * 4.0f * dt;
    ae_translate(entity, dx, 0.0f, 0.0f);
}}
"#
    )
}

fn render_cpp_template(ident: &str) -> String {
    format!(
        r#"#include "aeon.hpp"

extern "C" {{
static aeon::FrameContext g_frame_slab{{}};
static uint8_t g_scratch[65536]{{}};

int32_t ae_frame_context_ptr() {{
    return static_cast<int32_t>(reinterpret_cast<uintptr_t>(&g_frame_slab));
}}

int32_t ae_host_scratch_ptr() {{
    return static_cast<int32_t>(reinterpret_cast<uintptr_t>(g_scratch));
}}

void ae_on_start(uint64_t entity) {{
    (void)entity;
    aeon::log_info("{ident} initialized");
}}

void ae_on_update(uint64_t entity, float dt) {{
    const float dx = g_frame_slab.move_x * 4.0f * dt;
    aeon::translate(entity, dx, 0.0f, 0.0f);
}}
}}
"#
    )
}

fn render_zig_template(ident: &str) -> String {
    format!(
        r#"const aeon = @import("aeon");

export fn ae_frame_context_ptr() i32 {{
    return @intCast(@intFromPtr(&aeon.frame_slab));
}}

export fn ae_host_scratch_ptr() i32 {{
    return @intCast(@intFromPtr(&aeon.scratch_buffer));
}}

export fn ae_on_start(entity: u64) void {{
    _ = entity;
    aeon.logInfo("{ident} initialized");
}}

export fn ae_on_update(entity: u64, dt: f32) void {{
    const dx = aeon.frame_slab.move_x * 4.0 * dt;
    aeon.translate(entity, dx, 0.0, 0.0);
}}
"#
    )
}