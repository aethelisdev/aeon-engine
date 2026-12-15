// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor UI action handlers for script/data asset creation, Inspector `ScriptStack`/`.aedata`
//! operations, async script pickers, WASM VM backend preferences, and Watch REPL evaluation.

use crate::scripting::PendingScriptDialogOutcome;
use crate::session::EditorSession;
use ae_core::modules::EngineMode;
use ae_ecs::{Entity, World};
use ae_editor_ui::ui::{CreateScriptLanguage, PanelId, ScriptInspectorAction};
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptPropertyValue, ScriptStack};
use irisui::prelude::Color;
use std::path::{Path, PathBuf};

/// Creates a starter Rust WASM crate (`Scripts/crates/`) or Rhai behavior script (`.rhai`)
/// from an Asset Browser context-menu request, logs the created path, and refreshes Asset Browser.
pub(crate) fn handle_create_script_asset(
    engine: &mut EditorSession,
    folder: &Path,
    language: CreateScriptLanguage,
    name: &str,
) {
    match language {
        CreateScriptLanguage::Rust => {
            let paths = ae_app::ScriptWorkspacePaths::new(Path::new("."));
            match ae_app::create_script_from_template(
                &paths,
                ae_app::CompiledScriptLanguage::Rust,
                name,
            ) {
                Ok(gen_files) => {
                    engine.scripting.start_live_compiler_if_present();
                    let path_str = gen_files.primary_source.to_string_lossy().into_owned();
                    ae_editor::editor_logger::LOGGER.push_sourced(
                        log::Level::Info,
                        "script-gen",
                        format!("Created Rust WASM script: {path_str}"),
                        Some(path_str),
                        Some(1),
                    );
                    engine.ui.refresh_asset_browser(None);
                    engine.ui.set_status_message(
                        format!("Created Rust script '{}'", gen_files.identifier),
                        irisui::prelude::Color::GREEN,
                    );
                }
                Err(err) => {
                    log::warn!("Create Rust script failed: {err}");
                    engine.ui.set_status_message(
                        format!("Create Rust script failed: {err}"),
                        irisui::prelude::Color::RED,
                    );
                }
            }
        }
        CreateScriptLanguage::Rhai => {
            match ae_app::create_rhai_script_asset(Path::new("."), Some(folder), name) {
                Ok(created_path) => {
                    let path_str = created_path.to_string_lossy().into_owned();
                    ae_editor::editor_logger::LOGGER.push_sourced(
                        log::Level::Info,
                        "script-gen",
                        format!("Created Rhai script: {path_str}"),
                        Some(path_str),
                        Some(1),
                    );
                    engine.ui.refresh_asset_browser(None);
                    engine.ui.set_status_message(
                        format!("Created Rhai script '{}'", created_path.display()),
                        irisui::prelude::Color::GREEN,
                    );
                }
                Err(err) => {
                    log::warn!("Create Rhai script failed: {err}");
                    engine.ui.set_status_message(
                        format!("Create Rhai script failed: {err}"),
                        irisui::prelude::Color::RED,
                    );
                }
            }
        }
    }
}

/// Evaluates an interactive Console Rhai Watch / REPL expression against `(entity, attachment_id)`
/// and appends formatted `> expr` / `=> value` (or error) records into the Console log feed.
pub(crate) fn handle_eval_script_watch(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    attachment_id: u64,
    expression: &str,
) {
    ae_editor::editor_logger::LOGGER.push_sourced(
        log::Level::Info,
        "watch",
        format!("> {expression}"),
        None,
        None,
    );
    match engine.sim.eval_script_watch(
        &mut engine.core,
        &mut engine.render,
        entity,
        attachment_id,
        expression,
    ) {
        Ok(val) => {
            ae_editor::editor_logger::LOGGER.push_sourced(
                log::Level::Info,
                "watch",
                format!("=> {val}"),
                None,
                None,
            );
            engine.ui.set_status_message(
                format!("Watch: {val}"),
                irisui::prelude::Color::rgb(0.0, 0.898, 1.0),
            );
        }
        Err(err) => {
            ae_editor::editor_logger::LOGGER.push_sourced(
                log::Level::Error,
                "watch",
                err.clone(),
                None,
                None,
            );
            engine
                .ui
                .set_status_message(err, irisui::prelude::Color::RED);
        }
    }
}

/// Dispatches all [`ScriptInspectorAction`] variants emitted by Inspector, Assets, and
/// Preferences UI cards, returning `(physics_dirty, full_ui_invalidate)`.
pub(crate) fn handle_script_inspector_action(
    engine: &mut EditorSession,
    action: ScriptInspectorAction,
) -> (bool, bool) {
    match action {
        ScriptInspectorAction::AttachScript {
            entity,
            script_path,
            language,
        } => {
            attach_script_to_entity_and_validate(engine, entity, &script_path, language);
            (false, true)
        }
        ScriptInspectorAction::PickAndAttachScript { entity } => {
            super::dialogs::spawn_file_dialog(&mut engine.scripting.pending_dialogs, move || {
                #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
                {
                    rfd::FileDialog::new()
                        .add_filter("Aeon Scripts", &["rhai", "wasm"])
                        .pick_file()
                        .map(|path| PendingScriptDialogOutcome::Attach { entity, path })
                }
                #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
                {
                    let _ = entity;
                    None
                }
            });
            (false, false)
        }
        ScriptInspectorAction::ValidateAttachment {
            entity,
            attachment_id,
        } => {
            run_edit_validation(engine, entity, attachment_id);
            engine.scripting.invalidate_inspector_cache();
            (false, true)
        }
        ScriptInspectorAction::ResetFault {
            entity,
            attachment_id,
        } => {
            let cleared = engine
                .sim
                .script_manager
                .reset_fault(entity.to_bits().get(), attachment_id);
            engine.scripting.invalidate_inspector_cache();
            if cleared {
                engine
                    .ui
                    .set_status_message("Reset Faulted script state", Color::GREEN);
            }
            (false, true)
        }
        ScriptInspectorAction::ReloadAttachment {
            entity,
            attachment_id,
        } => {
            match engine
                .sim
                .reload_script_attachment(&engine.core.world, entity, attachment_id)
            {
                Ok(reloaded) => engine.ui.set_status_message(
                    format!("Reloaded {reloaded} script attachment(s)"),
                    Color::rgb(0.0, 0.898, 1.0),
                ),
                Err(err) => {
                    log::warn!("Reload script failed: {err}");
                    engine
                        .ui
                        .set_status_message(err, irisui::prelude::Color::RED);
                }
            }
            engine.flush_script_logs_to_logger();
            engine.scripting.invalidate_inspector_cache();
            (false, true)
        }
        ScriptInspectorAction::UpdatePausedField {
            entity,
            attachment_id,
            field_name,
            value,
        } => {
            let applied =
                engine
                    .sim
                    .update_paused_script_field(entity, attachment_id, &field_name, value);
            if !applied {
                log::warn!(
                    "Paused snapshot field '{field_name}' on attachment {attachment_id} did not apply"
                );
            }
            engine.scripting.invalidate_inspector_cache();
            (false, false)
        }
        ScriptInspectorAction::PickAssetPathProperty {
            entity,
            attachment_id,
            prop_name,
        } => {
            super::dialogs::spawn_file_dialog(&mut engine.scripting.pending_dialogs, move || {
                #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
                {
                    rfd::FileDialog::new()
                        .add_filter(
                            "Aeon Assets",
                            &[
                                "aedata", "aescene", "glb", "gltf", "obj", "fbx", "png", "jpg",
                                "wav", "ogg", "rhai", "wasm",
                            ],
                        )
                        .pick_file()
                        .map(|path| PendingScriptDialogOutcome::SetAssetPathOverride {
                            entity,
                            attachment_id,
                            prop_name,
                            path,
                        })
                }
                #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
                {
                    let _ = (entity, attachment_id, prop_name);
                    None
                }
            });
            (false, false)
        }
        ScriptInspectorAction::InspectScriptDataAsset(path) => {
            engine.scripting.inspect_script_data_file(&path);
            engine.ui.open_or_focus_panel(PanelId::Inspector);
            engine.ui.tag_panel_redraw(PanelId::Inspector);
            (false, true)
        }
        ScriptInspectorAction::CloseScriptDataInspector => {
            engine.scripting.close_script_data_inspector();
            engine.ui.tag_panel_redraw(PanelId::Inspector);
            (false, true)
        }
        ScriptInspectorAction::SaveScriptDataAsset { path, asset } => {
            match ae_assets::file_ops::save_script_data_asset(&path, &asset) {
                Ok(()) => {
                    engine.sim.script_data_cache.clear();
                    engine.scripting.inspect_script_data_file(&path);
                    engine.ui.refresh_asset_browser(None);
                    engine
                        .ui
                        .set_status_message(format!("Saved {}", path.display()), Color::GREEN);
                }
                Err(err) => {
                    log::warn!("Save .aedata failed: {err}");
                    engine.ui.set_status_message(err, Color::RED);
                }
            }
            (false, true)
        }
        ScriptInspectorAction::SetWasmVmPreference(pref) => {
            engine.scripting.set_wasm_preference(&mut engine.sim, pref);
            engine.scripting.invalidate_inspector_cache();
            engine.ui.set_status_message(
                format!("WASM VM backend set to {pref:?}"),
                Color::rgb(0.0, 0.898, 1.0),
            );
            (false, true)
        }
    }
}

/// Drains non-blocking OS file-picker outcomes queued by Inspector scripting controls.
pub(crate) fn poll_script_dialogs(engine: &mut EditorSession) {
    if engine.scripting.pending_dialogs.is_empty() {
        return;
    }
    let mut completed = Vec::new();
    engine.scripting.pending_dialogs.retain(|rx| {
        loop {
            match rx.try_recv() {
                Ok(outcome) => completed.push(outcome),
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
            }
        }
    });
    if completed.is_empty() {
        return;
    }

    for outcome in completed {
        match outcome {
            PendingScriptDialogOutcome::Attach { entity, path } => {
                match infer_script_language(&path) {
                    Some(lang) => {
                        let rel = normalize_project_relative_path(&path);
                        attach_script_to_entity_and_validate(engine, entity, &rel, lang);
                    }
                    None => engine.ui.set_status_message(
                        format!("Unsupported script extension: {}", path.display()),
                        Color::RED,
                    ),
                }
            }
            PendingScriptDialogOutcome::SetAssetPathOverride {
                entity,
                attachment_id,
                prop_name,
                path,
            } => {
                let rel = normalize_project_relative_path(&path);
                let updated = engine.core.world.mutate::<ScriptStack, _>(entity, |stack| {
                    if let Some(att) = stack
                        .entries
                        .iter_mut()
                        .find(|entry| entry.attachment_id == attachment_id)
                    {
                        att.overrides
                            .insert(prop_name, ScriptPropertyValue::AssetPath(rel));
                        true
                    } else {
                        false
                    }
                });
                if updated == Ok(true) {
                    run_edit_validation(engine, entity, attachment_id);
                    engine.scripting.invalidate_inspector_cache();
                }
            }
        }
    }
    engine.ui.invalidate_all();
}

fn attach_script_to_entity_and_validate(
    engine: &mut EditorSession,
    entity: Entity,
    script_path: &str,
    language: ScriptLanguageKind,
) {
    if let Some(attachment_id) =
        attach_script_to_entity(&mut engine.core.world, entity, script_path, language)
    {
        run_edit_validation(engine, entity, attachment_id);
        engine.scripting.invalidate_inspector_cache();
        engine.ui.set_status_message(
            format!("Attached script '{script_path}'"),
            Color::rgb(0.0, 0.898, 1.0),
        );
    }
}

fn run_edit_validation(engine: &mut EditorSession, entity: Entity, attachment_id: u64) {
    if engine.window.mode != EngineMode::Edit {
        return;
    }
    engine.sim.validate_script_attachment(
        &mut engine.core,
        &mut engine.render,
        entity,
        attachment_id,
    );
    engine.flush_script_logs_to_logger();
}

/// Inserts or appends a deterministic [`ScriptAttachment`] onto `entity`'s [`ScriptStack`].
///
/// Returns `None` if `entity` no longer exists or `script_path` is empty.
pub(crate) fn attach_script_to_entity(
    world: &mut World,
    entity: Entity,
    script_path: &str,
    language: ScriptLanguageKind,
) -> Option<u64> {
    let trimmed = script_path.trim();
    if trimmed.is_empty() || !world.contains(entity) {
        return None;
    }
    if world.inspect::<ScriptStack, _>(entity, |_| ()).is_err() {
        let _ = world.insert_one(entity, ScriptStack::new());
    }
    world
        .mutate::<ScriptStack, _>(entity, |stack| {
            let next_id = stack
                .entries
                .iter()
                .map(|e| e.attachment_id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            stack.push(ScriptAttachment::new(next_id, trimmed, language));
            next_id
        })
        .ok()
}

/// Maps `.rhai` / `.wasm` file extensions onto typed [`ScriptLanguageKind`] variants.
#[must_use]
fn infer_script_language(path: &Path) -> Option<ScriptLanguageKind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("rhai") {
        Some(ScriptLanguageKind::Rhai)
    } else if ext.eq_ignore_ascii_case("wasm") {
        Some(ScriptLanguageKind::Wasm)
    } else {
        None
    }
}

/// Normalizes `path` relative to workspace `cwd` with `/` separators when possible.
#[must_use]
fn normalize_project_relative_path(path: &Path) -> String {
    let normalized: PathBuf = std::env::current_dir()
        .ok()
        .and_then(|cwd| path.strip_prefix(cwd).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| path.to_path_buf());
    normalized.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attach_script_to_entity_assigns_monotonic_ids_and_rejects_empty() {
        let mut world = World::new();
        let ent = world.spawn(());

        // Negative boundary: empty/whitespace paths must not synthesize a ScriptStack.
        assert_eq!(
            attach_script_to_entity(&mut world, ent, "   ", ScriptLanguageKind::Rhai),
            None
        );
        assert!(world.get_cloned::<ScriptStack>(ent).is_err());

        let id1 =
            attach_script_to_entity(&mut world, ent, "Scripts/a.rhai", ScriptLanguageKind::Rhai)
                .expect("attach first");
        let id2 =
            attach_script_to_entity(&mut world, ent, "Scripts/b.wasm", ScriptLanguageKind::Wasm)
                .expect("attach second");
        assert_eq!((id1, id2), (1, 2));

        let stack = world.get_cloned::<ScriptStack>(ent).expect("stack present");
        assert_eq!(stack.entries.len(), 2);
        assert_eq!(stack.entries[1].language, ScriptLanguageKind::Wasm);
    }

    #[test]
    fn test_infer_script_language_handles_case_and_unknown_extensions() {
        assert_eq!(
            infer_script_language(Path::new("Scripts/hero.RHAI")),
            Some(ScriptLanguageKind::Rhai)
        );
        assert_eq!(
            infer_script_language(Path::new("Scripts/hero.wasm")),
            Some(ScriptLanguageKind::Wasm)
        );
        assert_eq!(infer_script_language(Path::new("Scripts/readme.txt")), None);
        assert_eq!(infer_script_language(Path::new("Scripts/noext")), None);
    }
}
