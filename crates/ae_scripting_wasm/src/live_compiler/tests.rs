// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for source/derived path filtering, diagnostic parsing, single-worker `dirty_rerun`
//! coalescing, shared-module atomic multi-`.wasm` batching, and recursive `notify` immunity.

use super::diagnostics::{
    CompileDiagnosticSeverity, parse_cargo_json_diagnostics, parse_clang_or_zig_diagnostics,
};
use super::filter::{PendingChangeBatch, is_relevant_event_kind, is_watched_source_path};
use super::runner::{CommandExecutionOutput, CompilerExecutor};
use super::watcher::{LiveCompileEvent, LiveCompilerConfig, LiveScriptCompiler};
use crate::toolchain::CompiledScriptLanguage;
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
        "Scripts/c/bullet.c",
        "Scripts/c/shared.h",
        "Scripts/cpp/turret.cpp",
        "Scripts/cpp/turret.hpp",
        "Scripts/zig/sensor.zig",
    ] {
        assert!(is_watched_source_path(Path::new(ok)), "should allow {ok}");
    }

    // Derived build dirs, outputs, editor temp backups, and access events must NEVER pass.
    for blocked in [
        "Intermediate/script_target/wasm32-unknown-unknown/debug/player.wasm",
        "Scripts/target/debug/player.d",
        "Scripts/.cargo_target/lib.rmeta",
        "Scripts/.aeon/sdk/rust/lib.rs",
        "Scripts/c/bullet.o",
        "Scripts/crates/player/target/foo.rs",
        "Scripts/crates/player/src/.#lib.rs",
        "Scripts/crates/player/src/lib.rs~",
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
fn test_diagnostic_parsers_extract_file_line_column_for_cargo_clang_and_zig() {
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

    // Windows drive prefix C:\... + Unix paths for Clang/Zig.
    let clang_err = "C:\\Proj\\Scripts\\c\\turret.c:42:9: error: use of undeclared identifier 'foo'\n\
                     /home/dev/Scripts/c/turret.c:7:1: warning: unused parameter 'dt'\n";
    let c_diags = parse_clang_or_zig_diagnostics(clang_err, CompiledScriptLanguage::C);
    assert_eq!(c_diags.len(), 2);
    assert_eq!(c_diags[0].file, "C:\\Proj\\Scripts\\c\\turret.c");
    assert_eq!(c_diags[0].line, 42);
    assert_eq!(c_diags[0].column, 9);
    assert_eq!(c_diags[0].severity, CompileDiagnosticSeverity::Error);
    assert_eq!(c_diags[1].severity, CompileDiagnosticSeverity::Warning);

    let zig_err = "zig/sensor.zig:11:15: error: expected type 'f32', found 'comptime_int'\n";
    let z_diags = parse_clang_or_zig_diagnostics(zig_err, CompiledScriptLanguage::Zig);
    assert_eq!(z_diags.len(), 1);
    assert_eq!(z_diags[0].language, CompiledScriptLanguage::Zig);
    assert_eq!(z_diags[0].line, 11);
    assert_eq!(z_diags[0].column, 15);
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
        entered_first: Mutex<bool>,
        release_first: Mutex<bool>,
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
                {
                    let mut g = self.entered_first.lock().unwrap_or_else(|e| e.into_inner());
                    *g = true;
                    self.cv.notify_all();
                }
                let mut rel = self.release_first.lock().unwrap_or_else(|e| e.into_inner());
                while !*rel {
                    rel = self.cv.wait(rel).unwrap_or_else(|e| e.into_inner());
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

        fn compile_c_or_cpp(
            &self,
            _paths: &ScriptWorkspacePaths,
            _source_file: &Path,
            _output_wasm: &Path,
            _is_cpp: bool,
            _release: bool,
        ) -> CommandExecutionOutput {
            CommandExecutionOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            }
        }

        fn compile_zig(
            &self,
            _paths: &ScriptWorkspacePaths,
            _source_file: &Path,
            _output_wasm: &Path,
            _release: bool,
        ) -> CommandExecutionOutput {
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
        entered_first: Mutex::new(false),
        release_first: Mutex::new(false),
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
        let mut g = exec.entered_first.lock().unwrap_or_else(|e| e.into_inner());
        while !*g {
            g = exec.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
    assert!(compiler.is_compiling());
    assert_eq!(compiler.enqueue_changed_paths(&[rs_a, rs_b]), 2);

    {
        let mut rel = exec.release_first.lock().unwrap_or_else(|e| e.into_inner());
        *rel = true;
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
        fn compile_c_or_cpp(
            &self,
            _paths: &ScriptWorkspacePaths,
            _source_file: &Path,
            _output_wasm: &Path,
            _is_cpp: bool,
            _release: bool,
        ) -> CommandExecutionOutput {
            CommandExecutionOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            }
        }
        fn compile_zig(
            &self,
            _paths: &ScriptWorkspacePaths,
            _source_file: &Path,
            _output_wasm: &Path,
            _release: bool,
        ) -> CommandExecutionOutput {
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