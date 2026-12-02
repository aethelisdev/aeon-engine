// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor UI action handlers for script/data asset creation and interactive Watch REPL evaluation.

use crate::session::EditorSession;
use ae_editor_ui::ui::CreateScriptLanguage;
use std::path::Path;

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