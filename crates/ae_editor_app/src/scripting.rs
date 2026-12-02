// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Desktop studio scripting coordinator managing backend selection (`Wasmi` / `Wasmtime` / `Rhai`),
//! live Rust->WASM background compilation, `0 ms` Rhai hot-reload, cursor-lock overrides, and
//! external `$EDITOR` line launching.

use ae_app::{
    CompileDiagnosticSeverity, EntityScriptAttachmentSnapshot, LiveCompileEvent,
    LiveCompilerConfig, LiveScriptCompiler, ScriptCompileDiagnostic, ScriptWorkspacePaths,
    SimulationHost, WasmVmPreference, configure_script_backends, open_script_in_external_editor,
};
use ae_ecs::{Entity, World};
use ae_editor_ui::ui::ScriptDataInspectorEntry;
use ae_plugin_api::{ScriptLanguageKind, ScriptStack};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

/// Non-blocking OS file dialog outcome routed back to [`EditorScriptingHost`].
pub(crate) enum PendingScriptDialogOutcome {
    /// Attach the chosen `.wasm` or `.rhai` file onto `entity`.
    Attach {
        /// Target ECS entity receiving the attachment.
        entity: Entity,
        /// Selected script file path returned by the OS dialog.
        path: PathBuf,
    },
    /// Assign a picked asset path into an existing `ScriptAttachment::overrides` entry.
    SetAssetPathOverride {
        /// Entity owning the [`ScriptStack`].
        entity: Entity,
        /// Target attachment identifier inside `ScriptStack`.
        attachment_id: u64,
        /// Exported `AssetPath` property key.
        prop_name: String,
        /// Selected workspace or OS asset file path.
        path: PathBuf,
    },
}

/// Encapsulates editor-side scripting toolchain, hot-reload state, diagnostics, cursor locks,
/// Inspector schema/snapshot caches, and `.aedata` document focus.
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
    /// Active shared `.aedata` asset open inside the Inspector panel, if any.
    pub inspected_script_data: Option<ScriptDataInspectorEntry>,
    /// Cached schema/health/snapshot descriptors for the selected entity's [`ScriptStack`].
    pub cached_entity_scripts: Vec<EntityScriptAttachmentSnapshot>,
    /// Last `(entity_bits, is_play_paused, stack_signature, cache_epoch)` used to build `cached_entity_scripts`.
    cached_inspector_key: Option<(u64, bool, u64, u64)>,
    /// Monotonic invalidation nonce bumped after reloads, edits, or mode transitions.
    inspector_cache_epoch: u64,
    /// Pending async OS file-picker receivers for script attachment / `AssetPath` properties.
    pub(crate) pending_dialogs: Vec<Receiver<PendingScriptDialogOutcome>>,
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
            inspected_script_data: None,
            cached_entity_scripts: Vec::new(),
            cached_inspector_key: None,
            inspector_cache_epoch: 1,
            pending_dialogs: Vec::new(),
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

    /// Clears transient Play-session script overrides across `Edit <-> Play` mode transitions
    /// and invalidates cached entity script snapshots.
    pub const fn reset_for_mode_transition(&mut self) {
        self.script_cursor_lock_override = None;
        self.cached_inspector_key = None;
        self.inspector_cache_epoch = self.inspector_cache_epoch.wrapping_add(1);
    }

    /// Forces the Inspector entity-script snapshot cache to refresh on the next frame.
    pub const fn invalidate_inspector_cache(&mut self) {
        self.cached_inspector_key = None;
        self.inspector_cache_epoch = self.inspector_cache_epoch.wrapping_add(1);
    }

    /// Refreshes [`Self::cached_entity_scripts`] when the selected entity, Play-pause state,
    /// attached [`ScriptStack`] structure, or invalidation epoch changes.
    pub fn refresh_inspector_snapshots(
        &mut self,
        sim: &mut SimulationHost,
        world: &World,
        selected: Option<Entity>,
        is_play_paused: bool,
    ) {
        let Some(entity) = selected else {
            self.cached_entity_scripts.clear();
            self.cached_inspector_key = None;
            return;
        };
        let Some(sig) = entity_stack_signature(world, entity) else {
            self.cached_entity_scripts.clear();
            self.cached_inspector_key = None;
            return;
        };
        let key = (
            entity.to_bits().get(),
            is_play_paused,
            sig,
            self.inspector_cache_epoch,
        );
        if self.cached_inspector_key == Some(key) {
            return;
        }
        self.cached_entity_scripts = sim.inspect_entity_scripts(world, entity, is_play_paused);
        self.cached_inspector_key = Some(key);
    }

    /// Loads and validates a shared `.aedata` asset into [`Self::inspected_script_data`].
    pub fn inspect_script_data_file(&mut self, path: &Path) {
        self.inspected_script_data = Some(load_script_data_entry(path));
    }

    /// Dismisses the active `.aedata` document from Inspector focus.
    pub fn close_script_data_inspector(&mut self) {
        self.inspected_script_data = None;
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
                            self.invalidate_inspector_cache();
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
            let rhai_msg = self.poll_rhai_mtimes(sim, world);
            if rhai_msg.is_some() {
                self.invalidate_inspector_cache();
            }
            status_msg = status_msg.or(rhai_msg);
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

/// Computes an FNV-1a structural fingerprint of `entity`'s [`ScriptStack`], returning `None`
/// when `entity` lacks a stack or has zero attachments.
fn entity_stack_signature(world: &World, entity: Entity) -> Option<u64> {
    world
        .inspect::<ScriptStack, _>(entity, |stack| {
            if stack.entries.is_empty() {
                return None;
            }
            let mut h = 0xcbf2_9ce4_8422_2325_u64;
            for att in &stack.entries {
                for b in att.attachment_id.to_le_bytes() {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                h ^= u64::from(att.enabled);
                h = h.wrapping_mul(0x0100_0000_01b3);
                h ^= match att.language {
                    ScriptLanguageKind::Wasm => 1,
                    ScriptLanguageKind::Rhai => 2,
                };
                h = h.wrapping_mul(0x0100_0000_01b3);
                for b in att.script_path.as_bytes() {
                    h ^= u64::from(*b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                for b in att.execution_order.to_le_bytes() {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                h ^= u64::from(att.parallel);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            Some(h)
        })
        .ok()?
}

/// Reads and validates an `.aedata` document from `path` with path-traversal rejection.
#[must_use]
pub fn load_script_data_entry(path: &Path) -> ScriptDataInspectorEntry {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|comp| matches!(comp, Component::ParentDir))
    {
        return ScriptDataInspectorEntry {
            path: path.to_path_buf(),
            asset: Err(format!("Refusing unsafe .aedata path '{}'", path.display())),
        };
    }
    let asset = match std::fs::read(path) {
        Ok(bytes) => ae_world::decode_script_data_auto(&bytes).map_err(|e| e.to_string()),
        Err(err) => Err(format!("Failed to read '{}': {err}", path.display())),
    };
    ScriptDataInspectorEntry {
        path: path.to_path_buf(),
        asset,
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

    #[test]
    fn test_load_script_data_entry_valid_corrupt_and_traversal_paths() {
        let dir = std::env::temp_dir().join(format!("ae_editor_app_aedata_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        // Negative boundary: traversal and empty paths are rejected cleanly without disk reads.
        let empty = load_script_data_entry(Path::new(""));
        assert!(empty.asset.is_err());
        let traversal = load_script_data_entry(Path::new("../secret.aedata"));
        assert!(traversal.asset.is_err());

        // Negative boundary: corrupt bytes yield decode error rather than panicking.
        let corrupt_path = dir.join("broken.aedata");
        std::fs::write(&corrupt_path, b"not-valid-aedata").expect("write corrupt");
        assert!(load_script_data_entry(&corrupt_path).asset.is_err());

        // Positive path: valid saved `.aedata` decodes cleanly via host helper.
        let mut asset = ae_plugin_api::ScriptDataAsset::new("npc_tuning");
        asset
            .fields
            .insert("hp".to_owned(), ae_plugin_api::ScriptDataValue::Int(250));
        let valid_path = dir.join("npc.aedata");
        ae_assets::file_ops::save_script_data_asset(&valid_path, &asset).expect("save .aedata");
        let mut host = EditorScriptingHost::new();
        host.inspect_script_data_file(&valid_path);
        let loaded = host
            .inspected_script_data
            .as_ref()
            .and_then(|e| e.asset.as_ref().ok())
            .expect("valid .aedata decoded");
        assert_eq!(loaded.schema_name, "npc_tuning");
        assert_eq!(
            loaded.fields.get("hp"),
            Some(&ae_plugin_api::ScriptDataValue::Int(250))
        );

        host.close_script_data_inspector();
        assert!(host.inspected_script_data.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_entity_stack_signature_tracks_structural_changes() {
        let mut world = World::new();
        let empty_ent = world.spawn(());
        assert_eq!(entity_stack_signature(&world, empty_ent), None);

        let mut stack = ScriptStack::new();
        stack.push(ae_plugin_api::ScriptAttachment::new(
            1,
            "Scripts/a.rhai",
            ScriptLanguageKind::Rhai,
        ));
        let scripted = world.spawn((stack,));
        let sig_before = entity_stack_signature(&world, scripted).expect("non-empty signature");

        world
            .mutate::<ScriptStack, _>(scripted, |s| {
                s.entries[0].execution_order = 12;
            })
            .expect("mutate script stack");
        let sig_after = entity_stack_signature(&world, scripted).expect("updated signature");
        assert_ne!(sig_before, sig_after);
    }
}