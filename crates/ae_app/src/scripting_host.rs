// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular scripting backend selection, live compiler re-exports, and external `$EDITOR`
//! script-line launcher helpers for [`crate::SimulationHost`].
//!
//! Keeps [`crate::simulation_host`] strictly focused on simulation stepping while isolating
//! feature-gated WASM (`WasmiBackend`/`WasmtimeBackend`) and Rhai (`RhaiBackend`) wiring as well
//! as desktop IDE process invocation.

use crate::simulation_host::SimulationHost;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[cfg(feature = "script-live-compiler")]
pub use ae_scripting_wasm::{
    CompileBatchResult, CompileDiagnosticSeverity, CompiledWasmArtifact, LiveCompileEvent,
    LiveCompilerConfig, LiveScriptCompiler, ScriptCompileDiagnostic,
};
#[cfg(feature = "script-wasmi")]
pub use ae_scripting_wasm::{
    CompiledScriptLanguage, ScriptWorkspacePaths, WasmVmPreference, create_script_from_template,
};

/// Returns `true` when the desktop `Wasmtime` Cranelift JIT backend is compiled into this build.
///
/// Always returns `false` on Android or interpreter-only runtime builds so editor preferences
/// can present accurate availability without probing `cfg!` flags outside `ae_app`.
#[must_use]
pub const fn is_wasmtime_compiled() -> bool {
    cfg!(all(feature = "script-wasmtime", not(target_os = "android")))
}

/// Registers configured scripting runtime backends (`WasmiBackend` or desktop `WasmtimeBackend`,
/// plus `RhaiBackend`) into `sim.script_manager`.
///
/// Android and default runtime builds enable `script-wasmi` + `script-rhai` only, while desktop
/// editor builds may select [`WasmVmPreference::Wasmtime`] when compiled with `script-wasmtime`.
#[cfg(feature = "script-wasmi")]
pub fn configure_script_backends(sim: &mut SimulationHost, wasm_preference: WasmVmPreference) {
    let use_wasmtime = match wasm_preference {
        WasmVmPreference::Auto => {
            cfg!(all(feature = "script-wasmtime", not(target_os = "android")))
        }
        WasmVmPreference::Wasmi => false,
        WasmVmPreference::Wasmtime => true,
    };

    if use_wasmtime {
        #[cfg(feature = "script-wasmtime")]
        {
            sim.script_manager
                .register_backend(Box::new(ae_scripting_wasm::WasmtimeBackend::new()));
        }
        #[cfg(not(feature = "script-wasmtime"))]
        {
            log::warn!(
                "WasmVmPreference::Wasmtime requested without 'script-wasmtime' feature; using WasmiBackend"
            );
            sim.script_manager
                .register_backend(Box::new(ae_scripting_wasm::WasmiBackend::new()));
        }
    } else {
        sim.script_manager
            .register_backend(Box::new(ae_scripting_wasm::WasmiBackend::new()));
    }

    #[cfg(feature = "script-rhai")]
    sim.script_manager
        .register_backend(Box::new(ae_scripting_rhai::RhaiBackend::new()));
}

/// Validates a project-relative or workspace script file path against directory traversal and
/// resolves it under `project_root`.
///
/// # Errors
/// Returns an error string when `file` is empty, escapes `project_root` (`..`), or is missing.
pub fn resolve_script_disk_path(project_root: &Path, file: &str) -> Result<PathBuf, String> {
    let trimmed = file.trim();
    if trimmed.is_empty() {
        return Err("Script file path cannot be empty".to_string());
    }
    let raw = Path::new(trimmed);
    for comp in raw.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!(
                "Refusing path traversal in script path '{trimmed}'"
            ));
        }
    }
    let resolved = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        project_root.join(raw)
    };
    if !resolved.exists() {
        return Err(format!(
            "Script source file not found: {}",
            resolved.display()
        ));
    }
    Ok(resolved)
}

/// Computes `(program, args)` to open `target_path` at optional 1-based `line` in `$VISUAL`/`$EDITOR`,
/// falling back to the host OS file opener (`xdg-open`, `open`, `cmd`) when neither env var is set.
#[must_use]
pub fn resolve_external_editor_invocation(
    env_editor: Option<&str>,
    target_path: &Path,
    line: Option<u32>,
) -> (String, Vec<String>) {
    let path_str = target_path.to_string_lossy().into_owned();
    let Some(raw_editor) = env_editor.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback_os_open_invocation(path_str);
    };

    let mut tokens = raw_editor.split_whitespace();
    let program = tokens.next().unwrap_or(raw_editor).to_string();
    let mut args: Vec<String> = tokens.map(str::to_owned).collect();

    let stem = Path::new(&program)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let target_line = line.filter(|&n| n > 0);

    match (stem.as_str(), target_line) {
        ("code" | "code-insiders" | "codium" | "cursor", Some(ln)) => {
            args.push("--goto".to_string());
            args.push(format!("{path_str}:{ln}"));
        }
        ("subl" | "sublime_text" | "zed", Some(ln)) => {
            args.push(format!("{path_str}:{ln}"));
        }
        ("vim" | "nvim" | "vi" | "nano" | "emacs" | "hx" | "kak", Some(ln)) => {
            args.push(format!("+{ln}"));
            args.push(path_str);
        }
        _ => args.push(path_str),
    }

    (program, args)
}

fn fallback_os_open_invocation(path_str: String) -> (String, Vec<String>) {
    if cfg!(target_os = "windows") {
        (
            "cmd".to_string(),
            vec![
                "/C".to_string(),
                "start".to_string(),
                String::new(),
                path_str,
            ],
        )
    } else if cfg!(target_os = "macos") {
        ("open".to_string(), vec![path_str])
    } else {
        ("xdg-open".to_string(), vec![path_str])
    }
}

/// Launches the configured external editor (`$VISUAL` / `$EDITOR` / OS fallback) non-blockingly at
/// `file` (and optional 1-based `line`).
///
/// # Errors
/// Returns an error string when path validation fails or spawning the editor process returns an OS error.
pub fn open_script_in_external_editor(
    project_root: &Path,
    file: &str,
    line: Option<u32>,
) -> Result<(), String> {
    let resolved = resolve_script_disk_path(project_root, file)?;
    let env_editor = std::env::var("VISUAL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::env::var("EDITOR")
                .ok()
                .filter(|v| !v.trim().is_empty())
        });
    let (program, args) =
        resolve_external_editor_invocation(env_editor.as_deref(), &resolved, line);
    Command::new(&program).args(&args).spawn().map_err(|err| {
        format!(
            "Failed launching '{program}' for '{}': {err}",
            resolved.display()
        )
    })?;
    Ok(())
}

/// Creates a starter Rhai behavior script (`<stem>.rhai`) in `target_folder` (or `<project_root>/Scripts/`
/// when `target_folder` is `None` or the generic `"assets"` root) and refreshes IDE autocomplete stubs.
///
/// Refuses invalid identifiers, path traversal (`..`), and overwriting existing scripts.
///
/// # Errors
/// Returns an error message when validation fails, the file exists, or I/O fails.
pub fn create_rhai_script_asset(
    project_root: &Path,
    target_folder: Option<&Path>,
    raw_name: &str,
) -> Result<PathBuf, String> {
    let trimmed = raw_name.trim();
    let stem = trimmed.strip_suffix(".rhai").unwrap_or(trimmed).trim();
    if stem.is_empty()
        || stem.contains('/')
        || stem.contains('\\')
        || stem.contains("..")
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "Invalid script name '{raw_name}': use alphanumeric ASCII characters, '_', or '-'"
        ));
    }

    let base_dir = match target_folder {
        Some(dir)
            if !dir.as_os_str().is_empty()
                && dir != Path::new(".")
                && dir != Path::new("assets") =>
        {
            if dir.components().any(|c| matches!(c, Component::ParentDir)) {
                return Err(format!(
                    "Refusing path traversal in target directory '{}'",
                    dir.display()
                ));
            }
            if dir.is_absolute() {
                dir.to_path_buf()
            } else {
                project_root.join(dir)
            }
        }
        _ => ae_world::ProjectWorkspaceLayout::new(project_root).scripts_dir(),
    };

    std::fs::create_dir_all(&base_dir)
        .map_err(|err| format!("Failed creating '{}': {err}", base_dir.display()))?;

    let target = base_dir.join(format!("{stem}.rhai"));
    if target.exists() {
        return Err(format!("Script already exists: {}", target.display()));
    }

    let body = format!(
        r#"// Aeon Engine Rhai behavior script: {stem}
// Available host API autocomplete stubs are maintained at Scripts/.aeon/aeon_api.rhai.

fn describe_properties() {{
    [
        #{{ name: "speed", group: "Movement", type: "Float", default: 4.0, range: [0.0, 50.0] }}
    ]
}}

fn on_start(_entity) {{
    log_info("{stem} initialized");
}}

fn on_update(dt) {{
    let dx = axis("Horizontal") * speed * dt;
    translate(SELF_ENTITY, dx, 0.0, 0.0);
}}
"#
    );
    std::fs::write(&target, body)
        .map_err(|err| format!("Failed writing '{}': {err}", target.display()))?;

    #[cfg(feature = "script-rhai")]
    if let Err(err) = ae_scripting_rhai::generate_rhai_workspace_stubs(project_root) {
        log::warn!("Rhai workspace stub refresh failed: {err}");
    }

    Ok(target)
}

impl SimulationHost {
    /// Collects scripting inspection snapshots (runtime health, reflected property schemas,
    /// and optional paused runtime field state) for every attachment on `entity`.
    pub fn inspect_entity_scripts(
        &mut self,
        world: &ae_ecs::World,
        entity: ae_ecs::Entity,
        include_paused_fields: bool,
    ) -> Vec<ae_scripting::EntityScriptAttachmentSnapshot> {
        let vfs_ref = self.active_vfs.as_deref();
        let mut loader =
            |path: &str, _lang: ae_plugin_api::ScriptLanguageKind| -> Option<Vec<u8>> {
                vfs_ref
                    .and_then(|v| v.read_bytes(path).ok())
                    .or_else(|| std::fs::read(path).ok())
            };
        self.script_manager.inspect_entity_attachments(
            world,
            entity,
            include_paused_fields,
            &mut loader,
        )
    }

    /// Invokes edit-time validation (`on_validate`) immediately after an Inspector script override
    /// or attachment property change without entering Play mode.
    pub fn validate_script_attachment(
        &mut self,
        core: &mut crate::core_world::CoreWorld,
        render: &mut crate::render_host::RenderHost,
        entity: ae_ecs::Entity,
        attachment_id: u64,
    ) {
        self.script_manager.invalidate_instance_sync();
        self.with_script_runtime(core, render, |mgr, inputs, vfs_ref| {
            let mut loader =
                |path: &str, _lang: ae_plugin_api::ScriptLanguageKind| -> Option<Vec<u8>> {
                    vfs_ref
                        .and_then(|v| v.read_bytes(path).ok())
                        .or_else(|| std::fs::read(path).ok())
                };
            mgr.invoke_on_validate(inputs, entity, attachment_id, &mut loader);
        });
        ae_transform::update_hierarchy_transforms(&mut core.world);
        self.physics_sync_dirty = true;
    }

    /// Forces a fresh read + reload of the script module backing `(entity, attachment_id)` so
    /// edited source/WASM bytes replace faulted or stale instances in-place.
    ///
    /// # Errors
    /// Returns a descriptive error string when the attachment cannot be found, disk/VFS bytes
    /// are missing, or module compilation/instantiation fails.
    pub fn reload_script_attachment(
        &mut self,
        world: &ae_ecs::World,
        entity: ae_ecs::Entity,
        attachment_id: u64,
    ) -> Result<usize, String> {
        let (language, script_path) = world
            .inspect::<ae_plugin_api::ScriptStack, Option<(ae_plugin_api::ScriptLanguageKind, String)>>(
                entity,
                |stack| {
                    stack
                        .entries
                        .iter()
                        .find(|a| a.attachment_id == attachment_id)
                        .map(|a| (a.language, a.script_path.clone()))
                },
            )
            .ok()
            .flatten()
            .ok_or_else(|| "Selected script attachment no longer exists on entity".to_owned())?;

        if script_path.trim().is_empty() {
            return Err("Script attachment path is empty".to_owned());
        }
        let bytes = self
            .read_vfs_or_disk_bytes(&script_path)
            .ok_or_else(|| format!("Failed to read script bytes for '{script_path}'"))?;
        self.script_manager
            .swap_reloaded_module(language, &script_path, &bytes, world)
    }

    /// Writes a paused runtime snapshot field back into `(entity, attachment_id)` so the edited
    /// live value takes effect on subsequent `Step` or `Resume` frames.
    pub fn update_paused_script_field(
        &mut self,
        entity: ae_ecs::Entity,
        attachment_id: u64,
        field_name: &str,
        value: ae_plugin_api::ScriptPropertyValue,
    ) -> bool {
        self.script_manager.apply_paused_snapshot_field(
            entity.to_bits().get(),
            attachment_id,
            field_name,
            value,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_external_editor_invocation_builds_line_jump_args_per_editor() {
        let script = Path::new("Scripts/player.rhai");

        let (prog, args) = resolve_external_editor_invocation(Some("code -r"), script, Some(42));
        assert_eq!(prog, "code");
        assert_eq!(args, vec!["-r", "--goto", "Scripts/player.rhai:42"]);

        let (prog_vim, args_vim) =
            resolve_external_editor_invocation(Some("/usr/bin/nvim"), script, Some(18));
        assert_eq!(prog_vim, "/usr/bin/nvim");
        assert_eq!(args_vim, vec!["+18", "Scripts/player.rhai"]);

        let (prog_zed, args_zed) = resolve_external_editor_invocation(Some("zed"), script, Some(7));
        assert_eq!(prog_zed, "zed");
        assert_eq!(args_zed, vec!["Scripts/player.rhai:7"]);

        // Zero/absent line number opens file without corrupting line flags.
        let (_, args_no_line) = resolve_external_editor_invocation(Some("code"), script, Some(0));
        assert_eq!(args_no_line, vec!["Scripts/player.rhai"]);
    }

    #[test]
    fn test_resolve_script_disk_path_rejects_empty_traversal_and_missing_files() {
        let root = std::env::temp_dir();
        assert!(resolve_script_disk_path(&root, "").is_err());
        assert!(resolve_script_disk_path(&root, "../etc/passwd").is_err());
        assert!(resolve_script_disk_path(&root, "nonexistent_aeon_script_42.rhai").is_err());
    }

    #[test]
    fn test_configure_script_backends_executes_rhai_debug_lines_and_cursor_lock() {
        use ae_audio::AudioManager;
        use ae_core::events::DynamicEventBus;
        use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
        use ae_scripting::{ScriptPlatformExecutor, ScriptTickInputs};

        struct DummyPlatform {
            cursor_locked: Option<bool>,
        }
        impl ScriptPlatformExecutor for DummyPlatform {
            fn spawn_prefab(
                &mut self,
                _world: &mut ae_ecs::World,
                _reserved_root: ae_ecs::Entity,
                _path: &str,
                _position: [f32; 3],
            ) -> Result<(), String> {
                Ok(())
            }
            fn play_audio(&mut self, _clip_path: &str, _volume: f32, _pitch: f32) {}
            fn set_cursor_locked(&mut self, locked: bool) {
                self.cursor_locked = Some(locked);
            }
        }

        let mut sim = SimulationHost::new(AudioManager::new(), None, false);
        configure_script_backends(&mut sim, WasmVmPreference::Auto);

        let mut world = ae_ecs::World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            1,
            "Scripts/debug_cursor.rhai",
            ScriptLanguageKind::Rhai,
        ));
        world.spawn((stack,));

        let mut bus = DynamicEventBus::new();
        let mut platform = DummyPlatform {
            cursor_locked: None,
        };
        let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
            (path == "Scripts/debug_cursor.rhai").then(|| {
                br#"
                    fn on_update(dt) {
                        debug_draw_line(vec3(0.0, 0.0, 0.0), vec3(1.0, 2.0, 3.0), vec3(1.0, 0.25, 0.0));
                        set_cursor_locked(true);
                    }
                "#
                .to_vec()
            })
        };

        sim.script_manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: Some(&mut platform),
            },
            &mut loader,
            1.0 / 60.0,
        );

        assert_eq!(platform.cursor_locked, Some(true));
        let lines = sim.script_manager.take_debug_line_vertices();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(lines[1].position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn test_create_rhai_script_asset_validates_writes_stubs_and_prevents_overwrite() {
        let root = std::env::temp_dir().join(format!("ae_app_create_rhai_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        assert!(create_rhai_script_asset(&root, None, "").is_err());
        assert!(create_rhai_script_asset(&root, None, "../bad").is_err());
        assert!(create_rhai_script_asset(&root, Some(Path::new("../escape")), "ok").is_err());

        let created =
            create_rhai_script_asset(&root, Some(Path::new("assets")), "player_ctrl.rhai")
                .expect("create starter .rhai in Scripts/");
        assert!(created.ends_with("Scripts/player_ctrl.rhai"));
        let source = std::fs::read_to_string(&created).expect("read .rhai source");
        assert!(source.contains("fn on_update(dt)"));
        assert!(root.join("Scripts/.aeon/aeon_api.rhai").is_file());
        assert!(root.join("Scripts/rhai.toml").is_file());

        // Overwrite protection must block recreating the same script.
        assert!(create_rhai_script_asset(&root, None, "player_ctrl").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
