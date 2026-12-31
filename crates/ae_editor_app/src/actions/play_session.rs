// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor Play/Stop session lifecycle orchestration pairing `ae_editor::PlaySessionBackupMeta`
//! with `ae_scene::StagingAssetPins` (`PlaySessionAssetPin`) and `SceneRuntimeManager`.

use crate::session::EditorSession;
use ae_editor::editor_state::PlaySessionBackupMeta;
use ae_scene::SceneDespawnTarget;

/// Backs up Edit-mode entities, camera, metadata, and pins all referenced GPU assets before
/// entering Play mode, then initializes `sim.scene_manager` from the active world and VFS.
pub(crate) fn enter_play_mode(engine: &mut EditorSession) {
    let raw_cell_size = engine.render.spatial_grid_cell_size();
    let cell_size = if raw_cell_size.is_finite() && raw_cell_size > 0.0 {
        raw_cell_size
    } else {
        ae_scene::DEFAULT_WORLD_CELL_SIZE
    };
    let meta = PlaySessionBackupMeta {
        dimension_is_2d: engine.render.is_2d(),
        active_world_guid: engine.core.active_world_guid,
        active_scene_path: engine.editor.active_scene_path.clone(),
        saved_world_dir: engine.host_io.saved_world_dir.clone(),
        cell_size,
        environment: engine.render.active_environment.clone(),
    };
    ae_editor::actions::begin_play_session(
        &mut engine.editor,
        &engine.core.world,
        &engine.render.camera,
        meta,
    );
    engine
        .play_session_pins
        .release_all(&mut engine.render.asset_manager);
    let _ = engine
        .play_session_pins
        .pin_world_entities(&engine.core.world, &mut engine.render.asset_manager);

    let world_path = engine
        .editor
        .active_scene_path
        .as_ref()
        .map(|p| {
            std::env::current_dir()
                .ok()
                .and_then(|cwd| p.strip_prefix(cwd).ok().map(std::path::Path::to_path_buf))
                .unwrap_or_else(|| p.clone())
                .to_string_lossy()
                .replace('\\', "/")
        })
        .unwrap_or_default();
    let is_partitioned = engine.host_io.saved_world_dir.is_some();
    engine.sim.init_scene_manager_from_vfs(
        &engine.core.world,
        &engine.render,
        &world_path,
        engine.core.active_world_guid,
        cell_size,
        is_partitioned,
    );
}

/// Tears down all temporary Play-mode entities (including `PersistAcrossScenes`), restores the
/// Edit-mode world, camera, dimension mode, world GUID, and paths, resets `SceneRuntimeManager`,
/// and finally releases `PlaySessionAssetPin` pins (net refcount delta `0`).
pub(crate) fn exit_play_mode(engine: &mut EditorSession) {
    engine
        .runtime_ui_pass
        .clear_external_surfaces(&engine.render.render_state.device);
    engine
        .runtime_ui_pass
        .clear_world_dirty_flags(&mut engine.core.world);
    engine.runtime_ui_pass.reset_for_mode_transition();

    // Guard against premature eviction of Edit-mode assets while tearing down Play entities
    // before `restore_scene` + `retain_world_entities` runs.
    engine.render.asset_manager.begin_preload_guard();
    let _ = ae_scene::despawn_scene_entities(
        &mut engine.core.world,
        &mut engine.render.asset_manager,
        SceneDespawnTarget::All,
    );
    if let Some(meta) = ae_editor::actions::end_play_session(
        &mut engine.editor,
        &mut engine.core.world,
        &mut engine.render.camera,
    ) {
        engine.core.active_world_guid = meta.active_world_guid;
        engine.host_io.saved_world_dir = meta.saved_world_dir;
        if engine.render.is_2d() != meta.dimension_is_2d {
            let _ = engine
                .render
                .set_dimension_mode(meta.dimension_is_2d, meta.cell_size);
        }
        engine.render.apply_scene_environment(&meta.environment);
        if engine.sim.streaming.is_none()
            && !meta.dimension_is_2d
            && let Some(ref world_dir) = engine.host_io.saved_world_dir
        {
            let cells: std::collections::HashSet<ae_world::SpatialCellCoord> = engine
                .host_io
                .last_saved_cell_crcs
                .keys()
                .copied()
                .collect();
            if !cells.is_empty() {
                engine.sim.streaming = Some(ae_scene::RuntimeStreamingManager::from_world_dir(
                    world_dir,
                    meta.cell_size,
                    2,
                    3,
                    cells.clone(),
                    cells,
                    &engine.core.world,
                ));
            }
        }
    }
    // Re-retain GPU handles deserialized by `restore_scene` BEFORE releasing Play-session pins,
    // keeping Edit-scene asset refcounts strictly balanced (net delta `0`).
    ae_scene::retain_world_entities(&engine.core.world, &mut engine.render.asset_manager);
    if engine.render.is_2d() {
        let _ = ae_app::animator_pipeline::sync_mesh_skin_2d_rest_poses(
            &mut engine.core.world,
            &engine.sim.animator_pipeline.assets,
        );
        engine
            .sim
            .physics_2d
            .sync_dirty_edit(&mut engine.core.world);
    }
    engine
        .sim
        .scene_manager
        .reset(&mut engine.render.asset_manager);
    engine
        .play_session_pins
        .release_all(&mut engine.render.asset_manager);
    let _ = engine.render.asset_manager.end_preload_guard();
    engine.scripting.script_cursor_lock_override = None;
}

/// Mounts runtime UI alpha hit masks, VFS UI bundle, atlas textures, subtitles, and
/// accessibility config onto `engine.runtime_ui_pass`.
///
/// Shared by both Play-mode entry and post-transition scene refreshes (zero duplication).
pub(crate) fn load_play_ui_vfs_bundle(engine: &mut EditorSession) {
    let Some(vfs) = engine.sim.active_vfs().map(std::sync::Arc::clone) else {
        return;
    };
    let report =
        ae_app::load_hit_masks_from_vfs(vfs.as_ref(), engine.runtime_ui_pass.alpha_masks_mut());
    if report.loaded > 0 || report.failed > 0 {
        log::info!(
            "Loaded {} Play UI alpha hit mask(s) from VFS ({} failed)",
            report.loaded,
            report.failed
        );
    }
    let ui_report = ae_app::load_runtime_ui_vfs_bundle(
        vfs.as_ref(),
        &mut engine.core.world,
        &mut engine.sim.ui_runtime,
    );
    ae_app::register_vfs_atlas_on_pass(
        &ui_report,
        &mut engine.runtime_ui_pass,
        Some((
            &engine.render.render_state.device,
            &engine.render.render_state.queue,
        )),
    );
    let _ = ae_app::load_vfs_subtitles_into_audio(&ui_report, &mut engine.sim.audio_manager);
    engine.window.pending_load_custom_cursors = true;
    if let Some(cfg) = engine
        .sim
        .ui_runtime
        .assets_meta
        .accessibility_config
        .as_ref()
    {
        engine.ui_a11y.apply_config(cfg);
        engine.core.resources.insert(cfg.settings);
    }
}

/// Synchronizes editor selection, UI VFS atlas/surfaces, dimension flag, and panel invalidation
/// immediately after a Play-mode runtime scene transition activates or unloads a scene.
pub(crate) fn sync_session_after_scene_transition(engine: &mut EditorSession) {
    engine.editor.is_2d = engine.render.is_2d();
    engine.scripting.script_cursor_lock_override = None;
    engine.editor.selected_entities.clear();
    engine.editor.selected_entities_set.clear();
    engine.editor.selection_anchor = None;
    engine
        .runtime_ui_pass
        .clear_external_surfaces(&engine.render.render_state.device);
    load_play_ui_vfs_bundle(engine);
    engine.ui.invalidate_all();
}
