// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host scene/prefab OS dialog orchestration and partitioned world persistence polling.

use crate::session::EditorSession;

fn resolve_pending_world_path(
    pending: &mut Option<std::path::PathBuf>,
    active_scene_path: Option<&std::path::PathBuf>,
) -> std::path::PathBuf {
    pending
        .take()
        .or_else(|| active_scene_path.cloned())
        .unwrap_or_else(|| {
            std::path::PathBuf::from(ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL)
        })
}

/// Saves the live `EditorSession` world to `path` (defaulting to the active scene path or
/// `ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL`) and updates partition CRC tracking state.
///
/// # Errors
/// Returns an `std::io::Error` if partitioned world capture or disk writes fail.
pub(crate) fn save_session_world_to_path(
    engine: &mut EditorSession,
    explicit_path: Option<&std::path::Path>,
) -> std::io::Result<ae_scene::SavedWorldOutcome> {
    let target = explicit_path
        .map(std::path::Path::to_path_buf)
        .or_else(|| engine.editor.pending_save_path.take())
        .or_else(|| engine.editor.active_scene_path.clone())
        .unwrap_or_else(|| {
            std::path::PathBuf::from(ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL)
        });

    let saved = ae_scene::save_partitioned_world(
        &mut engine.core.world,
        &engine.render.asset_manager,
        &mut engine.core.active_world_guid,
        ae_scene::WorldSaveRequest {
            filepath: &target,
            is_2d: engine.render.dimension_mode.is_2d(),
            prev_saved_world_dir: engine.host_io.saved_world_dir.as_deref(),
            prev_cell_crcs: &engine.host_io.last_saved_cell_crcs,
        },
    )?;

    engine.host_io.saved_world_dir = Some(saved.saved_world_dir.clone());
    engine.host_io.last_saved_cell_crcs = saved.cell_crcs.clone();
    engine.editor.active_scene_path = Some(saved.manifest_path.clone());
    record_recent_scene(engine, &saved.manifest_path);
    engine.host_io.autosave.reset_timer();
    Ok(saved)
}

fn poll_pending_scene_save(engine: &mut EditorSession) {
    if !engine.editor.should_save_scene {
        return;
    }
    engine.editor.should_save_scene = false;
    let pending = engine.editor.pending_save_path.take();
    match save_session_world_to_path(engine, pending.as_deref()) {
        Ok(saved) => {
            engine.ui.set_status_message(
                format!("Scene saved to {}", saved.manifest_path.display()),
                irisui::prelude::Color::rgb(0.0, 0.898, 1.0),
            );
        }
        Err(e) => {
            engine
                .ui
                .set_status_message(format!("Save Error: {e}"), irisui::prelude::Color::RED);
        }
    }
}

fn poll_pending_scene_load(engine: &mut EditorSession) {
    if !engine.editor.should_load_scene {
        return;
    }
    engine.editor.should_load_scene = false;
    let path = resolve_pending_world_path(
        &mut engine.editor.pending_load_path,
        engine.editor.active_scene_path.as_ref(),
    );
    match ae_scene::begin_async_scene_load(&path, engine.render.dimension_mode.is_2d()) {
        Ok(rx) => {
            engine.editor.pending_load_path = Some(path);
            engine.editor.is_loading_assets = true;
            engine.host_io.scene_rx = Some(rx);
            engine.ui.set_status_message(
                "Loading world: parsing assets in background...",
                irisui::prelude::Color::rgb(0.0, 0.898, 1.0),
            );
        }
        Err(e) => {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                log::error!("{e}");
                let ui_msg = if engine.render.dimension_mode.is_2d() {
                    "Cannot load 3D world in 2D mode! Switch to 3D mode."
                } else {
                    "Cannot load 2D world in 3D mode! Switch to 2D mode."
                };
                engine
                    .ui
                    .set_status_message(ui_msg, irisui::prelude::Color::RED);
            } else {
                engine
                    .ui
                    .set_status_message(format!("Load Error: {e}"), irisui::prelude::Color::RED);
            }
            engine.editor.is_loading_assets = false;
        }
    }
}

/// Walks upward from `world_path` (at most 8 ancestor levels) to locate the nearest directory
/// containing an `aeon_project.json` manifest.
///
/// Returns `None` for standalone `.aeworld` archives outside any project workspace.
pub(crate) fn discover_project_root_for_world(
    world_path: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let resolved = std::fs::canonicalize(world_path).unwrap_or_else(|_| world_path.to_path_buf());
    let start = if resolved.is_file() || resolved.extension().is_some() {
        resolved.parent()?
    } else {
        resolved.as_path()
    };
    start
        .ancestors()
        .take(8)
        .find(|dir| dir.join("aeon_project.json").is_file())
        .map(std::path::Path::to_path_buf)
}

/// Switches the live editor working directory, disk VFS providers (`host_io`, `audio_manager`,
/// `sim`), script sync state, and asset browser cache to `project_root` when opening a world
/// belonging to a different project workspace.
///
/// Returns `true` when the active project root changed, or `false` if already active or switching failed.
fn activate_project_root_if_changed(
    engine: &mut EditorSession,
    project_root: &std::path::Path,
) -> bool {
    let target = std::fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(cwd_canon) = std::fs::canonicalize(cwd)
        && cwd_canon == target
    {
        return false;
    }
    if let Err(err) = std::env::set_current_dir(&target) {
        log::warn!(
            "Could not activate project root {:?} while loading world: {err}",
            target
        );
        return false;
    }
    let vfs: std::sync::Arc<dyn ae_world::VfsProvider> =
        std::sync::Arc::new(ae_world::DiskVfsProvider::new(&target));
    engine
        .sim
        .audio_manager
        .set_vfs_provider(Some(std::sync::Arc::clone(&vfs)));
    engine
        .sim
        .set_vfs_provider(Some(std::sync::Arc::clone(&vfs)));
    engine.host_io.active_vfs = Some(vfs);
    engine.sim.script_manager.invalidate_instance_sync();
    engine.ui.refresh_asset_browser(None);
    let modal = engine.ui.export_modal_mut();
    modal.project_root = target.clone();
    modal.scene_manifest = ae_export::ProjectSceneManifestState::default();
    modal.preset_autoloaded = false;
    modal.needs_env_refresh = true;
    sync_recent_scenes_for_project_root(engine, &target);
    log::info!("📂 Project root activated from world: {:?}", target);
    true
}

/// Reloads `Saved/recent_scenes.json` and appends registered `aeon_project.json::scenes[]`
/// entries so `File -> Open Recent Scene` is populated immediately for `project_root`.
pub(crate) fn sync_recent_scenes_for_project_root(
    engine: &mut EditorSession,
    project_root: &std::path::Path,
) {
    let manifest_entries: Vec<(String, String)> =
        std::fs::read(project_root.join("aeon_project.json"))
            .ok()
            .and_then(|bytes| ae_world::ProjectSceneManifest::from_json_bytes(&bytes).ok())
            .map(|m| m.scenes.into_iter().map(|s| (s.name, s.path)).collect())
            .unwrap_or_default();
    let borrowed: Vec<(&str, &str)> = manifest_entries
        .iter()
        .map(|(n, p)| (n.as_str(), p.as_str()))
        .collect();
    engine
        .editor
        .recent_scenes
        .load_for_project(project_root, &borrowed);
}

/// Records `scene_path` at the top of `File -> Open Recent Scene` and persists it under the
/// active project's `Saved/recent_scenes.json`.
pub(crate) fn record_recent_scene(engine: &mut EditorSession, scene_path: &std::path::Path) {
    engine.editor.recent_scenes.record_path(scene_path, None);
    if let Ok(cwd) = std::env::current_dir()
        && let Err(err) = engine.editor.recent_scenes.save_for_project(&cwd)
    {
        log::warn!("Could not persist Saved/recent_scenes.json: {err}");
    }
}

/// Clears all entries from `File -> Open Recent Scene` and updates `Saved/recent_scenes.json`.
pub(crate) fn handle_clear_recent_scenes(engine: &mut EditorSession) {
    engine.editor.recent_scenes.clear();
    if let Ok(cwd) = std::env::current_dir()
        && let Err(err) = engine.editor.recent_scenes.save_for_project(&cwd)
    {
        log::warn!("Could not clear Saved/recent_scenes.json: {err}");
    }
}

/// Applies decoded [`ae_assets::PendingSceneData`] onto `engine`, activating the owning project
/// root (when an ancestor `aeon_project.json` exists), clearing physics/selection/undo history,
/// and refreshing physics bodies, UI templates, and scripts.
pub(crate) fn apply_loaded_scene_to_session(
    engine: &mut EditorSession,
    scene_data: ae_assets::PendingSceneData,
    requested_path: Option<std::path::PathBuf>,
) {
    let canonical_requested = requested_path
        .as_deref()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .or(requested_path);
    if let Some(ref world_path) = canonical_requested
        && let Some(project_root) = discover_project_root_for_world(world_path)
    {
        let _ = activate_project_root_if_changed(engine, &project_root);
    }
    if let Some(ref mut pw) = engine.sim.physics_world {
        pw.clear();
    }
    engine.editor.select_single(None);
    engine.editor.current_edit_snapshots.clear();
    engine.editor.multi_start_positions.clear();
    engine.editor.multi_start_rotations.clear();
    engine.editor.multi_start_scales.clear();
    engine.editor.gizmo_dragging = false;
    engine.editor.undo_stack.clear();
    engine.editor.redo_stack.clear();
    engine.ui.clear_interaction_history();
    engine.ui.clear_retained_trees();
    engine.host_io.autosave.reset_timer();

    let applied = ae_scene::apply_loaded_scene_data(
        scene_data,
        &mut engine.core.world,
        &engine.render.render_state,
        &mut engine.render.asset_manager,
        engine.host_io.active_vfs.as_deref(),
    );
    engine.editor.active_scene_path = applied
        .saved_world_dir
        .as_ref()
        .map(|dir| dir.join("world.aeworld"))
        .or(canonical_requested);
    if let Some(scene_path) = engine.editor.active_scene_path.clone() {
        record_recent_scene(engine, &scene_path);
    }
    engine.host_io.saved_world_dir = applied.saved_world_dir;
    engine.core.active_world_guid = applied.world_guid;
    engine.host_io.last_saved_cell_crcs = applied.cell_crcs;
    let is_2d = engine.render.is_2d();
    engine.sim.streaming = if is_2d { None } else { applied.streaming };
    if is_2d {
        let _ = ae_app::animator_pipeline::sync_mesh_skin_2d_rest_poses(
            &mut engine.core.world,
            &engine.sim.animator_pipeline.assets,
        );
        ae_app::sync_world_transforms_and_physics(
            &mut engine.core.world,
            None,
            &engine.render.asset_manager,
            true,
            None,
        );
        engine
            .sim
            .physics_2d
            .sync_dirty_edit(&mut engine.core.world);
    } else {
        engine
            .sim
            .sync_world_transforms_3d(&mut engine.core.world, &mut engine.render);
    }
    engine.sim.physics_sync_dirty = false;
    engine.editor.is_loading_assets = false;
    engine.sim.prewarm_world_scripts(&engine.core.world);
    crate::actions::ui_designer::scan_workspace_templates_and_flows(engine);
    engine.ui.invalidate_all();
    engine.window.profiler.skip_next_pacing_sample();
}

fn poll_async_scene_load_result(engine: &mut EditorSession) {
    let Some(rx) = engine.host_io.scene_rx.as_ref() else {
        return;
    };
    let Ok(result) = rx.try_recv() else {
        return;
    };
    engine.host_io.scene_rx = None;
    let requested_path = engine.editor.pending_load_path.take();
    match result {
        Ok(scene_data) => {
            apply_loaded_scene_to_session(engine, scene_data, requested_path);
            engine.ui.set_status_message(
                "World loaded successfully!",
                irisui::prelude::Color::rgb(0.0, 0.898, 1.0),
            );
            log::info!("Async binary world load processed cleanly.");
        }
        Err(e) => {
            engine.editor.is_loading_assets = false;
            engine.ui.set_status_message(
                format!("Async world load failed: {e}"),
                irisui::prelude::Color::RED,
            );
        }
    }
}

/// Processes queued editor world save/load requests and polls async world loading completion.
pub fn process_pending_scene_io(engine: &mut EditorSession) {
    poll_pending_scene_save(engine);
    poll_pending_scene_load(engine);
    poll_async_scene_load_result(engine);
}

/// Opens an OS file dialog to instantiate an `.aeprefab` archive.
pub fn handle_open_load_prefab_dialog(engine: &mut EditorSession) {
    super::dialogs::spawn_file_dialog(&mut engine.host_io.import_receivers, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .add_filter("Aeon Prefab (*.aeprefab)", &["aeprefab"])
                .pick_file()
                .map(|path| ae_assets::AsyncImportResult::PickedPath {
                    path,
                    spawn_pos: [0.0, 0.0, 0.0],
                })
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Opens an OS file dialog to save the active `.aeworld` archive.
pub fn handle_open_save_scene_dialog(engine: &mut EditorSession) {
    super::dialogs::spawn_file_dialog(&mut engine.editor.scene_dialog_receivers, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .add_filter("Aeon Binary World (*.aeworld)", &["aeworld"])
                .set_file_name("world.aeworld")
                .save_file()
                .map(ae_editor::editor_state::SceneDialogAction::SaveTo)
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Opens an OS file dialog to load an `.aeworld` archive.
pub fn handle_open_load_scene_dialog(engine: &mut EditorSession) {
    super::dialogs::spawn_file_dialog(&mut engine.editor.scene_dialog_receivers, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .add_filter("Aeon Binary World (*.aeworld)", &["aeworld"])
                .pick_file()
                .map(ae_editor::editor_state::SceneDialogAction::LoadFrom)
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Queues a synchronous save trigger on editor state targeting `path`.
pub fn handle_save_scene_to_path(engine: &mut EditorSession, path: std::path::PathBuf) {
    log::info!("💾 Scene save request queued for path {:?}", path);
    engine.editor.pending_save_path = Some(path);
    engine.editor.should_save_scene = true;
}

/// Queues an asynchronous scene load request targeting `path`.
pub fn handle_load_scene_from_path(engine: &mut EditorSession, path: std::path::PathBuf) {
    log::info!("📂 Scene load request queued for path {:?}", path);
    engine.editor.pending_load_path = Some(path);
    engine.editor.should_load_scene = true;
    engine.editor.is_loading_assets = true;
}

/// Captures `entity` into an `.aeprefab` archive via [`ae_scene::Prefab`] and writes it to `path`.
pub fn handle_save_entity_as_prefab(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    path: std::path::PathBuf,
) {
    let prefab = ae_scene::Prefab::create_from_entity(&engine.core.world, entity);
    if let Err(e) = prefab.save_to_file(&path) {
        log::error!("Failed to save prefab to {:?}: {}", path, e);
        engine.ui.set_status_message(
            format!("Failed to save prefab: {}", e),
            irisui::prelude::Color::rgba(0.95, 0.35, 0.35, 1.0),
        );
    } else {
        log::info!("📦 Prefab successfully saved to {:?}", path);
        engine.ui.set_status_message(
            format!("Saved prefab to {}", path.display()),
            irisui::prelude::Color::rgba(0.25, 0.85, 0.45, 1.0),
        );
    }
}

/// Loads an `.aeprefab` archive from disk, instantiates it into `world`, and selects the root.
pub fn handle_instantiate_prefab(engine: &mut EditorSession, path: std::path::PathBuf) {
    match ae_scene::Prefab::load_from_file(&path) {
        Ok(prefab) => {
            let new_entity = prefab.instantiate(&mut engine.core.world, None);
            ae_scene::bind_subtree_assets(
                &mut engine.core.world,
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                None,
                new_entity,
            );
            engine.editor.select_single(Some(new_entity));
            log::info!("✨ Instantiated prefab from {:?}", path);
            let label = ae_scene::resolve_asset_display_name(&path, "Prefab");
            engine.ui.set_status_message(
                format!("Prefab '{label}' loaded successfully!"),
                irisui::prelude::Color::rgb(0.0, 0.898, 1.0),
            );
        }
        Err(e) => {
            log::error!("Failed to instantiate prefab from {:?}: {}", path, e);
            engine.ui.set_status_message(
                format!("Error loading prefab: {e}"),
                irisui::prelude::Color::RED,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_editor::editor_state::{EditorState, SceneDialogAction};
    use std::path::PathBuf;

    #[test]
    fn test_resolve_pending_world_path_priority_and_default_fallback() {
        let mut pending = Some(PathBuf::from("Worlds/Pending/world.aeworld"));
        let active = PathBuf::from("Worlds/Active/world.aeworld");

        assert_eq!(
            resolve_pending_world_path(&mut pending, Some(&active)),
            PathBuf::from("Worlds/Pending/world.aeworld")
        );
        assert!(pending.is_none());

        assert_eq!(
            resolve_pending_world_path(&mut pending, Some(&active)),
            active
        );

        assert_eq!(
            resolve_pending_world_path(&mut pending, None),
            PathBuf::from(ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL)
        );
    }

    #[test]
    fn test_poll_scene_dialogs_preserves_active_scene_path_until_io_completes() {
        let mut editor = EditorState {
            active_scene_path: Some(PathBuf::from("Worlds/Working/world.aeworld")),
            ..EditorState::default()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        editor.scene_dialog_receivers.push(rx);
        tx.send(SceneDialogAction::LoadFrom(PathBuf::from(
            "Worlds/UnloadedOrInvalid/world.aeworld",
        )))
        .expect("channel send must succeed");

        editor.poll_scene_dialogs();

        assert!(editor.should_load_scene);
        assert_eq!(
            editor.pending_load_path,
            Some(PathBuf::from("Worlds/UnloadedOrInvalid/world.aeworld"))
        );
        // Active scene path must remain unchanged until async load actually succeeds.
        assert_eq!(
            editor.active_scene_path,
            Some(PathBuf::from("Worlds/Working/world.aeworld"))
        );
    }

    #[test]
    fn test_discover_project_root_for_world_finds_manifest_and_rejects_standalone() {
        let base =
            std::env::temp_dir().join(format!("ae_discover_project_root_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let world_dir = base.join("GameProj/Worlds/MainWorld");
        std::fs::create_dir_all(&world_dir).expect("mkdir world");
        let world_file = world_dir.join("world.aeworld");
        std::fs::write(&world_file, b"AEWRLD").expect("write world");

        // Without aeon_project.json, discovery must return None.
        assert!(discover_project_root_for_world(&world_file).is_none());

        // With aeon_project.json at GameProj/, discovery resolves to canonical GameProj/.
        let proj_dir = base.join("GameProj");
        std::fs::write(proj_dir.join("aeon_project.json"), b"{}").expect("write manifest");
        let found = discover_project_root_for_world(&world_file).expect("project root found");
        let expected = std::fs::canonicalize(&proj_dir).expect("canon proj");
        assert_eq!(found, expected);

        let _ = std::fs::remove_dir_all(&base);
    }
}
