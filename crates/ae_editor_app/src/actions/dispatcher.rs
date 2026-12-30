// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI-action dispatcher wiring [`EngineUiAction`] onto [`ae_scene`], [`ae_editor`],
//! [`ae_camera`], [`ae_assets`], and OS dialog handlers.

use super::{animator, dialogs, physics_2d, scripting, spawning, ui_designer};
use crate::session::EditorSession;
use ae_core::modules::EngineMode;
use ae_editor_ui::ui::{EngineUiAction, PanelId};
use ae_scene::components as scene_comp;

fn push_property_undo<F>(
    editor: &mut ae_editor::editor_state::EditorState,
    ent: ae_ecs::Entity,
    changed: bool,
    build_prop: F,
) where
    F: FnOnce() -> ae_editor::undo_redo::Property,
{
    if changed {
        ae_editor::history::push_undo(
            editor,
            ae_editor::undo_redo::Command::Modify(ent, build_prop()),
        );
        editor.redo_stack.clear();
    }
}

/// Transitions [`EditorSession`] cleanly between `Edit` and `Play` modes, resetting UI
/// interaction history and managing Play-session snapshots.
pub(crate) fn change_mode(engine: &mut EditorSession, mode: EngineMode) {
    if engine.window.mode == mode {
        return;
    }
    engine.ui.clear_interaction_history();
    if mode == EngineMode::Play {
        ae_editor::actions::begin_play_session(
            &mut engine.editor,
            &engine.core.world,
            &engine.render.camera,
        );
        let vp = engine.render.render_state.last_viewport_rect;
        engine.sim.ui_runtime.quality_tier = ae_ui::ui_quality_tier_from_render_flags(
            engine.render.render_state.graphics_settings.msaa_samples,
            engine.render.render_state.graphics_settings.shadow_enabled,
            engine.render.render_state.graphics_settings.bloom_enabled,
        );
        engine.sim.ui_runtime.sync_viewport_and_dpi(
            ae_plugin_api::UiRect::new(vp.min_x, vp.min_y, vp.max_x, vp.max_y),
            engine.ui.scale_factor(),
        );
        engine
            .runtime_ui_pass
            .player_router_mut()
            .bind_keyboard_mouse(ae_ui::flow::LocalPlayerId(0));
        if let Some(vfs) = engine
            .sim
            .streaming
            .as_ref()
            .map(|s| std::sync::Arc::clone(s.vfs()))
        {
            let report = ae_app::load_hit_masks_from_vfs(
                vfs.as_ref(),
                engine.runtime_ui_pass.alpha_masks_mut(),
            );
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
            let _ =
                ae_app::load_vfs_subtitles_into_audio(&ui_report, &mut engine.sim.audio_manager);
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
        engine.ui.prepare_for_play_mode();
    } else if engine.window.mode == EngineMode::Play && mode == EngineMode::Edit {
        engine
            .runtime_ui_pass
            .clear_external_surfaces(&engine.render.render_state.device);
        engine
            .runtime_ui_pass
            .clear_world_dirty_flags(&mut engine.core.world);
        engine.runtime_ui_pass.reset_for_mode_transition();
        ae_editor::actions::end_play_session(
            &mut engine.editor,
            &mut engine.core.world,
            &mut engine.render.camera,
        );
    }
    engine.window.mode = mode;
    engine.window.previous_mode = mode;
    engine.scripting.reset_for_mode_transition();
    engine
        .sim
        .reset_for_mode_transition(&mut engine.core.world, &engine.render.asset_manager);
    log::info!("🎮 Engine mode changed to {:?}", mode);
}

/// Fills empty `selected_worlds` from the currently open partitioned world directory or scene path.
pub(crate) fn resolve_export_worlds(
    engine: &EditorSession,
    mut selected_worlds: Vec<std::path::PathBuf>,
) -> Vec<std::path::PathBuf> {
    if selected_worlds.is_empty() {
        if let Some(ref world_dir) = engine.host_io.saved_world_dir {
            let manifest = world_dir.join("world.aeworld");
            if manifest.is_file() {
                selected_worlds.push(manifest);
            }
        } else if let Some(ref scene_path) = engine.editor.active_scene_path
            && scene_path.is_file()
        {
            selected_worlds.push(scene_path.clone());
        }
    }
    selected_worlds
}

fn resume_paused_game(engine: &mut EditorSession) {
    engine.sim.set_editor_paused(false);
    if !engine.sim.state_manager.is_paused() {
        return;
    }
    engine.sim.state_manager.pop();
    let mut pop_cmd = ae_ecs::EntityCommandBuffer::new();
    engine.sim.state_manager.update(
        &mut engine.core.world,
        &mut engine.core.event_bus,
        &mut pop_cmd,
        0.0,
    );
    pop_cmd.apply(&mut engine.core.world);
    if engine.scripting.effective_cursor_lock(
        &engine.sim,
        &engine.core.world,
        engine.render.dimension_mode.is_2d(),
    ) {
        engine.set_cursor_grab(true);
    }
    engine.core.input.clear_mouse_delta();
}

/// Executes a batch of [`EngineUiAction`] commands against `engine`.
///
/// Returns `true` when at least one dispatched action modified ECS entities,
/// transforms, physics modules, or scene topology requiring Rapier resync.
pub fn process_ui_actions(engine: &mut EditorSession, actions: Vec<EngineUiAction>) -> bool {
    let mut physics_dirty = false;
    let mut full_ui_invalidate = false;
    for action in actions {
        let (p_dirty, ui_dirty) = dispatch_single_action(engine, action);
        physics_dirty |= p_dirty;
        full_ui_invalidate |= ui_dirty;
    }

    if full_ui_invalidate {
        engine.ui.invalidate_all();
    }
    if physics_dirty || full_ui_invalidate {
        engine.window.window.request_redraw();
    }
    physics_dirty
}

/// Dispatches a single [`EngineUiAction`] and returns `(physics_dirty, full_ui_invalidate)`.
fn dispatch_single_action(engine: &mut EditorSession, action: EngineUiAction) -> (bool, bool) {
    match action {
        // --- ENGINE MODE, EDITOR LAYOUT & HOST ACTIONS ---
        EngineUiAction::ChangeMode(mode) => {
            change_mode(engine, mode);
            (true, true)
        }
        EngineUiAction::Export(export_act) => {
            crate::actions::export::dispatch_export_action(engine, export_act);
            (false, false)
        }
        EngineUiAction::ResumeGame => {
            resume_paused_game(engine);
            (true, true)
        }
        EngineUiAction::SetPlayPaused(paused) => {
            engine.sim.set_editor_paused(paused);
            engine.scripting.invalidate_inspector_cache();
            if paused {
                engine.set_cursor_grab(false);
            } else {
                engine.core.input.clear_mouse_delta();
            }
            (false, true)
        }
        EngineUiAction::StepPlayFrame => {
            let stepped = engine.step_editor_single_play_frame();
            if stepped {
                engine.scripting.invalidate_inspector_cache();
            }
            (stepped, stepped)
        }
        EngineUiAction::OpenScriptAtLine { path, line } => {
            if let Err(err) = engine.scripting.open_source_at_line(&path, line) {
                log::warn!("{err}");
                engine
                    .ui
                    .set_status_message(err, irisui::prelude::Color::RED);
            }
            (false, false)
        }
        EngineUiAction::Undo => {
            ae_editor::history::undo(&mut engine.editor, &mut engine.core.world);
            engine.scripting.invalidate_inspector_cache();
            (true, true)
        }
        EngineUiAction::Redo => {
            ae_editor::history::redo(&mut engine.editor, &mut engine.core.world);
            engine.scripting.invalidate_inspector_cache();
            (true, true)
        }
        EngineUiAction::UndoBatch(batch) => {
            ae_editor::actions::undo_batch(&mut engine.editor, &mut engine.core.world, batch);
            engine.scripting.invalidate_inspector_cache();
            (true, true)
        }
        EngineUiAction::ToggleModule(module) => {
            let enabled = !engine.core.event_bus.is_module_enabled(module);
            engine.core.event_bus.set_module_enabled(module, enabled);
            log::info!("Module {:?} toggled to {}", module, enabled);
            (true, true)
        }
        EngineUiAction::OpenPanel(panel) => {
            engine.ui.open_or_focus_panel(panel);
            (false, true)
        }
        EngineUiAction::TogglePanel(panel) => {
            engine.ui.toggle_panel(panel);
            (false, true)
        }
        EngineUiAction::ResetLayout => {
            engine.ui.reset_dock_layout();
            (false, true)
        }
        EngineUiAction::OpenPreferences => {
            engine.ui.open_or_focus_panel(PanelId::Preferences);
            (false, true)
        }
        EngineUiAction::OpenPreferencesTab(tab) => {
            engine.ui.open_preferences_tab(tab);
            (false, true)
        }
        EngineUiAction::OpenExternalUrl(url) => {
            let _ = irisui::core::platform::open_url(url);
            (false, false)
        }
        EngineUiAction::SetUiScale(scale) => {
            engine.ui.set_ui_scale(scale);
            let size = engine.render.render_state.size;
            engine.ui.on_window_resized(size.width, size.height);
            (false, true)
        }
        EngineUiAction::SetThemePreset(preset) => {
            engine.ui.apply_theme_preset(preset);
            (false, true)
        }
        EngineUiAction::SetWireframe(enabled) => {
            engine.editor.wireframe_enabled = enabled;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::Stats);
            (false, false)
        }
        EngineUiAction::SetPbrDebugView(debug_view) => {
            engine.editor.wireframe_enabled = false;
            engine.render.render_state.graphics_settings.pbr.debug_view = debug_view;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::Stats);
            (false, false)
        }
        EngineUiAction::SetShowAllColliders(enabled) => {
            engine.editor.show_all_colliders = enabled;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::Stats);
            (false, false)
        }
        EngineUiAction::SetGridEnabled(enabled) => {
            engine.editor.grid_enabled = enabled;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::Stats);
            (false, false)
        }
        EngineUiAction::SetGizmoMode(mode) => {
            engine.editor.gizmo_mode = mode;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        EngineUiAction::ToggleGizmoSpace => {
            engine.editor.gizmo_space = engine.editor.gizmo_space.toggle();
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        EngineUiAction::PickAndAssignEntityTexture(ent) => {
            if let Some(path) = dialogs::pick_texture_file_sync() {
                scene_comp::assign_texture_path(
                    &mut engine.core.world,
                    &engine.render.render_state,
                    &mut engine.render.asset_manager,
                    ent,
                    &path,
                );
                return (false, true);
            }
            (false, false)
        }
        EngineUiAction::PickAndSetSubmeshTextureSlot(model_id, idx, slot) => {
            if let Some(path) = dialogs::pick_texture_file_sync() {
                scene_comp::set_model_submesh_texture_slot(
                    &engine.render.render_state,
                    &mut engine.render.asset_manager,
                    model_id,
                    idx,
                    slot,
                    Some(&path),
                );
                return (false, true);
            }
            (false, false)
        }
        EngineUiAction::ClearSubmeshTextureSlot(model_id, idx, slot) => {
            scene_comp::set_model_submesh_texture_slot(
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                model_id,
                idx,
                slot,
                None,
            );
            (false, true)
        }
        EngineUiAction::PickAndSetPbrMaterialTexture(ent, slot) => {
            if let Some(path) = dialogs::pick_texture_file_sync() {
                scene_comp::set_entity_pbr_material_texture_slot(
                    &mut engine.core.world,
                    &engine.render.render_state,
                    &mut engine.render.asset_manager,
                    ent,
                    slot,
                    Some(&path),
                );
                return (true, true);
            }
            (false, false)
        }
        EngineUiAction::ClearPbrMaterialTexture(ent, slot) => {
            scene_comp::set_entity_pbr_material_texture_slot(
                &mut engine.core.world,
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                ent,
                slot,
                None,
            );
            (true, true)
        }
        EngineUiAction::GarbageCollect => {
            let (removed_models, removed_textures) = ae_scene::garbage_collect_unused_assets(
                &engine.core.world,
                &mut engine.render.asset_manager,
            );
            let removed_shaders = ae_scene::garbage_collect_unused_shaders(
                &engine.core.world,
                &mut engine.render.asset_manager,
            );
            log::info!(
                "Asset GC swept {removed_models} unused model(s), {removed_textures} texture(s), and {removed_shaders} shader(s)."
            );
            engine.ui.set_status_message(
                if removed_models == 0 && removed_textures == 0 && removed_shaders == 0 {
                    "No unused VRAM assets found".to_string()
                } else {
                    format!(
                        "Cleaned {removed_models} model(s), {removed_textures} texture(s), {removed_shaders} shader(s)"
                    )
                },
                irisui::prelude::Color::rgb(0.35, 0.85, 0.65),
            );
            (false, true)
        }

        // --- ENTITY LIFECYCLE & SPAWNING ACTIONS ---
        EngineUiAction::SpawnModel(mid) => {
            spawning::handle_spawn_model_at(engine, mid, [0.0, 0.0, 0.0]);
            (true, true)
        }
        EngineUiAction::SpawnModelAt(mid, pos) => {
            spawning::handle_spawn_model_at(engine, mid, pos);
            (true, true)
        }
        EngineUiAction::SpawnModelPathAt(path, pos) => {
            if let Err(err) = spawning::handle_spawn_model_path_at(engine, &path, pos) {
                engine.ui.set_status_message(
                    format!("Failed to load 3D model: {err}"),
                    irisui::prelude::Color::RED,
                );
                return (false, false);
            }
            (true, true)
        }
        EngineUiAction::SpawnSprite(tid) => {
            spawning::handle_spawn_sprite_at(engine, tid, [0.0, 0.0, 0.0]);
            (true, true)
        }
        EngineUiAction::SpawnSpriteAt(tid, pos) => {
            spawning::handle_spawn_sprite_at(engine, tid, pos);
            (true, true)
        }
        EngineUiAction::SpawnSpritePathAt(path, pos) => {
            spawning::handle_spawn_sprite_path_at(engine, &path, pos);
            (true, true)
        }
        EngineUiAction::SpawnShape(shape) => {
            spawning::handle_spawn_shape(engine, shape);
            (true, true)
        }
        EngineUiAction::SpawnDefaultSprite => {
            spawning::handle_spawn_default_sprite(engine);
            (true, true)
        }
        EngineUiAction::SpawnPlayerSprite => {
            spawning::handle_spawn_player_sprite(engine);
            (true, true)
        }
        EngineUiAction::SpawnEmpty2D => {
            spawning::handle_spawn_empty_2d(engine);
            (true, true)
        }
        EngineUiAction::SpawnUiElement(ui_type) => {
            spawning::handle_spawn_ui_element(engine, ui_type);
            (false, true)
        }
        EngineUiAction::SelectEntity(ent_opt) => {
            if ent_opt.is_some() {
                engine.scripting.close_script_data_inspector();
            }
            engine.scripting.invalidate_inspector_cache();
            engine.editor.select_single(ent_opt);
            engine.ui.refresh_selection_panels();
            (false, false)
        }
        EngineUiAction::ToggleSelectEntity(ent) => {
            engine.scripting.close_script_data_inspector();
            engine.scripting.invalidate_inspector_cache();
            engine.editor.toggle_select(ent);
            engine.ui.refresh_selection_panels();
            (false, false)
        }
        EngineUiAction::SelectEntityRange { ordered, target } => {
            engine.scripting.close_script_data_inspector();
            engine.scripting.invalidate_inspector_cache();
            engine.editor.select_range(&ordered, target);
            engine.ui.refresh_selection_panels();
            (false, false)
        }
        EngineUiAction::DeleteSelected => {
            ae_editor::actions::delete_selected(&mut engine.core.world, &mut engine.editor);
            (true, true)
        }
        EngineUiAction::StressTest(count) => {
            spawning::handle_stress_test(engine, count);
            (true, true)
        }
        EngineUiAction::AaaOpenWorldTest => {
            log::warn!("Ignored unimplemented EngineUiAction::AaaOpenWorldTest");
            engine.ui.set_status_message(
                "Open world preset is not wired in this build",
                irisui::prelude::Color::rgb(220.0 / 255.0, 140.0 / 255.0, 60.0 / 255.0),
            );
            (false, false)
        }
        EngineUiAction::Explode => {
            log::warn!("Ignored unimplemented EngineUiAction::Explode");
            engine.ui.set_status_message(
                "Explode action is not implemented",
                irisui::prelude::Color::rgb(220.0 / 255.0, 140.0 / 255.0, 60.0 / 255.0),
            );
            (false, false)
        }

        // --- PARENTING & HIERARCHY ACTIONS ---
        EngineUiAction::ParentEntity(child, parent) => {
            let old_parent = engine
                .core
                .world
                .get_copied::<ae_plugin_api::Parent>(child)
                .ok()
                .map(|p| p.0);
            let _ = ae_transform::parent_entity_keep_world_transform(
                &mut engine.core.world,
                child,
                parent,
            );
            if old_parent != Some(parent) {
                ae_editor::history::push_undo(
                    &mut engine.editor,
                    ae_editor::undo_redo::Command::Modify(
                        child,
                        ae_editor::undo_redo::Property::Parent(old_parent, Some(parent)),
                    ),
                );
                engine.editor.redo_stack.clear();
            }
            (true, true)
        }
        EngineUiAction::UnparentEntity(child) => {
            let old_parent = engine
                .core
                .world
                .get_copied::<ae_plugin_api::Parent>(child)
                .ok()
                .map(|p| p.0);
            let _ =
                ae_transform::unparent_entity_keep_world_transform(&mut engine.core.world, child);
            if old_parent.is_some() {
                ae_editor::history::push_undo(
                    &mut engine.editor,
                    ae_editor::undo_redo::Command::Modify(
                        child,
                        ae_editor::undo_redo::Property::Parent(old_parent, None),
                    ),
                );
                engine.editor.redo_stack.clear();
            }
            (true, true)
        }
        EngineUiAction::ToggleVisibility(ent) => {
            let old_hidden = engine.core.world.has::<ae_plugin_api::Hidden>(ent);
            scene_comp::toggle_visibility(&mut engine.core.world, ent);
            ae_editor::history::push_undo(
                &mut engine.editor,
                ae_editor::undo_redo::Command::Modify(
                    ent,
                    ae_editor::undo_redo::Property::Hidden(old_hidden, !old_hidden),
                ),
            );
            engine.editor.redo_stack.clear();
            (false, true)
        }

        // --- COMPONENT & MATERIAL MUTATION ACTIONS ---
        EngineUiAction::AssignTextureToEntity(ent, path) => {
            scene_comp::assign_texture_path(
                &mut engine.core.world,
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                ent,
                &path,
            );
            (false, true)
        }
        EngineUiAction::RemoveTextureFromEntity(ent) => {
            scene_comp::remove_texture(&mut engine.core.world, ent);
            (false, true)
        }
        EngineUiAction::SetModelSubmeshAlphaMode(model_h, idx, mode) => {
            scene_comp::set_model_submesh_alpha_mode(
                &mut engine.render.asset_manager,
                model_h,
                idx,
                mode,
            );
            (false, true)
        }
        EngineUiAction::SetModelSubmeshParameters(model_h, idx, params) => {
            scene_comp::set_model_submesh_parameters(
                &mut engine.render.asset_manager,
                model_h,
                idx,
                params,
            );
            (false, true)
        }
        EngineUiAction::SetModelSubmeshTexture(model_h, idx, path) => {
            scene_comp::set_model_submesh_texture_path(
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                model_h,
                idx,
                &path,
            );
            (false, true)
        }
        EngineUiAction::AddComponent(ent, type_name) => {
            super::io_dispatch::mutate_component_presence_with_undo(engine, ent, type_name, true)
        }
        EngineUiAction::RemoveComponent(ent, type_name) => {
            super::io_dispatch::mutate_component_presence_with_undo(engine, ent, type_name, false)
        }
        EngineUiAction::ModifyComponent(ent, type_name, data) => {
            scene_comp::modify_component(&mut engine.core.world, ent, type_name, &data);
            engine.scripting.invalidate_inspector_cache();
            (true, true)
        }
        EngineUiAction::CommitComponentModify(ent, type_name, old_data, new_data) => {
            scene_comp::modify_component(&mut engine.core.world, ent, type_name, &new_data);
            engine.scripting.invalidate_inspector_cache();
            push_property_undo(&mut engine.editor, ent, old_data != new_data, || {
                ae_editor::undo_redo::Property::Component {
                    type_name: type_name.to_string(),
                    old_data,
                    new_data,
                }
            });
            (true, true)
        }
        EngineUiAction::CommitComponentModifyBatch(entries) => {
            for (ent, type_name, _, new_data) in &entries {
                scene_comp::modify_component(&mut engine.core.world, *ent, type_name, new_data);
            }
            engine.scripting.invalidate_inspector_cache();
            ae_editor::actions::record_component_modify_batch(&mut engine.editor, entries);
            (true, true)
        }
        EngineUiAction::ModifyLodThresholds(ent, t1, t2) => {
            scene_comp::modify_lod_thresholds(&mut engine.core.world, ent, t1, t2);
            (false, true)
        }
        EngineUiAction::ModifyLodModel(ent, slot, handle_opt) => {
            scene_comp::modify_lod_model(&mut engine.core.world, ent, slot, handle_opt);
            (false, true)
        }
        EngineUiAction::SpawnPhase1TestSandbox => {
            spawning::handle_spawn_phase1_test_sandbox(engine);
            (true, true)
        }

        // --- CAMERA & SETTINGS ACTIONS ---
        EngineUiAction::SetCameraMode(mode) => {
            engine.render.camera.mode = mode;
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        EngineUiAction::ToggleCameraProjection => {
            engine.render.camera.toggle_projection();
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        EngineUiAction::SetCameraTransform {
            pitch,
            yaw,
            position,
            mode,
        } => {
            engine.render.camera.set_pose(pitch, yaw, position, mode);
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        EngineUiAction::UpdateGraphicsSettings(settings) => {
            engine.sim.ui_runtime.quality_tier = ae_ui::ui_quality_tier_from_render_flags(
                settings.msaa_samples,
                settings.shadow_enabled,
                settings.bloom_enabled,
            );
            engine.render.render_state.graphics_settings = settings;
            (false, true)
        }
        EngineUiAction::UpdateSnapSettings(snap) => {
            engine.editor.snapping = snap;
            (false, true)
        }
        EngineUiAction::UpdateEditorConfig(cfg) => {
            engine.editor.config = cfg;
            engine
                .core
                .time
                .set_fixed_hz(engine.editor.config.physics_hz);
            (false, true)
        }
        EngineUiAction::SetLiveEditorUpdates(val) => {
            engine.editor.enable_live_editor_updates = val;
            let (msg, color) = if val {
                (
                    "Live Editor Updates (Hot Reload) Enabled",
                    irisui::prelude::Color::rgb(70.0 / 255.0, 190.0 / 255.0, 120.0 / 255.0),
                )
            } else {
                (
                    "Live Editor Updates (Hot Reload) Disabled",
                    irisui::prelude::Color::rgb(220.0 / 255.0, 140.0 / 255.0, 60.0 / 255.0),
                )
            };
            engine.ui.set_status_message(msg, color);
            (false, true)
        }

        EngineUiAction::OpenModelDialog
        | EngineUiAction::ImportDroppedFiles { .. }
        | EngineUiAction::OpenLoadPrefabDialog
        | EngineUiAction::OpenSaveSceneDialog
        | EngineUiAction::SaveScene
        | EngineUiAction::OpenLoadSceneDialog
        | EngineUiAction::LoadScene
        | EngineUiAction::SaveSceneToPath(_)
        | EngineUiAction::LoadSceneFromPath(_)
        | EngineUiAction::SaveEntityAsPrefab(_, _)
        | EngineUiAction::InstantiatePrefab(_)
        | EngineUiAction::Exit
        | EngineUiAction::DeleteAssetOrFolder(_)
        | EngineUiAction::CreateSubfolder { .. }
        | EngineUiAction::RenameAssetOrFolder { .. }
        | EngineUiAction::CreateScriptAsset { .. }
        | EngineUiAction::CreateScriptDataAsset { .. }
        | EngineUiAction::EvalScriptWatch { .. } => {
            super::io_dispatch::try_dispatch_io_action(engine, action).unwrap_or((false, false))
        }
        // --- SUBSYSTEM ACTIONS ---
        EngineUiAction::ScriptInspector(script_action) => {
            scripting::handle_script_inspector_action(engine, script_action)
        }
        EngineUiAction::Animator(animator_action) => {
            animator::handle_animator_action(engine, animator_action)
        }
        EngineUiAction::Physics2D(physics_action) => {
            physics_2d::handle_physics_2d_action(engine, physics_action)
        }
        EngineUiAction::UiDesigner(designer_action) => {
            ui_designer::handle_ui_designer_action(engine, designer_action)
        }
        EngineUiAction::Line(line_action) => {
            super::line_renderer::handle_line_action(engine, line_action)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_editor::editor_state::EditorState;
    use ae_editor::undo_redo::{Command, Property};
    use ae_plugin_api::Position;

    #[test]
    fn test_push_property_undo_clears_redo_stack_only_on_actual_change() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((Position::default(),));
        let mut editor = EditorState::default();

        let p0 = Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let p1 = Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        };
        editor
            .redo_stack
            .push(Command::Modify(ent, Property::Position(p0, p1)));

        // Negative case: unchanged edit must preserve redo history and avoid pushing undo.
        push_property_undo(&mut editor, ent, false, || Property::Position(p0, p0));
        assert!(editor.undo_stack.is_empty());
        assert_eq!(editor.redo_stack.len(), 1);

        // Positive case: changed edit records undo and invalidates stale redo history.
        push_property_undo(&mut editor, ent, true, || Property::Position(p0, p1));
        assert_eq!(editor.undo_stack.len(), 1);
        assert!(editor.redo_stack.is_empty());
    }
}
