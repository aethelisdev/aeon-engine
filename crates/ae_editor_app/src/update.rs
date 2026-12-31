// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame editor update loop delegating Play simulation to [`ae_app::SimulationHost`]
//! and handling Edit-mode shortcuts, texture hot reload, autosave, and project export polling.

use crate::session::EditorSession;
use ae_app::{PauseTransition, PlayFrameParams};
use ae_core::modules::EngineMode;
use ae_input::KeyCode;

impl EditorSession {
    /// Core per-frame update: advances time, polls async imports, checks hot-reloaded textures,
    /// runs keyboard shortcuts, steps fixed/variable simulation, and polls background exports.
    pub fn update(&mut self) {
        if self.render.render_state.size.width == 0 || self.render.render_state.size.height == 0 {
            return;
        }
        self.window.profiler.end_frame();
        self.window.profiler.begin_frame();
        self.core.time.tick();
        crate::actions::asset_import::poll_async_imports(self);
        crate::actions::scripting::poll_script_dialogs(self);

        self.poll_texture_hot_reload();
        let was_compiling = self.scripting.is_compiling;
        if let Some(msg) = self.scripting.poll_hot_reload(
            &mut self.sim,
            &self.core.world,
            self.core.time.frame_count,
        ) {
            self.ui
                .set_status_message(msg, irisui::prelude::Color::rgb(0.0, 0.898, 1.0));
        }
        if self.scripting.is_compiling != was_compiling {
            self.ui.invalidate_all();
        }

        let world_ref = &self.core.world;
        self.editor
            .selected_entities
            .retain(|e| world_ref.contains(*e));

        self.process_editor_shortcuts();
        self.sync_viewport_cursor(false);

        let is_play = self.window.mode == EngineMode::Play;
        let fixed_timings = self
            .sim
            .step_fixed_physics(&mut self.core, &mut self.render, is_play);
        let mut physics_ms = fixed_timings.physics_ms;
        if !is_play {
            let sync_t0 = std::time::Instant::now();
            self.sim
                .sync_dirty_physics(&mut self.core.world, &mut self.render);
            physics_ms += sync_t0.elapsed().as_secs_f32() * 1000.0;
        }
        self.window.profiler.record_physics_time_ms(physics_ms);

        self.window.profiler.begin_ecs();
        if is_play {
            let a11y_settings = self
                .core
                .resources
                .get::<ae_ui::core::UiAccessibilitySettings>()
                .copied()
                .unwrap_or(ae_ui::core::UiAccessibilitySettings::DEFAULT);
            self.sim.ui_runtime.reduce_motion = a11y_settings.reduce_motion;
            self.sim.ui_runtime.pseudo_localization = a11y_settings.pseudo_localization;
            self.step_editor_play_mode();
            ae_app::simulation_host::ui::sync_all_players_focus(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                self.core.input.active_device(),
                &self.runtime_ui_pass,
            );
            let text_focus = self
                .sim
                .ui_runtime
                .focus
                .focused_entity(ae_ui::flow::LocalPlayerId(0))
                .filter(|&e| self.core.world.has::<ae_plugin_api::UiTextInput>(e));
            self.window.window.set_ime_allowed(text_focus.is_some());
            if let Some(t_ent) = text_focus
                && let Some(node) = self.sim.ui_runtime.layout.get(t_ent)
                && node.rect.width() > 0.0
                && node.rect.height() > 0.0
            {
                let sc = f64::from(self.ui.scale_factor().max(1e-4));
                self.window.window.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(
                        f64::from(node.rect.min_x) / sc,
                        f64::from(node.rect.min_y) / sc,
                    ),
                    winit::dpi::LogicalSize::new(
                        f64::from(node.rect.width()) / sc,
                        f64::from(node.rect.height()) / sc,
                    ),
                );
            }
            ae_app::simulation_host::ui::step_navigation_and_action_router(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                &mut self.runtime_ui_pass,
                &self.core.input,
                self.core.time.delta_time,
            );
            if !self.window.is_cursor_grabbed {
                let custom_active = matches!(
                    self.runtime_ui_pass.effective_cursor_spec(&self.core.world).shape,
                    ae_ui::core::UiCursorShape::Custom(slot) if slot != 0
                );
                let show_os = self.sim.ui_runtime.interaction.cursor_visible() && !custom_active;
                self.window.window.set_cursor_visible(show_os);
            }
            let sz = self.window.window.inner_size();
            let sc = self.window.window.scale_factor().max(1e-4) as f32;
            self.sim
                .ui_runtime
                .display
                .update_metrics([sz.width, sz.height], sc);
            self.sim.ui_runtime.window_surfaces.upsert(
                u64::from(self.window.window.id()),
                [sz.width, sz.height],
                sc,
                self.sim.ui_runtime.display.effective_safe_area(),
            );
            self.sim
                .ui_runtime
                .sync_split_and_safe_area_to_pass(&self.core.world, &mut self.runtime_ui_pass);
            let _ = self.sim.ui_runtime.sync_pass_layer_and_anchors(
                &mut self.core.world,
                &mut self.runtime_ui_pass,
                self.render.camera.build_view_projection_matrix().into(),
                ae_plugin_api::UiRect::new(0.0, 0.0, sz.width as f32 / sc, sz.height as f32 / sc),
            );
        } else {
            self.update_edit_mode();
            self.sim
                .update_audio(&self.core.world, &self.core.event_bus, &self.render.camera);
            ae_app::update_skeletal_animations(
                &mut self.core.world,
                &self.render.render_state,
                &mut self.render.asset_manager,
                self.core.time.delta_time,
            );
            self.poll_edit_autosave();
            self.core.event_bus.clear();
        }

        crate::actions::export::poll_export_folder_dialogs(self);
        self.poll_async_export();
        crate::actions::ui_designer::step_ui_anim_preview(self, self.core.time.delta_time);
        let _ = self.sim.ui_runtime.interaction.drain_ime_events(
            &mut self.core.world,
            &mut self.sim.ui_runtime.pending_ime_events,
            &mut self.ui_platform.clipboard,
            &mut self.sim.ui_runtime.feedback_queue,
        );
        let _ = self.ui_platform.flush_queue(
            &mut self.sim.ui_runtime.feedback_queue,
            &mut self.sim.audio_manager,
        );
        self.window
            .profiler
            .end_ecs_with_fixed_ms(fixed_timings.fixed_script_ms);
    }

    fn poll_texture_hot_reload(&mut self) {
        if self.core.time.frame_count == 0 || !self.core.time.frame_count.is_multiple_of(30) {
            return;
        }
        if self
            .ui
            .ui_designer_state
            .theme_loc_editor
            .poll_disk_hot_reloads()
            > 0
        {
            self.ui
                .tag_panel_redraw(ae_editor_ui::ui::PanelId::UiDesigner);
        }
        for path in self.render.asset_manager.texture_path_map.keys() {
            self.host_io.texture_watcher.track_path(path);
        }
        let modified_files = self.host_io.texture_watcher.poll_modified_files();
        for path in modified_files {
            let path_str = path.to_string_lossy();
            if let Ok(cpu_data) =
                ae_texture::parse_texture_file(&path_str, ae_texture::ColorSpace::Srgb)
            {
                self.render.render_state.reload_cpu_texture_data(
                    &mut self.render.asset_manager,
                    &path,
                    cpu_data,
                );
            }
        }
    }

    fn step_editor_play_mode(&mut self) {
        let save_dir = std::path::PathBuf::from("Saved").join("SaveGames");
        let play_time_secs = self.core.time.total_time as u64;
        let pause_transition = self.sim.step_play_frame(
            &mut self.core,
            &mut self.render,
            &PlayFrameParams {
                mouse_sensitivity: self.editor.config.mouse_sensitivity,
                save_games_dir: &save_dir,
                cell_size: ae_scene::DEFAULT_WORLD_CELL_SIZE,
                play_time_secs,
                streaming_budget_per_frame: 4,
                tick_scripts: true,
            },
        );
        self.flush_script_logs_to_logger();
        self.flush_play_scene_transitions();
        if let Some(locked) = self.sim.take_script_cursor_lock_request() {
            self.scripting.script_cursor_lock_override = Some(locked);
            if !pause_transition.is_paused() {
                self.set_cursor_grab(locked);
            }
        }
        match pause_transition {
            PauseTransition::EnteredPause => self.set_cursor_grab(false),
            PauseTransition::ExitedPause => {
                let locked = self.scripting.effective_cursor_lock(
                    &self.sim,
                    &self.core.world,
                    self.render.is_2d(),
                );
                self.set_cursor_grab(locked);
            }
            PauseTransition::Unchanged { .. } => {}
        }
    }

    pub(crate) fn step_editor_single_play_frame(&mut self) -> bool {
        if self.window.mode != EngineMode::Play {
            return false;
        }
        let save_dir = std::path::PathBuf::from("Saved").join("SaveGames");
        let play_time_secs = self.core.time.total_time as u64;
        let stepped = self.sim.step_single_frame(
            &mut self.core,
            &mut self.render,
            &PlayFrameParams {
                mouse_sensitivity: self.editor.config.mouse_sensitivity,
                save_games_dir: &save_dir,
                cell_size: ae_scene::DEFAULT_WORLD_CELL_SIZE,
                play_time_secs,
                streaming_budget_per_frame: 4,
                tick_scripts: true,
            },
            None,
        );
        if stepped {
            self.flush_script_logs_to_logger();
            self.flush_play_scene_transitions();
            if let Some(locked) = self.sim.take_script_cursor_lock_request() {
                self.scripting.script_cursor_lock_override = Some(locked);
            }
        }
        stepped
    }

    fn flush_play_scene_transitions(&mut self) {
        let prev_rev = self.sim.scene_manager.snapshot_revision();
        let scene_report = self
            .sim
            .step_scene_transitions(&mut self.core, &mut self.render);
        if scene_report.scenes_activated > 0 || scene_report.scenes_unloaded > 0 {
            crate::actions::play_session::sync_session_after_scene_transition(self);
        } else if self.sim.scene_manager.snapshot_revision() != prev_rev {
            self.ui
                .tag_panel_redraw(ae_editor_ui::ui::panel_layout::PanelId::Hierarchy);
        }
    }

    pub(crate) fn flush_script_logs_to_logger(&mut self) {
        for entry in self.sim.script_manager.drain_logs() {
            let level = match entry.level {
                ae_app::ScriptLogLevel::Info => log::Level::Info,
                ae_app::ScriptLogLevel::Warn => log::Level::Warn,
                ae_app::ScriptLogLevel::Error => log::Level::Error,
            };
            let formatted = match (&entry.source_file, entry.source_line) {
                (Some(file), Some(line)) => format!("[{file}:{line}] {}", entry.message),
                (Some(file), None) => format!("[{file}] {}", entry.message),
                _ => entry.message,
            };
            ae_editor::editor_logger::LOGGER.push_sourced(
                level,
                "script",
                formatted,
                entry.source_file,
                entry.source_line,
            );
        }
    }

    fn poll_edit_autosave(&mut self) {
        if let Some(target_path) =
            self.host_io
                .autosave
                .poll_trigger(ae_scene::AutosavePollContext {
                    mode: self.window.mode,
                    enabled: self.editor.config.autosave_enabled,
                    interval_secs: self.editor.config.autosave_interval_secs,
                    dt: self.core.time.delta_time,
                    entity_count: self.core.world.len(),
                    autosaves_root: None,
                    saved_world_dir: self.host_io.saved_world_dir.as_deref(),
                    active_scene_path: self.editor.active_scene_path.as_deref(),
                })
            && let Ok(doc) = ae_scene::capture_world_document(
                &mut self.core.world,
                &self.render.asset_manager,
                &mut self.core.active_world_guid,
                self.render.is_2d(),
            )
        {
            self.host_io
                .autosave
                .dispatch_background_write(doc, target_path);
        }
    }

    fn process_editor_shortcuts(&mut self) {
        if self.ui.wants_keyboard_input() {
            return;
        }
        self.editor.line_edit_active = self.gizmos.line_edit.mode != ae_gizmos::LineEditMode::Off;
        let shortcut_res = ae_editor::shortcuts::process_shortcuts(
            &self.core.input,
            &mut self.core.world,
            &mut self.editor,
            self.window.mode,
        );

        if shortcut_res.trigger_undo {
            self.undo();
        }
        if shortcut_res.trigger_redo {
            self.redo();
        }
        if shortcut_res.trigger_open_scene_dialog {
            crate::actions::scene_io::handle_open_load_scene_dialog(self);
        }
        if shortcut_res.trigger_save_scene_as
            || (shortcut_res.trigger_save_scene && self.editor.active_scene_path.is_none())
        {
            crate::actions::scene_io::handle_open_save_scene_dialog(self);
        } else if shortcut_res.trigger_save_scene
            && let Some(path) = self.editor.active_scene_path.as_ref()
        {
            self.process_ui_actions(vec![ae_editor_ui::ui::EngineUiAction::SaveSceneToPath(
                path.clone(),
            )]);
        }
        if shortcut_res.trigger_focus_selected {
            self.focus_selected();
        }
        if let Some(gm) = shortcut_res.new_gizmo_mode {
            self.editor.gizmo_mode = gm;
        }
    }

    /// Steps free-fly / orthographic Edit camera navigation.
    pub fn update_edit_mode(&mut self) {
        ae_camera_controller::step_free_camera(
            &mut self.render.camera,
            self.editor.config.camera_config(),
            ae_camera_controller::FreeCameraInput {
                forward: self.core.input.is_key_pressed(KeyCode::KeyW),
                backward: self.core.input.is_key_pressed(KeyCode::KeyS),
                left: self.core.input.is_key_pressed(KeyCode::KeyA),
                right: self.core.input.is_key_pressed(KeyCode::KeyD),
                up: self.core.input.is_key_pressed(KeyCode::KeyE),
                down: self.core.input.is_key_pressed(KeyCode::KeyQ),
                boost: self.core.input.is_key_pressed(KeyCode::ShiftLeft),
                right_mouse_pressed: self.editor.viewport_camera_look_active,
            },
            self.core.time.delta_time,
        );
        self.core.input.clear_mouse_delta();
    }

    /// Dispatches queued UI actions and applies physics/HUD resets across Edit ↔ Play transitions.
    pub fn process_ui_actions(&mut self, actions: Vec<ae_editor_ui::ui::EngineUiAction>) {
        if actions.is_empty() {
            return;
        }
        self.window.profiler.begin_ui();
        if crate::actions::process_ui_actions(self, actions) {
            self.sim.physics_sync_dirty = true;
        }
        self.window.profiler.end_ui();
    }

    /// Undoes the last editor command and marks physics for resync.
    pub fn undo(&mut self) {
        self.gizmos.line_edit.end_drag();
        self.gizmos.line_edit.box_select_start = None;
        self.gizmos.line_edit.box_select_end = None;
        ae_editor::history::undo(&mut self.editor, &mut self.core.world);
        self.sim.physics_sync_dirty = true;
        self.scripting.invalidate_inspector_cache();
        self.window.window.request_redraw();
    }

    /// Redoes the last undone editor command and marks physics for resync.
    pub fn redo(&mut self) {
        self.gizmos.line_edit.end_drag();
        self.gizmos.line_edit.box_select_start = None;
        self.gizmos.line_edit.box_select_end = None;
        ae_editor::history::redo(&mut self.editor, &mut self.core.world);
        self.sim.physics_sync_dirty = true;
        self.scripting.invalidate_inspector_cache();
        self.window.window.request_redraw();
    }

    /// Smoothly frames the primary selected entity inside the viewport camera.
    pub fn focus_selected(&mut self) {
        if let Some(&entity) = self.editor.selected_entities.first() {
            ae_camera_controller::focus_camera_on_entity(
                &mut self.render.camera,
                &self.core.world,
                entity,
                5.0,
            );
        }
    }

    fn poll_async_export(&mut self) {
        let Some(ref rx) = self.host_io.export_rx else {
            return;
        };
        let mut finished = false;
        while let Ok(evt) = rx.try_recv() {
            match evt {
                ae_export::ExportPipelineEvent::Progress(prog) => {
                    self.ui
                        .export_modal_mut()
                        .set_progress(prog.fraction, prog.message);
                }
                ae_export::ExportPipelineEvent::Finished(outcome) => {
                    self.ui.export_modal_mut().finish_outcome(&outcome);
                    if self.host_io.export_run_after
                        && let Err(err) = crate::actions::export::launch_exported_binary(&outcome)
                    {
                        self.ui.export_modal_mut().finish_error(&err);
                    }
                    finished = true;
                }
                ae_export::ExportPipelineEvent::Error(err) => {
                    self.ui.export_modal_mut().finish_error(&err);
                    finished = true;
                }
            }
        }
        if finished {
            self.host_io.export_rx = None;
            self.host_io.export_cancel = None;
            self.host_io.export_run_after = false;
        }
    }
}
