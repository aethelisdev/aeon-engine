// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Recursive filesystem watcher (`notify`), debounced single-worker `dirty_rerun` compiler
//! coordinator, atomic workspace `.wasm` artifact packaging, and `(file, line, column)` error
//! parser (`Cargo` JSON, `clang`/`clang++`, `zig`).

pub mod diagnostics;
pub mod filter;
pub mod runner;
pub mod watcher;

#[cfg(test)]
mod tests;

pub use diagnostics::{
    CompileDiagnosticSeverity, ScriptCompileDiagnostic, parse_cargo_json_diagnostics,
    parse_clang_or_zig_diagnostics,
};
pub use filter::{
    ALLOWED_SOURCE_EXTENSIONS, DENIED_ARTIFACT_EXTENSIONS, PendingChangeBatch,
    is_relevant_event_kind, is_watched_source_path,
};
pub use runner::{
    CommandExecutionOutput, CompileBatchResult, CompiledWasmArtifact, CompilerExecutor,
    CompilerOutputSnapshot, OsCompilerExecutor, collect_changed_wasm_artifacts,
    execute_compile_batch,
};
pub use watcher::{LiveCompileEvent, LiveCompilerConfig, LiveScriptCompiler};