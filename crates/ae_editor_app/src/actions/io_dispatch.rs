// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scene, prefab, asset browser, and script asset I/O action dispatch extracted from `dispatcher`.

use super::{asset_import, scene_io, scripting};
use crate::session::EditorSession;
use ae_editor_ui::ui::EngineUiAction;
use std::path::Path;

fn run_asset_file_op<T, E: std::fmt::Display>(
    engine: &mut EditorSession,
    label: &str,
    refresh_path: Option<&Path>,
    res: Result<T, E>,
) {
    if let Err(err) = res {
        log::warn!("{label} failed: {err}");
        engine
            .ui
            .set_status_message(format!("{label}: {err}"), irisui::prelude::Color::RED);
        return;
    }
    engine.ui.refresh_asset_browser(refresh_path);
}

/// Executes a component add/remove mutation and records an atomic Undo/Redo entry when presence
/// or serialized component state changed.
pub(super) fn mutate_component_presence_with_undo(
    engine: &mut EditorSession,
    ent: ae_ecs::Entity,
    type_name: &'static str,
    add: bool,
) -> (bool, bool) {
    let registry = ae_plugin_api::engine_component_registry();
    let old_data = registry
        .get_by_name(type_name)
        .and_then(|h| h.capture(&engine.core.world, ent));
    if add {
        ae_scene::components::add_component(&mut engine.core.world, ent, type_name);
        if ae_uidesign::is_ui_scene_component(type_name) {
            let _ = ae_uidesign::attach_to_ui_canvas(&mut engine.core.world, ent);
        }
    } else {
        ae_scene::components::remove_component(&mut engine.core.world, ent, type_name);
    }
    let new_data = registry
        .get_by_name(type_name)
        .and_then(|h| h.capture(&engine.core.world, ent));
    if old_data != new_data {
        ae_editor::history::push_undo(
            &mut engine.editor,
            ae_editor::undo_redo::Command::Modify(
                ent,
                ae_editor::undo_redo::Property::ComponentPresence {
                    type_name: type_name.to_owned(),
                    old_data,
                    new_data,
                },
            ),
        );
        engine.editor.redo_stack.clear();
    }
    engine.scripting.invalidate_inspector_cache();
    (true, true)
}

/// Dispatches scene, prefab, asset browser, and script creation/watch actions.
///
/// Returns `Some((physics_dirty, full_ui_invalidate))` when handled, or `None` for other variants.
pub(super) fn try_dispatch_io_action(
    engine: &mut EditorSession,
    action: EngineUiAction,
) -> Option<(bool, bool)> {
    match action {
        EngineUiAction::OpenModelDialog => {
            asset_import::handle_open_model_dialog(engine);
            Some((false, false))
        }
        EngineUiAction::ImportDroppedFiles { paths, target } => {
            asset_import::handle_import_dropped_files(engine, paths, target);
            Some((true, true))
        }
        EngineUiAction::OpenLoadPrefabDialog => {
            scene_io::handle_open_load_prefab_dialog(engine);
            Some((false, false))
        }
        EngineUiAction::OpenSaveSceneDialog | EngineUiAction::SaveScene => {
            scene_io::handle_open_save_scene_dialog(engine);
            Some((false, false))
        }
        EngineUiAction::OpenLoadSceneDialog | EngineUiAction::LoadScene => {
            scene_io::handle_open_load_scene_dialog(engine);
            Some((false, false))
        }
        EngineUiAction::SaveSceneToPath(path) => {
            scene_io::handle_save_scene_to_path(engine, path);
            Some((false, true))
        }
        EngineUiAction::LoadSceneFromPath(path) => {
            scene_io::handle_load_scene_from_path(engine, path);
            Some((true, true))
        }
        EngineUiAction::ClearRecentScenes => {
            scene_io::handle_clear_recent_scenes(engine);
            Some((false, false))
        }
        EngineUiAction::SaveEntityAsPrefab(ent, path) => {
            scene_io::handle_save_entity_as_prefab(engine, ent, path);
            Some((false, false))
        }
        EngineUiAction::InstantiatePrefab(path) => {
            scene_io::handle_instantiate_prefab(engine, path);
            Some((true, true))
        }
        EngineUiAction::Exit => {
            engine.editor.should_exit = true;
            Some((false, false))
        }
        EngineUiAction::DeleteAssetOrFolder(path) => {
            let res = ae_assets::file_ops::delete_asset_or_folder(&path);
            run_asset_file_op(engine, "Delete asset", Some(path.as_path()), res);
            Some((false, true))
        }
        EngineUiAction::CreateSubfolder { parent, name } => {
            let res = ae_assets::file_ops::create_subfolder(&parent, &name);
            run_asset_file_op(engine, "Create subfolder", None, res);
            Some((false, true))
        }
        EngineUiAction::RenameAssetOrFolder { target, new_name } => {
            let res = ae_assets::file_ops::rename_asset_or_folder(&target, &new_name);
            run_asset_file_op(engine, "Rename asset", None, res);
            Some((false, true))
        }
        EngineUiAction::CreateScriptAsset {
            folder,
            language,
            name,
        } => {
            scripting::handle_create_script_asset(engine, &folder, language, &name);
            Some((false, true))
        }
        EngineUiAction::CreateScriptDataAsset { folder, name } => {
            let res = ae_assets::file_ops::create_script_data_asset(&folder, &name);
            run_asset_file_op(engine, "Create .aedata", None, res);
            Some((false, true))
        }
        EngineUiAction::EvalScriptWatch {
            entity,
            attachment_id,
            expression,
        } => {
            scripting::handle_eval_script_watch(engine, entity, attachment_id, &expression);
            Some((true, true))
        }
        _ => None,
    }
}
