// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for source/derived path filtering, diagnostic parsing, single-worker `dirty_rerun`
//! coalescing, shared-module atomic multi-`.wasm` batching, and recursive `notify` immunity.

use super::diagnostics::{CompileDiagnosticSeverity, parse_cargo_json_diagnostics};
use super::filter::{PendingChangeBatch, is_relevant_event_kind, is_watched_source_path};
use super::runner::{CommandExecutionOutput, CompilerExecutor};
use super::watcher::{LiveCompileEvent, LiveCompilerConfig, LiveScriptCompiler};
use crate::workspace_gen::generate_workspace_manifests;
use crate::workspace_gen::paths::ScriptWorkspacePaths;
use notify::EventKind;
use notify::event::AccessKind;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

static NEXT_COMPILER_TEST_ID: AtomicU64 = AtomicU64::new(1);

fn temp_compiler_root(label: &str) -> PathBuf {
    let seq = NEXT_COMPILER_TEST_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ae_live_compile_{label}_{seq}"))
}

#[test]
fn test_filter_allows_sources_only_and_strictly_blocks_derived_outputs() {
    for ok in [
        "Scripts/crates/player/src/lib.rs",
        "Scripts/Cargo.toml",
        "Scripts/crates/player/Cargo.toml",
    ] {
        assert!(is_watched_source_path(Path::new(ok)), "should allow {ok}");
    }

    // Derived build dirs, outputs, non-Rust files, editor backups, and access events must NEVER pass.
    for blocked in [
        "Intermediate/script_target/wasm32-unknown-unknown/debug/player.wasm",
        "Scripts/target/debug/player.d",
        "Scripts/.cargo_target/lib.rmeta",
        "Scripts/.aeon/sdk/rust/lib.rs",
        "Scripts/crates/player/target/foo.rs",
        "Scripts/crates/player/src/.#lib.rs",
        "Scripts/crates/player/src/lib.rs~",
        "Scripts/legacy/helper.c",
        "Scripts/legacy/helper.cpp",
        "Scripts/legacy/helper.zig",
    ] {
        assert!(
            !is_watched_source_path(Path::new(blocked)),
            "must block {blocked}"
        );
    }

    assert!(!is_relevant_event_kind(EventKind::Access(AccessKind::Any)));
    let mut batch = PendingChangeBatch::default();
    assert!(!batch.record_path(Path::new("Intermediate/script_target/out.wasm")));
    assert!(batch.is_empty());
}

#[test]
fn test_diagnostic_parsers_extract_file_line_column_for_cargo_and_stderr_fallback() {
    let cargo_json = concat!(
        r#"{"reason":"compiler-message","message":{"level":"error","message":"cannot find value `x` in this scope","spans":[{"file_name":"crates/player/src/lib.rs","line_start":18,"column_start":12,"is_primary":true}]}}"#,
        "\n",
        r#"{"reason":"build-finished","success":false}"#,
        "\n",
    );
    let rust_diags = parse_cargo_json_diagnostics(cargo_json, "");
    assert_eq!(rust_diags.len(), 1);
    assert_eq!(rust_diags[0].severity, CompileDiagnosticSeverity::Error);
    assert_eq!(rust_diags[0].file, "crates/player/src/lib.rs");
    assert_eq!(rust_diags[0].line, 18);
    assert_eq!(rust_diags[0].column, 12);
    assert!(rust_diags[0].message.contains("cannot find value"));

    // Non-JSON workspace Cargo.toml failure fallback.
    let toml_diags =
        parse_cargo_json_diagnostics("", "error: failed to parse manifest at Cargo.toml");
    assert_eq!(toml_diags.len(), 1);
    assert_eq!(toml_diags[0].severity, CompileDiagnosticSeverity::Error);

    // Windows drive prefix C:\... + Unix paths in non-JSON rustc stderr fallback.
    let stderr_fallback = "C:\\Proj\\Scripts\\crates\\player\\src\\lib.rs:42:9: error: expected `;`\n\
                           /home/dev/Scripts/crates/player/src/lib.rs:7:1: warning: unused variable\n";
    let fallback_diags = parse_cargo_json_diagnostics("", stderr_fallback);
    assert_eq!(fallback_diags.len(), 2);
    assert_eq!(
        fallback_diags[0].file,
        "C:\\Proj\\Scripts\\crates\\player\\src\\lib.rs"
    );
    assert_eq!(fallback_diags[0].line, 42);
    assert_eq!(fallback_diags[0].column, 9);
    assert_eq!(fallback_diags[0].severity, CompileDiagnosticSeverity::Error);
    assert_eq!(
        fallback_diags[1].severity,
        CompileDiagnosticSeverity::Warning
    );
}

#[test]
fn test_dirty_rerun_coalescing_and_atomic_shared_wasm_batch_packaging() {
    let root = temp_compiler_root("dirty_rerun");
    let _ = fs::remove_dir_all(&root);
    let paths = ScriptWorkspacePaths::new(&root);
    generate_workspace_manifests(&paths).expect("manifests");

    let debug_wasm_dir = paths
        .intermediate_script_target_dir()
        .join("wasm32-unknown-unknown")
        .join("debug");
    fs::create_dir_all(&debug_wasm_dir).expect("mkdir debug");

    // Pre-seed shared_unchanged.wasm so unchanged artifacts are omitted from delta batch.
    fs::write(debug_wasm_dir.join("unchanged.wasm"), b"\x00asmUNMODIFIED")
        .expect("seed unchanged wasm");

    struct BarrieredMockExecutor {
        cargo_calls: AtomicUsize,
        wasm_dir: PathBuf,
        // POSIX/macOS `pthread` condvar requires a single paired `Mutex` across all waiters.
        sync: Mutex<(bool, bool)>,
        cv: Condvar,
    }

    impl CompilerExecutor for BarrieredMockExecutor {
        fn run_cargo_wasm(
            &self,
            _paths: &ScriptWorkspacePaths,
            _release: bool,
        ) -> CommandExecutionOutput {
            let n = self.cargo_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                let mut guard = self.sync.lock().unwrap_or_else(|e| e.into_inner());
                guard.0 = true;
                self.cv.notify_all();
                while !guard.1 {
                    guard = self.cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                }
                // Cycle 1 changes crate A + B together cleanly!
                let _ = fs::write(self.wasm_dir.join("alpha.wasm"), b"\x00asmALPHA_V1");
                let _ = fs::write(self.wasm_dir.join("beta.wasm"), b"\x00asmBETA_V1");
            } else {
                // Cycle 2 (`dirty_rerun`) emits alpha V2 while leaving beta V1 untouched.
                let _ = fs::write(self.wasm_dir.join("alpha.wasm"), b"\x00asmALPHA_V2");
            }
            CommandExecutionOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            }
        }
    }

    let exec = Arc::new(BarrieredMockExecutor {
        cargo_calls: AtomicUsize::new(0),
        wasm_dir: debug_wasm_dir,
        sync: Mutex::new((false, false)),
        cv: Condvar::new(),
    });

    let compiler = LiveScriptCompiler::start_with_executor(
        paths.clone(),
        LiveCompilerConfig {
            debounce_window: Duration::ZERO,
            release_mode: false,
        },
        Arc::<BarrieredMockExecutor>::clone(&exec) as Arc<dyn CompilerExecutor>,
        false,
    )
    .expect("start compiler");

    let rs_a = paths.rust_crates_dir().join("alpha/src/lib.rs");
    let rs_b = paths.rust_crates_dir().join("beta/src/lib.rs");
    assert_eq!(
        compiler.enqueue_changed_paths(std::slice::from_ref(&rs_a)),
        1
    );

    // Wait until worker is inside compile #1, then trigger burst writes (dirty_rerun coalescing).
    {
        let mut guard = exec.sync.lock().unwrap_or_else(|e| e.into_inner());
        while !guard.0 {
            guard = exec.cv.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
    assert!(compiler.is_compiling());
    assert_eq!(compiler.enqueue_changed_paths(&[rs_a, rs_b]), 2);

    {
        let mut guard = exec.sync.lock().unwrap_or_else(|e| e.into_inner());
        guard.1 = true;
        exec.cv.notify_all();
    }

    // Collect Finished events across both sequential cycles (timeout guard avoids test hang).
    let mut batches = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(3);
    while batches.len() < 2 && Instant::now() < deadline {
        for ev in compiler.poll_events() {
            if let LiveCompileEvent::Finished(batch) = ev {
                batches.push(batch);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(
        batches.len(),
        2,
        "expected exact cycle 1 + 1 dirty_rerun cycle"
    );
    assert_eq!(exec.cargo_calls.load(Ordering::SeqCst), 2);
    assert!(batches[0].success);
    assert_eq!(
        batches[0]
            .updated_modules
            .iter()
            .map(|m| m.script_path.as_str())
            .collect::<Vec<_>>(),
        vec!["Scripts/alpha.wasm", "Scripts/beta.wasm"]
    );
    assert!(batches[1].success);
    assert_eq!(
        batches[1]
            .updated_modules
            .iter()
            .map(|m| m.script_path.as_str())
            .collect::<Vec<_>>(),
        vec!["Scripts/alpha.wasm"]
    );

    drop(compiler);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_real_notify_watcher_ignores_wasm_and_builds_source_save() {
    struct CountingExecutor {
        calls: AtomicUsize,
    }
    impl CompilerExecutor for CountingExecutor {
        fn run_cargo_wasm(
            &self,
            _paths: &ScriptWorkspacePaths,
            _release: bool,
        ) -> CommandExecutionOutput {
            self.calls.fetch_add(1, Ordering::SeqCst);
            CommandExecutionOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            }
        }
    }

    let root = temp_compiler_root("notify_live");
    let _ = fs::remove_dir_all(&root);
    let paths = ScriptWorkspacePaths::new(&root);
    generate_workspace_manifests(&paths).expect("manifests");

    let exec = Arc::new(CountingExecutor {
        calls: AtomicUsize::new(0),
    });
    let compiler = LiveScriptCompiler::start_with_executor(
        paths.clone(),
        LiveCompilerConfig {
            debounce_window: Duration::from_millis(20),
            release_mode: false,
        },
        Arc::<CountingExecutor>::clone(&exec) as Arc<dyn CompilerExecutor>,
        true,
    )
    .expect("start live notify watcher");

    // Writing .wasm/.o inside Scripts/target MUST NOT trigger compilation.
    let target_dir = paths.scripts_dir().join("target").join("debug");
    fs::create_dir_all(&target_dir).expect("mkdir target");
    fs::write(target_dir.join("ignored.wasm"), b"IGNORED").expect("write wasm");
    fs::write(paths.scripts_dir().join("ignored.o"), b"OBJ").expect("write obj");
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(exec.calls.load(Ordering::SeqCst), 0);

    // Modifying a real .rs source MUST trigger a build cleanly.
    let src_dir = paths.rust_crates_dir().join("probe").join("src");
    fs::create_dir_all(&src_dir).expect("mkdir src");
    fs::write(src_dir.join("lib.rs"), "pub fn tick() {}\n").expect("write rs");

    let deadline = Instant::now() + Duration::from_secs(3);
    while exec.calls.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(exec.calls.load(Ordering::SeqCst), 1);

    drop(compiler);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_resolve_cargo_invocation_paths_handles_relative_dot_root() {
    use super::runner::resolve_cargo_invocation_paths;

    let temp = temp_compiler_root("rel_manifest");
    let _ = fs::remove_dir_all(&temp);
    let paths = ScriptWorkspacePaths::new(&temp);
    generate_workspace_manifests(&paths).expect("manifests");

    let rel_paths = ScriptWorkspacePaths::new(Path::new("."));
    let (scripts_dir, manifest) = resolve_cargo_invocation_paths(&rel_paths);
    if Path::new("Scripts/Cargo.toml").is_file() {
        assert!(scripts_dir.is_absolute());
        assert!(manifest.is_absolute());
        assert_eq!(manifest, scripts_dir.join("Cargo.toml"));
    } else {
        assert_eq!(manifest, std::path::PathBuf::from("Cargo.toml"));
    }

    let (real_scripts, real_manifest) = resolve_cargo_invocation_paths(&paths);
    assert_eq!(
        real_manifest,
        real_scripts.join("Cargo.toml"),
        "manifest must never double-prefix Scripts/Scripts/Cargo.toml"
    );
    let _ = fs::remove_dir_all(&temp);
}
