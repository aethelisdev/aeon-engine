// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rust Cargo WASM compiler command runner, deterministic `crc32fast` WASM artifact change
//! diffing, and atomic batch compilation result packaging.

use super::diagnostics::{
    CompileDiagnosticSeverity, ScriptCompileDiagnostic, parse_cargo_json_diagnostics,
};
use super::filter::PendingChangeBatch;
use crate::workspace_gen::paths::ScriptWorkspacePaths;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

/// Single recompiled WebAssembly module ready for atomic host hot-reload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledWasmArtifact {
    /// Canonical script identifier matching ECS `ScriptAttachment::script_path` (e.g. `Scripts/enemy.wasm`).
    pub script_path: String,
    /// Raw WebAssembly binary bytes freshly emitted by the compiler.
    pub wasm_bytes: Vec<u8>,
}

/// Complete atomic output bundle returned after a live compilation cycle finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileBatchResult {
    /// Monotonically increasing compilation pass number.
    pub cycle_id: u64,
    /// True when no error-severity diagnostics were emitted across invoked compilers.
    pub success: bool,
    /// Every `.wasm` binary whose contents changed or appeared during this batch.
    pub updated_modules: Vec<CompiledWasmArtifact>,
    /// Structured `(file, line, column, message)` diagnostics produced during compilation.
    pub diagnostics: Vec<ScriptCompileDiagnostic>,
    /// Elapsed compilation pass duration in milliseconds.
    pub duration_ms: u64,
}

/// Raw stdout/stderr and exit status returned by an external compiler invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandExecutionOutput {
    /// True when the compiler executable launched and exited cleanly (`0`).
    pub success: bool,
    /// Captured stdout stream.
    pub stdout: String,
    /// Captured stderr stream.
    pub stderr: String,
}

/// Abstracts external Cargo execution for clean testing and concurrency simulation without
/// requiring full compiler toolchains inside unit tests.
pub trait CompilerExecutor: Send + Sync {
    /// Runs `cargo build --workspace --target wasm32-unknown-unknown --message-format=json`.
    fn run_cargo_wasm(&self, paths: &ScriptWorkspacePaths, release: bool)
    -> CommandExecutionOutput;
}

/// Production [`CompilerExecutor`] shelling out directly to `cargo`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsCompilerExecutor;

/// Resolves `(working_dir, manifest_arg)` for spawning Cargo inside `Scripts/`.
///
/// Canonicalizes relative `ScriptWorkspacePaths` (such as `Path::new(".")`) before passing
/// `--manifest-path`, falling back to `Cargo.toml` inside `scripts_dir` so relative manifest
/// flags never resolve twice (`Scripts/Scripts/Cargo.toml`).
#[must_use]
pub(crate) fn resolve_cargo_invocation_paths(paths: &ScriptWorkspacePaths) -> (PathBuf, PathBuf) {
    let raw_dir = paths.scripts_dir();
    let scripts_dir = fs::canonicalize(&raw_dir).unwrap_or(raw_dir);
    let raw_manifest = paths.cargo_workspace_toml();
    let manifest = fs::canonicalize(&raw_manifest).unwrap_or_else(|_| {
        if raw_manifest.is_absolute() {
            raw_manifest
        } else {
            PathBuf::from("Cargo.toml")
        }
    });
    (scripts_dir, manifest)
}

impl CompilerExecutor for OsCompilerExecutor {
    fn run_cargo_wasm(
        &self,
        paths: &ScriptWorkspacePaths,
        release: bool,
    ) -> CommandExecutionOutput {
        let (scripts_dir, manifest) = resolve_cargo_invocation_paths(paths);
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&scripts_dir)
            .arg("build")
            .arg("--workspace")
            .arg("--manifest-path")
            .arg(&manifest)
            .arg("--target")
            .arg("wasm32-unknown-unknown")
            .arg("--message-format=json");
        if release {
            cmd.arg("--release");
        }
        exec_command(cmd, "cargo")
    }
}

fn exec_command(mut cmd: Command, program: &str) -> CommandExecutionOutput {
    match cmd.output() {
        Ok(out) => CommandExecutionOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(err) => CommandExecutionOutput {
            success: false,
            stdout: String::new(),
            stderr: format!("error: failed to spawn '{program}': {err}"),
        },
    }
}

/// Content fingerprint registry (`(byte_len, crc32)`) detecting exact modified `.wasm` artifacts
/// across workspace builds (`Intermediate/script_target`).
#[derive(Debug, Default, Clone)]
pub struct CompilerOutputSnapshot {
    fingerprints: BTreeMap<String, (usize, u32)>,
}

impl CompilerOutputSnapshot {
    /// Seeds initial fingerprints from any existing `.wasm` binaries already built on disk.
    #[must_use]
    pub fn from_existing(paths: &ScriptWorkspacePaths, release: bool) -> Self {
        let mut snap = Self::default();
        let _ = collect_changed_wasm_artifacts(paths, release, &mut snap);
        snap
    }
}

/// Scans `Intermediate/script_target` `.wasm` outputs deterministically and returns every artifact
/// whose byte length or CRC32 differs from `snapshot`, updating `snapshot` in place.
pub fn collect_changed_wasm_artifacts(
    paths: &ScriptWorkspacePaths,
    release: bool,
    snapshot: &mut CompilerOutputSnapshot,
) -> Vec<CompiledWasmArtifact> {
    let target_root = paths.intermediate_script_target_dir();
    let rust_profile = if release { "release" } else { "debug" };
    let search_dirs = [target_root
        .join("wasm32-unknown-unknown")
        .join(rust_profile)];

    let mut candidate_files: BTreeMap<String, PathBuf> = BTreeMap::new();
    for dir in &search_dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("wasm") {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            candidate_files
                .entry(format!("Scripts/{file_name}"))
                .or_insert(path);
        }
    }

    let mut changed = Vec::new();
    for (script_path, disk_path) in candidate_files {
        let Ok(wasm_bytes) = fs::read(&disk_path) else {
            continue;
        };
        let fp = (wasm_bytes.len(), crc32fast::hash(&wasm_bytes));
        let unchanged = snapshot.fingerprints.get(&script_path) == Some(&fp);
        if unchanged {
            continue;
        }
        snapshot.fingerprints.insert(script_path.clone(), fp);
        changed.push(CompiledWasmArtifact {
            script_path,
            wasm_bytes,
        });
    }
    changed
}

/// Executes one complete compilation batch for `dirty` inputs and packages all updated `.wasm`
/// artifacts + diagnostics into a single atomic [`CompileBatchResult`].
pub fn execute_compile_batch(
    paths: &ScriptWorkspacePaths,
    dirty: &PendingChangeBatch,
    executor: &dyn CompilerExecutor,
    snapshot: &mut CompilerOutputSnapshot,
    cycle_id: u64,
    release: bool,
) -> CompileBatchResult {
    let start = Instant::now();
    let mut diagnostics = Vec::new();
    let mut all_ok = true;

    if dirty.rebuild_rust && paths.cargo_workspace_toml().is_file() {
        let out = executor.run_cargo_wasm(paths, release);
        let diags = parse_cargo_json_diagnostics(&out.stdout, &out.stderr);
        if !out.success {
            all_ok = false;
        }
        diagnostics.extend(diags);
    }

    let has_error = diagnostics
        .iter()
        .any(|d| d.severity == CompileDiagnosticSeverity::Error);
    let updated_modules = collect_changed_wasm_artifacts(paths, release, snapshot);

    CompileBatchResult {
        cycle_id,
        success: all_ok && !has_error,
        updated_modules,
        diagnostics,
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}
