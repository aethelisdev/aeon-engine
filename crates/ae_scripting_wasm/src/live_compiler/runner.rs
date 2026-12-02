// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-language compiler command runner, deterministic `crc32fast` WASM artifact change diffing,
//! and atomic batch compilation result packaging.

use super::diagnostics::{
    CompileDiagnosticSeverity, ScriptCompileDiagnostic, parse_cargo_json_diagnostics,
    parse_clang_or_zig_diagnostics,
};
use super::filter::{PendingChangeBatch, has_excluded_dir_component};
use crate::toolchain::CompiledScriptLanguage;
use crate::workspace_gen::paths::ScriptWorkspacePaths;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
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

/// Abstracts external compiler execution (`cargo`, `clang`, `clang++`, `zig`) for clean testing
/// and concurrency simulation without requiring full compiler suites inside unit tests.
pub trait CompilerExecutor: Send + Sync {
    /// Runs `cargo build --workspace --target wasm32-unknown-unknown --message-format=json`.
    fn run_cargo_wasm(&self, paths: &ScriptWorkspacePaths, release: bool)
    -> CommandExecutionOutput;

    /// Compiles one freestanding C (`is_cpp == false`) or C++ (`is_cpp == true`) file into `output_wasm`.
    fn compile_c_or_cpp(
        &self,
        paths: &ScriptWorkspacePaths,
        source_file: &Path,
        output_wasm: &Path,
        is_cpp: bool,
        release: bool,
    ) -> CommandExecutionOutput;

    /// Compiles one freestanding Zig file into `output_wasm`.
    fn compile_zig(
        &self,
        paths: &ScriptWorkspacePaths,
        source_file: &Path,
        output_wasm: &Path,
        release: bool,
    ) -> CommandExecutionOutput;
}

/// Production [`CompilerExecutor`] shelling out directly to `cargo`, `clang`, `clang++`, and `zig`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsCompilerExecutor;

impl CompilerExecutor for OsCompilerExecutor {
    fn run_cargo_wasm(
        &self,
        paths: &ScriptWorkspacePaths,
        release: bool,
    ) -> CommandExecutionOutput {
        let manifest = paths.cargo_workspace_toml();
        let mut cmd = Command::new("cargo");
        cmd.current_dir(paths.scripts_dir())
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

    fn compile_c_or_cpp(
        &self,
        paths: &ScriptWorkspacePaths,
        source_file: &Path,
        output_wasm: &Path,
        is_cpp: bool,
        release: bool,
    ) -> CommandExecutionOutput {
        if let Some(parent) = output_wasm.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let compiler = if is_cpp { "clang++" } else { "clang" };
        let std_flag = if is_cpp { "-std=c++20" } else { "-std=c11" };
        let opt_flag = if release { "-O2" } else { "-O1" };
        let mut cmd = Command::new(compiler);
        cmd.current_dir(paths.scripts_dir())
            .arg("--target=wasm32")
            .arg(std_flag)
            .arg(opt_flag)
            .arg("-nostdlib");
        if is_cpp {
            cmd.args(["-fno-exceptions", "-fno-rtti"]);
        } else {
            cmd.arg("-fno-builtin");
        }
        cmd.args([
            "-Wall",
            "-Wextra",
            "-Wl,--no-entry",
            "-Wl,--export-dynamic",
            "-Wl,--allow-undefined",
            "-I",
            ".aeon/sdk/c",
        ]);
        if is_cpp {
            cmd.args(["-I", ".aeon/sdk/cpp"]);
        }
        cmd.arg(source_file).arg("-o").arg(output_wasm);
        exec_command(cmd, compiler)
    }

    fn compile_zig(
        &self,
        paths: &ScriptWorkspacePaths,
        source_file: &Path,
        output_wasm: &Path,
        release: bool,
    ) -> CommandExecutionOutput {
        if let Some(parent) = output_wasm.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let opt_flag = if release {
            "ReleaseSmall"
        } else {
            "ReleaseSafe"
        };
        let mut cmd = Command::new("zig");
        cmd.current_dir(paths.scripts_dir())
            .arg("build-lib")
            .arg(source_file)
            .args(["-target", "wasm32-freestanding"])
            .args(["-O", opt_flag])
            .arg("-rdynamic")
            .arg("-fno-entry");

        let sdk_zig = paths.sdk_dir().join("zig").join("aeon.zig");
        if sdk_zig.is_file() {
            cmd.arg("--mod").arg("aeon::.aeon/sdk/zig/aeon.zig");
        }
        cmd.arg(format!("-femit-bin={}", output_wasm.display()));
        exec_command(cmd, "zig")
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
    let search_dirs = [
        target_root
            .join("wasm32-unknown-unknown")
            .join(rust_profile),
        target_root.join("c_wasm"),
        target_root.join("cpp_wasm"),
        target_root.join("zig_wasm"),
    ];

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

    let (c_units, cpp_units) = resolve_c_cpp_targets(paths, dirty);
    let target_root = paths.intermediate_script_target_dir();

    for src in c_units {
        let out_wasm = wasm_output_for_source(&target_root, "c_wasm", &src);
        let out = executor.compile_c_or_cpp(paths, &src, &out_wasm, false, release);
        let diags = parse_clang_or_zig_diagnostics(&out.stderr, CompiledScriptLanguage::C);
        if !out.success {
            all_ok = false;
        }
        diagnostics.extend(diags);
    }

    for src in cpp_units {
        let out_wasm = wasm_output_for_source(&target_root, "cpp_wasm", &src);
        let out = executor.compile_c_or_cpp(paths, &src, &out_wasm, true, release);
        let diags = parse_clang_or_zig_diagnostics(&out.stderr, CompiledScriptLanguage::Cpp);
        if !out.success {
            all_ok = false;
        }
        diagnostics.extend(diags);
    }

    for src in &dirty.zig_units {
        if !src.is_file() {
            continue;
        }
        let out_wasm = wasm_output_for_source(&target_root, "zig_wasm", src);
        let out = executor.compile_zig(paths, src, &out_wasm, release);
        let diags = parse_clang_or_zig_diagnostics(&out.stderr, CompiledScriptLanguage::Zig);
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

fn wasm_output_for_source(target_root: &Path, subdir: &str, src: &Path) -> PathBuf {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("script");
    target_root.join(subdir).join(format!("{stem}.wasm"))
}

fn resolve_c_cpp_targets(
    paths: &ScriptWorkspacePaths,
    dirty: &PendingChangeBatch,
) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
    let mut c_out = BTreeSet::new();
    let mut cpp_out = BTreeSet::new();

    if dirty.rebuild_all_c_cpp {
        let mut stack = vec![paths.scripts_dir()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if !has_excluded_dir_component(&p) {
                        stack.push(p);
                    }
                    continue;
                }
                match p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("c") => {
                        c_out.insert(p);
                    }
                    Some("cpp" | "cc" | "cxx") => {
                        cpp_out.insert(p);
                    }
                    _ => {}
                }
            }
        }
    } else {
        for p in &dirty.c_units {
            if p.is_file() {
                c_out.insert(p.clone());
            }
        }
        for p in &dirty.cpp_units {
            if p.is_file() {
                cpp_out.insert(p.clone());
            }
        }
    }

    (c_out, cpp_out)
}