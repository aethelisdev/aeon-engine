// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Desktop studio scripting coordinator managing backend selection (`Wasmi` / `Wasmtime` / `Rhai`),
//! live Rust->WASM background compilation, `0 ms` Rhai hot-reload, cursor-lock overrides, and
//! external `$EDITOR` line launching.

use ae_app::{
    CompileDiagnosticSeverity, LiveCompileEvent, LiveCompilerConfig, LiveScriptCompiler,
    ScriptCompileDiagnostic, ScriptWorkspacePaths, SimulationHost, WasmVmPreference,
    configure_script_backends, open_script_in_external_editor,
};
use ae_ecs::World;
use ae_plugin_api::{ScriptLanguageKind, ScriptStack};
use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

/// Encapsulates editor-side scripting toolchain, hot-reload state, diagnostics, and cursor locks.
pub struct EditorScriptingHost {
    /// Selected WASM VM backend (`Wasmi` interpreter vs desktop `Wasmtime` JIT).
    pub wasm_vm_preference: WasmVmPreference,
    /// Optional non-blocking `Scripts/` Rust->WASM compiler watcher.
    live_compiler: Option<LiveScriptCompiler>,
    /// `true` while a background `cargo build --target wasm32-unknown-unknown` batch is active.
    pub is_compiling: bool,
    /// Latest compiler diagnostics produced by [`LiveScriptCompiler`].
    pub compile_diagnostics: Vec<ScriptCompileDiagnostic>,
    /// Latest runtime script cursor lock override active while Play mode runs unpaused.
    pub script_cursor_lock_override: Option<bool>,
    /// Last observed filesystem timestamps for `.rhai` scripts (`0 ms` source reload).
    rhai_mtimes: HashMap<String, SystemTime>,
}

impl Default for EditorScriptingHost {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorScriptingHost {
    /// Creates an uninitialized [`EditorScriptingHost`] defaulting to [`WasmVmPreference::Auto`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            wasm_vm_preference: WasmVmPreference::Auto,
            live_compiler: None,
            is_compiling: false,
            compile_diagnostics: Vec::new(),
            script_cursor_lock_override: None,
            rhai_mtimes: HashMap::new(),
        }
    }

    /// Registers active WASM (`Wasmi`/`Wasmtime`) and `Rhai` backends onto `sim` and starts the
    /// live script compiler watcher if `<cwd>/Scripts/Cargo.toml` exists.
    pub fn initialize(&mut self, sim: &mut SimulationHost) {
        configure_script_backends(sim, self.wasm_vm_preference);
        self.start_live_compiler_if_present();
    }

    /// Starts [`LiveScriptCompiler`] lazily when a `Scripts/Cargo.toml` workspace exists on disk.
    pub fn start_live_compiler_if_present(&mut self) {
        if self.live_compiler.is_some() {
            return;
        }
        let paths = ScriptWorkspacePaths::new(Path::new("."));
        if !paths.scripts_dir().join("Cargo.toml").is_file() {
            return;
        }
        match LiveScriptCompiler::start(paths, LiveCompilerConfig::default()) {
            Ok(compiler) => self.live_compiler = Some(compiler),
            Err(err) => log::warn!("LiveScriptCompiler disabled: {err}"),
        }
    }

    /// Switches the active WASM runtime backend (`Wasmi` <-> `Wasmtime`) cleanly between sessions.
    pub fn set_wasm_preference(&mut self, sim: &mut SimulationHost, pref: WasmVmPreference) {
        if self.wasm_vm_preference == pref {
            return;
        }
        self.wasm_vm_preference = pref;
        configure_script_backends(sim, pref);
    }

    /// Clears transient Play-session script overrides across `Edit <-> Play` mode transitions.
    pub const fn reset_for_mode_transition(&mut self) {
        self.script_cursor_lock_override = None;
    }

    /// Polls live WASM compiler events and `.rhai` source timestamps, swapping updated modules
    /// atomically into `sim.script_manager` while preserving snapshots and active timers.
    ///
    /// Returns a concise status message string when a build finished or hot reload completed.
    pub fn poll_hot_reload(
        &mut self,
        sim: &mut SimulationHost,
        world: &World,
        frame_count: u64,
    ) -> Option<String> {
        let mut status_msg = None;

        if let Some(compiler) = self.live_compiler.as_mut() {
            for ev in compiler.poll_events() {
                match ev {
                    LiveCompileEvent::Started { .. } => {
                        self.is_compiling = true;
                    }
                    LiveCompileEvent::Finished(batch) => {
                        self.is_compiling = false;
                        self.compile_diagnostics = batch.diagnostics;
                        log_compile_diagnostics_to_console(&self.compile_diagnostics);
                        let mut swapped_total = 0usize;
                        for art in &batch.updated_modules {
                            if let Some(parent) = Path::new(&art.script_path).parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::write(&art.script_path, &art.wasm_bytes);
                            if let Ok(count) = sim.script_manager.swap_reloaded_module(
                                ScriptLanguageKind::Wasm,
                                &art.script_path,
                                &art.wasm_bytes,
                                world,
                            ) {
                                swapped_total += count;
                            }
                        }
                        if !batch.success {
                            status_msg =
                                Some("Script build failed — see Console diagnostics".into());
                        } else if swapped_total > 0 {
                            status_msg = Some(format!(
                                "Hot-reloaded {} WASM script instance(s)",
                                swapped_total
                            ));
                        }
                    }
                    LiveCompileEvent::WatcherError(err) => {
                        self.is_compiling = false;
                        log::warn!("Script watcher warning: {err}");
                    }
                }
            }
        }

        if frame_count > 0 && frame_count.is_multiple_of(30) {
            status_msg = status_msg.or_else(|| self.poll_rhai_mtimes(sim, world));
        }

        status_msg
    }

    fn poll_rhai_mtimes(&mut self, sim: &mut SimulationHost, world: &World) -> Option<String> {
        let mut reloaded_instances = 0usize;
        for (_, stack) in world.query::<(ae_ecs::Entity, &ScriptStack)>().iter() {
            for entry in &stack.entries {
                if entry.language != ScriptLanguageKind::Rhai {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&entry.script_path) else {
                    continue;
                };
                let Ok(mtime) = meta.modified() else {
                    continue;
                };
                let changed = self
                    .rhai_mtimes
                    .get(&entry.script_path)
                    .is_some_and(|prev| mtime > *prev);
                self.rhai_mtimes.insert(entry.script_path.clone(), mtime);
                if changed
                    && let Ok(bytes) = std::fs::read(&entry.script_path)
                    && let Ok(count) = sim.script_manager.swap_reloaded_module(
                        ScriptLanguageKind::Rhai,
                        &entry.script_path,
                        &bytes,
                        world,
                    )
                {
                    reloaded_instances += count;
                }
            }
        }
        if reloaded_instances > 0 {
            Some(format!(
                "Reloaded {reloaded_instances} Rhai script instance(s)"
            ))
        } else {
            None
        }
    }

    /// Computes effective Play-mode cursor lock state honoring any explicit script override first.
    #[must_use]
    pub fn effective_cursor_lock(&self, sim: &SimulationHost, world: &World, is_2d: bool) -> bool {
        self.script_cursor_lock_override
            .unwrap_or_else(|| sim.camera_wants_cursor_lock(world, is_2d))
    }

    /// Launches `$VISUAL` / `$EDITOR` at `path` (and optional 1-based `line`).
    ///
    /// # Errors
    /// Returns a descriptive error string when `path` is unsafe/missing or spawning fails.
    pub fn open_source_at_line(&self, path: &str, line: Option<u32>) -> Result<(), String> {
        open_script_in_external_editor(Path::new("."), path, line)
    }
}

/// Forwards structured script compiler diagnostics to the editor Console with clickable source links.
pub fn log_compile_diagnostics_to_console(diagnostics: &[ScriptCompileDiagnostic]) {
    for diag in diagnostics {
        let level = match diag.severity {
            CompileDiagnosticSeverity::Error => log::Level::Error,
            CompileDiagnosticSeverity::Warning => log::Level::Warn,
            CompileDiagnosticSeverity::Note => log::Level::Info,
        };
        let msg = if !diag.file.is_empty() && diag.line > 0 {
            format!(
                "{}:{}:{} — {}",
                diag.file, diag.line, diag.column, diag.message
            )
        } else if !diag.file.is_empty() {
            format!("{} — {}", diag.file, diag.message)
        } else {
            diag.message.clone()
        };
        ae_editor::editor_logger::LOGGER.push_sourced(
            level,
            "script-compiler",
            msg,
            (!diag.file.is_empty()).then(|| diag.file.clone()),
            (diag.line > 0).then_some(diag.line),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_app::CompileDiagnosticSeverity;

    #[test]
    fn test_log_compile_diagnostics_pushes_clickable_source_locations() {
        ae_editor::editor_logger::LOGGER.clear();
        log_compile_diagnostics_to_console(&[
            ScriptCompileDiagnostic {
                language: ae_app::CompiledScriptLanguage::Rust,
                severity: CompileDiagnosticSeverity::Error,
                file: "Scripts/crates/hero/src/lib.rs".to_owned(),
                line: 27,
                column: 9,
                message: "expected `;`".to_owned(),
            },
            ScriptCompileDiagnostic {
                language: ae_app::CompiledScriptLanguage::Rust,
                severity: CompileDiagnosticSeverity::Warning,
                file: String::new(),
                line: 0,
                column: 0,
                message: "crate metadata notice".to_owned(),
            },
        ]);

        let lock = ae_editor::editor_logger::LOGGER
            .logs
            .lock()
            .expect("logger lock");
        assert_eq!(lock.len(), 2);
        assert_eq!(
            lock[0].source_file.as_deref(),
            Some("Scripts/crates/hero/src/lib.rs")
        );
        assert_eq!(lock[0].source_line, Some(27));
        assert_eq!(lock[0].level, log::Level::Error);
        assert_eq!(lock[1].source_file, None);
        assert_eq!(lock[1].source_line, None);
        assert_eq!(lock[1].level, log::Level::Warn);
        drop(lock);
        ae_editor::editor_logger::LOGGER.clear();
    }
}