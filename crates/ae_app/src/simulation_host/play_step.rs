// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Variable Play-mode step execution, active system updates, script runtime scoping, and
//! console watch expression evaluation for [`super::SimulationHost`].

use super::host::SimulationHost;
use super::platform::AppScriptPlatformExecutor;
use super::types::{PauseTransition, PlayFrameParams};
use crate::behavior_runner::{BehaviorRunnerParams, update_gameplay_behaviors_with_config};
use crate::core_world::CoreWorld;
use crate::render_host::RenderHost;
use crate::simulation::{
    SaveLoadDispatchContext, process_save_load_requests, step_play_state_and_pause,
    update_skeletal_animations,
};
use ae_camera_controller::{FollowCameraConfig, update_play_camera};
use ae_core::modules::EngineModule;
use ae_ecs::Entity;
use ae_plugin_api::{GameplayConfig, ScriptLanguageKind};
use ae_scene::bind_entity_assets_from_binding;
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptCommand, AnimatorScriptEvent, ScriptManager, ScriptTickInputs,
};
use ae_transform::update_hierarchy_transforms;
use ae_world::VfsProvider;
use std::sync::Arc;

impl SimulationHost {
    /// Executes one active Play-mode variable-timestep frame: pause toggle, follow camera,
    /// chunk streaming, gameplay behaviors, scripting plugins, runtime save slots, HUD, audio,
    /// and skeletal skinning.
    fn consume_post_transition_dt_clamp(&mut self, core: &mut CoreWorld) {
        if self.scene_manager.take_post_transition_dt_clamp() {
            if core.time.delta_time.is_finite() {
                core.time.delta_time = core
                    .time
                    .delta_time
                    .min(super::scene::POST_TRANSITION_MAX_DT);
            } else {
                core.time.delta_time = super::scene::POST_TRANSITION_MAX_DT;
            }
            core.time.accumulator = 0.0;
        }
    }

    pub fn step_play_frame(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
    ) -> PauseTransition {
        self.consume_post_transition_dt_clamp(core);
        let pause_action = core
            .resources
            .get::<GameplayConfig>()
            .map_or("Pause", |c| c.pause_action.as_str());
        let (was_paused, is_paused) = step_play_state_and_pause(
            &mut self.state_manager,
            &mut core.world,
            &mut core.event_bus,
            &core.input,
            pause_action,
            core.time.delta_time,
        );

        let transition = match (was_paused, is_paused) {
            (false, true) => {
                core.clear_inputs_for_pause();
                PauseTransition::EnteredPause
            }
            (true, false) => {
                core.input.clear_mouse_delta();
                PauseTransition::ExitedPause
            }
            _ => PauseTransition::Unchanged { is_paused },
        };

        if !self.is_simulation_paused() {
            self.step_active_play_systems(core, render, params);
        } else {
            core.input.clear_mouse_delta();
        }

        self.finalize_play_frame(core, render, params);

        if self.editor_paused {
            PauseTransition::Unchanged { is_paused: true }
        } else {
            transition
        }
    }

    /// Executes exactly one deterministic simulation step (physics + variable systems + scripts)
    /// while Play mode is locked in Pause, then immediately re-engages the pause lock.
    ///
    /// Returns `false` safely without double-stepping if simulation is not currently paused.
    pub fn step_single_frame(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
        step_dt: Option<f32>,
    ) -> bool {
        if !self.is_simulation_paused() {
            return false;
        }
        let clamped_flag = self.scene_manager.take_post_transition_dt_clamp();
        let raw_dt = step_dt
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(core.time.fixed_time_step);
        let dt = if clamped_flag {
            core.time.accumulator = 0.0;
            raw_dt.clamp(1e-5, super::scene::POST_TRANSITION_MAX_DT)
        } else {
            raw_dt.clamp(1e-5, 0.1)
        };
        core.time.tick_with_delta(dt);

        if core.event_bus.is_module_enabled(EngineModule::Physics) {
            while core.time.consume_fixed_step() {
                self.run_single_fixed_physics_step(core, render);
            }
        } else {
            while core.time.consume_fixed_step() {}
        }

        self.step_active_play_systems(core, render, params);
        self.finalize_play_frame(core, render, params);
        true
    }

    fn finalize_play_frame(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
    ) {
        if process_save_load_requests(&mut SaveLoadDispatchContext {
            save_games_dir: params.save_games_dir,
            world_guid: core.active_world_guid,
            cell_size: params.cell_size,
            play_time_secs: params.play_time_secs,
            world: &mut core.world,
            event_bus: &mut core.event_bus,
            streaming: self.streaming.as_mut(),
        }) {
            self.physics_sync_dirty = true;
        }

        self.update_audio(&core.world, &core.event_bus, &render.camera);
        let _active_subs = self.audio_manager.step_subtitles(core.time.delta_time);
        #[cfg(all(feature = "ui", feature = "audio"))]
        let _ = self
            .ui_runtime
            .subtitles
            .sync_from_audio(&mut core.world, &self.audio_manager);
        let alpha = if core.time.fixed_time_step.is_finite() && core.time.fixed_time_step > 0.0 {
            (core.time.accumulator / core.time.fixed_time_step).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if let Some(ref pw) = self.physics_world {
            self.animator_pipeline
                .run_step5_ik_pass(&core.world, pw, alpha);
        }
        update_skeletal_animations(
            &mut core.world,
            &render.render_state,
            &mut render.asset_manager,
            core.time.delta_time,
        );
        let step6_events = self.animator_pipeline.take_step6_events();
        if params.tick_scripts && !step6_events.is_empty() {
            let step_dt = core.time.delta_time;
            self.with_script_runtime(core, render, |mgr, inputs, _| {
                mgr.dispatch_extension_hooks(
                    inputs,
                    &step6_events,
                    AnimatorScriptEvent::entity_bits,
                    step_dt,
                );
            });
            let reactive_cmds = self
                .script_manager
                .drain_extension_commands::<AnimatorScriptCommand>();
            self.animator_pipeline
                .apply_script_commands(&mut core.world, &reactive_cmds);
            self.audio_bridge.end_script_scope(
                &mut self.audio_manager,
                &mut self.script_manager,
                false,
            );
            self.script_manager.clear_frame_shadows();
        }
        core.event_bus.clear();
    }

    fn step_active_play_systems(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
    ) {
        let prev_shake = self.camera_shake.last_offset();
        if prev_shake[0] != 0.0 || prev_shake[1] != 0.0 {
            render.camera.position.x -= prev_shake[0];
            render.camera.position.y -= prev_shake[1];
            render.camera.target.x -= prev_shake[0];
            render.camera.target.y -= prev_shake[1];
        }
        update_play_camera(
            &mut core.world,
            &mut render.camera,
            core.input.mouse_delta_mut(),
            FollowCameraConfig {
                mouse_sensitivity: params.mouse_sensitivity,
                ..Default::default()
            },
            core.time.delta_time,
        );
        let next_shake = self.camera_shake.step_and_offset(core.time.raw_delta_time);
        if next_shake[0] != 0.0 || next_shake[1] != 0.0 {
            render.camera.position.x += next_shake[0];
            render.camera.position.y += next_shake[1];
            render.camera.target.x += next_shake[0];
            render.camera.target.y += next_shake[1];
        }

        if !render.is_2d() {
            render.ensure_spatial_grid().sync(&core.world);
        }

        if let Some(mut streaming) = self.streaming.take() {
            let active_vfs = Arc::clone(streaming.vfs());
            let render_state = &render.render_state;
            let report = streaming.step(
                &mut core.world,
                &mut render.asset_manager,
                [
                    render.camera.position.x,
                    render.camera.position.y,
                    render.camera.position.z,
                ],
                params.streaming_budget_per_frame,
                |world, asset_manager, entity, binding| {
                    bind_entity_assets_from_binding(
                        world,
                        render_state,
                        asset_manager,
                        Some(active_vfs.as_ref()),
                        entity,
                        binding,
                    );
                },
            );
            if report.spawned_entities > 0 || report.despawned_entities > 0 {
                update_hierarchy_transforms(&mut core.world);
                self.physics_sync_dirty = true;
            }
            self.streaming = Some(streaming);
        }

        if !self.scene_manager.streaming_managers.is_empty() {
            let cam_pos = [
                render.camera.position.x,
                render.camera.position.y,
                render.camera.position.z,
            ];
            let render_state = &render.render_state;
            let mut any_changed = false;
            for mgr in self.scene_manager.streaming_managers.values_mut() {
                let active_vfs = Arc::clone(mgr.vfs());
                let report = mgr.step(
                    &mut core.world,
                    &mut render.asset_manager,
                    cam_pos,
                    params.streaming_budget_per_frame,
                    |world, asset_manager, entity, binding| {
                        bind_entity_assets_from_binding(
                            world,
                            render_state,
                            asset_manager,
                            Some(active_vfs.as_ref()),
                            entity,
                            binding,
                        );
                    },
                );
                if report.spawned_entities > 0 || report.despawned_entities > 0 {
                    any_changed = true;
                }
            }
            if any_changed {
                update_hierarchy_transforms(&mut core.world);
                self.physics_sync_dirty = true;
            }
        }

        let cam_fwd = render.camera.get_forward();
        let default_gameplay = GameplayConfig::default();
        let gameplay_cfg = core
            .resources
            .get::<GameplayConfig>()
            .unwrap_or(&default_gameplay);
        update_gameplay_behaviors_with_config(
            BehaviorRunnerParams {
                world: &mut core.world,
                physics_world: self.physics_world.as_mut(),
                input: &core.input,
                event_bus: &mut core.event_bus,
                camera_forward: cam_fwd,
                delta_time: core.time.delta_time,
            },
            gameplay_cfg,
        );

        if params.tick_scripts {
            self.sprite_bridge.pump_completed_textures(render);
            self.sprite_bridge.begin_script_scope(
                &core.world,
                &render.asset_manager,
                self.script_manager.extensions_mut(),
            );
            self.line_bridge
                .begin_script_scope(&core.world, self.script_manager.extensions_mut());
            self.script_manager
                .extensions_mut()
                .insert(ae_scripting::FeelReadCache {
                    time_scale: core.time.effective_time_scale(),
                });
            #[cfg(all(feature = "scripting", feature = "ui"))]
            self.ui_bridge.begin_script_scope(
                &core.world,
                &self.ui_runtime,
                self.script_manager.extensions_mut(),
            );
            let vfs_ref = self.active_vfs.as_deref();
            let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
                vfs_ref
                    .and_then(|v| v.read_bytes(path).ok())
                    .or_else(|| std::fs::read(path).ok())
            };
            let is_2d = render.is_2d();
            let asset_manager = &mut render.asset_manager;
            let render_state = &render.render_state;
            #[cfg(feature = "2d")]
            if is_2d {
                let settings = self.physics_2d.settings_from_core(core);
                let step_dt = core.time.delta_time;
                self.physics_2d.begin_script_scope(
                    &core.world,
                    &settings,
                    &mut self.script_manager,
                );
                {
                    let mut platform = AppScriptPlatformExecutor {
                        audio_manager: &mut self.audio_manager,
                        vfs: vfs_ref,
                        asset_manager,
                        render_state,
                        cursor_lock_out: &mut self.pending_cursor_lock,
                    };
                    self.script_manager.step_variable_frame(
                        &mut ScriptTickInputs {
                            world: &mut core.world,
                            physics: None,
                            input: Some(&core.input),
                            event_bus: &mut core.event_bus,
                            platform: Some(&mut platform),
                        },
                        &mut loader,
                        step_dt,
                    );
                }
                self.physics_2d.end_script_scope(
                    &mut core.world,
                    &settings,
                    &mut core.event_bus,
                    step_dt,
                    &mut self.script_manager,
                );
            } else {
                let mut platform = AppScriptPlatformExecutor {
                    audio_manager: &mut self.audio_manager,
                    vfs: vfs_ref,
                    asset_manager,
                    render_state,
                    cursor_lock_out: &mut self.pending_cursor_lock,
                };
                self.script_manager.step_variable_frame(
                    &mut ScriptTickInputs {
                        world: &mut core.world,
                        physics: self.physics_world.as_mut(),
                        input: Some(&core.input),
                        event_bus: &mut core.event_bus,
                        platform: Some(&mut platform),
                    },
                    &mut loader,
                    core.time.delta_time,
                );
            }
            #[cfg(not(feature = "2d"))]
            {
                let _ = is_2d;
                let mut platform = AppScriptPlatformExecutor {
                    audio_manager: &mut self.audio_manager,
                    vfs: vfs_ref,
                    asset_manager,
                    render_state,
                    cursor_lock_out: &mut self.pending_cursor_lock,
                };
                self.script_manager.step_variable_frame(
                    &mut ScriptTickInputs {
                        world: &mut core.world,
                        physics: self.physics_world.as_mut(),
                        input: Some(&core.input),
                        event_bus: &mut core.event_bus,
                        platform: Some(&mut platform),
                    },
                    &mut loader,
                    core.time.delta_time,
                );
            }
            self.sprite_bridge.end_script_scope(
                &mut core.world,
                self.active_vfs.as_ref(),
                &mut self.script_manager,
                false,
            );
            self.line_bridge
                .end_script_scope(&mut core.world, &mut self.script_manager);
            self.line_bridge.flush_model_bakes(
                &mut core.world,
                &render.render_state,
                &mut render.asset_manager,
                &render.camera,
            );
            for feel_cmd in self
                .script_manager
                .drain_extension_commands::<ae_scripting::FeelScriptCommand>()
            {
                match feel_cmd {
                    ae_scripting::FeelScriptCommand::SetTimeScale(sc) => {
                        let _ = core.time.set_time_scale(sc);
                    }
                    ae_scripting::FeelScriptCommand::TriggerHitstop {
                        duration_secs,
                        scale,
                    } => {
                        let _ = core.time.trigger_hitstop(duration_secs, scale);
                    }
                    ae_scripting::FeelScriptCommand::CameraShake {
                        intensity,
                        duration_secs,
                        dir,
                    } => {
                        let _ = self
                            .camera_shake
                            .trigger(intensity, duration_secs, dir[0], dir[1]);
                    }
                }
            }
            #[cfg(all(feature = "scripting", feature = "ui"))]
            self.step_ui_after_variable_scripts(core, render);
            #[cfg(all(not(feature = "scripting"), feature = "ui"))]
            self.ui_runtime
                .step_frame(&mut core.world, core.time.delta_time);
            #[cfg(all(feature = "scripting", feature = "ui"))]
            self.drain_ui_feedback_to_audio();
            self.last_script_debug_lines = self.script_manager.take_debug_line_vertices();
        } else {
            self.line_bridge.flush_model_bakes(
                &mut core.world,
                &render.render_state,
                &mut render.asset_manager,
                &render.camera,
            );
            #[cfg(feature = "ui")]
            self.ui_runtime
                .step_frame(&mut core.world, core.time.delta_time);
        }
        if !self.animator_pipeline.assets.montages().is_empty()
            || core
                .world
                .query::<&ae_plugin_api::Animator>()
                .iter()
                .next()
                .is_some()
        {
            #[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
            if let Some(ref mut preloader) = self.anim_preloader {
                let _ = preloader.flush_all(
                    &mut self.animator_pipeline.assets,
                    &render.render_state,
                    &mut render.asset_manager,
                );
                if !preloader.is_active() {
                    self.anim_preloader = None;
                }
            } else if self.animator_pipeline.assets.has_pending_texture_paths() {
                let vfs_ref = self.active_vfs.as_deref();
                let _ = crate::animator_pipeline::load_pending_animator_textures(
                    &mut self.animator_pipeline.assets,
                    &render.render_state,
                    &mut render.asset_manager,
                    vfs_ref,
                );
            }
            let anim_cmds = self
                .script_manager
                .drain_extension_commands::<AnimatorScriptCommand>();
            self.animator_pipeline
                .apply_script_commands(&mut core.world, &anim_cmds);
            self.animator_pipeline.evaluate_and_merge(
                &mut core.world,
                self.script_manager
                    .extensions_mut()
                    .get_or_default_mut::<AnimatorReadCache>(),
                core.time.delta_time,
            );
        }
        if params.tick_scripts {
            self.script_manager.clear_frame_shadows();
        }
    }

    /// Runs `f` with active `ScriptManager`, full `ScriptTickInputs`, and active VFS provider,
    /// keeping `AppScriptPlatformExecutor` wiring encapsulated inside one single helper.
    pub(crate) fn with_script_runtime<R>(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        f: impl FnOnce(&mut ScriptManager, &mut ScriptTickInputs<'_>, Option<&dyn VfsProvider>) -> R,
    ) -> R {
        self.sprite_bridge.pump_completed_textures(render);
        self.sprite_bridge.begin_script_scope(
            &core.world,
            &render.asset_manager,
            self.script_manager.extensions_mut(),
        );
        self.line_bridge
            .begin_script_scope(&core.world, self.script_manager.extensions_mut());
        self.audio_bridge
            .begin_script_scope(&self.audio_manager, self.script_manager.extensions_mut());
        #[cfg(all(feature = "scripting", feature = "ui"))]
        self.ui_bridge.begin_script_scope(
            &core.world,
            &self.ui_runtime,
            self.script_manager.extensions_mut(),
        );
        let vfs_ref = self.active_vfs.as_deref();
        let is_2d = render.is_2d();
        let asset_manager = &mut render.asset_manager;
        let render_state = &render.render_state;
        let cursor_lock_out = &mut self.pending_cursor_lock;

        #[cfg(feature = "2d")]
        if is_2d {
            let settings = self.physics_2d.settings_from_core(core);
            let dt = core.time.delta_time;
            self.physics_2d
                .begin_script_scope(&core.world, &settings, &mut self.script_manager);
            let outcome = {
                let mut platform = AppScriptPlatformExecutor {
                    audio_manager: &mut self.audio_manager,
                    vfs: vfs_ref,
                    asset_manager,
                    render_state,
                    cursor_lock_out,
                };
                let mut inputs = ScriptTickInputs {
                    world: &mut core.world,
                    physics: None,
                    input: Some(&core.input),
                    event_bus: &mut core.event_bus,
                    platform: Some(&mut platform),
                };
                f(&mut self.script_manager, &mut inputs, vfs_ref)
            };
            self.audio_bridge.end_script_scope(
                &mut self.audio_manager,
                &mut self.script_manager,
                false,
            );
            #[cfg(all(feature = "scripting", feature = "ui"))]
            self.ui_bridge.end_script_scope(
                &mut core.world,
                &mut self.ui_runtime,
                &mut self.script_manager,
                false,
            );
            self.physics_2d.end_script_scope(
                &mut core.world,
                &settings,
                &mut core.event_bus,
                dt,
                &mut self.script_manager,
            );
            self.sprite_bridge.end_script_scope(
                &mut core.world,
                self.active_vfs.as_ref(),
                &mut self.script_manager,
                true,
            );
            self.line_bridge
                .end_script_scope(&mut core.world, &mut self.script_manager);
            self.line_bridge.flush_model_bakes(
                &mut core.world,
                render_state,
                asset_manager,
                &render.camera,
            );
            return outcome;
        }

        let _ = is_2d;
        let outcome = {
            let mut platform = AppScriptPlatformExecutor {
                audio_manager: &mut self.audio_manager,
                vfs: vfs_ref,
                asset_manager,
                render_state,
                cursor_lock_out,
            };
            let mut inputs = ScriptTickInputs {
                world: &mut core.world,
                physics: self.physics_world.as_mut(),
                input: Some(&core.input),
                event_bus: &mut core.event_bus,
                platform: Some(&mut platform),
            };
            f(&mut self.script_manager, &mut inputs, vfs_ref)
        };
        self.audio_bridge.end_script_scope(
            &mut self.audio_manager,
            &mut self.script_manager,
            false,
        );
        #[cfg(all(feature = "scripting", feature = "ui"))]
        self.ui_bridge.end_script_scope(
            &mut core.world,
            &mut self.ui_runtime,
            &mut self.script_manager,
            false,
        );
        self.sprite_bridge.end_script_scope(
            &mut core.world,
            self.active_vfs.as_ref(),
            &mut self.script_manager,
            true,
        );
        self.line_bridge
            .end_script_scope(&mut core.world, &mut self.script_manager);
        self.line_bridge.flush_model_bakes(
            &mut core.world,
            render_state,
            asset_manager,
            &render.camera,
        );
        outcome
    }

    /// Evaluates an interactive Console Watch / REPL expression against `(entity, attachment_id)`
    /// on the live scripting runtime without faulting existing script attachments on errors.
    ///
    /// # Errors
    /// Returns a human-readable diagnostic when `expr` is empty, the target instance is unavailable,
    /// or evaluation fails.
    pub fn eval_script_watch(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        entity: Entity,
        attachment_id: u64,
        expr: &str,
    ) -> Result<String, String> {
        let result = self.with_script_runtime(core, render, |mgr, inputs, _| {
            mgr.eval_watch(inputs, entity, attachment_id, expr)
        });
        self.script_manager.clear_frame_shadows();
        let result = result?;
        update_hierarchy_transforms(&mut core.world);
        self.physics_sync_dirty = true;
        Ok(result)
    }

    #[cfg(all(feature = "scripting", feature = "ui"))]
    fn step_ui_after_variable_scripts(&mut self, core: &mut CoreWorld, render: &mut RenderHost) {
        const MAX_UI_HOOK_WAVES: usize = 4;
        self.ui_bridge.end_script_scope(
            &mut core.world,
            &mut self.ui_runtime,
            &mut self.script_manager,
            true,
        );
        let step_dt = core.time.raw_delta_time;
        self.ui_runtime.step_frame(&mut core.world, step_dt);

        let vfs_ref = self.active_vfs.as_deref();
        let asset_manager = &mut render.asset_manager;
        let render_state = &render.render_state;
        for _ in 0..MAX_UI_HOOK_WAVES {
            if self.ui_runtime.pending_script_events.is_empty() {
                break;
            }
            let ui_events = std::mem::take(&mut self.ui_runtime.pending_script_events);
            self.sprite_bridge.begin_script_scope(
                &core.world,
                asset_manager,
                self.script_manager.extensions_mut(),
            );
            self.line_bridge
                .begin_script_scope(&core.world, self.script_manager.extensions_mut());
            self.script_manager
                .extensions_mut()
                .insert(ae_scripting::FeelReadCache {
                    time_scale: core.time.effective_time_scale(),
                });
            self.audio_bridge
                .begin_script_scope(&self.audio_manager, self.script_manager.extensions_mut());
            self.ui_bridge.begin_script_scope(
                &core.world,
                &self.ui_runtime,
                self.script_manager.extensions_mut(),
            );
            {
                let mut platform = AppScriptPlatformExecutor {
                    audio_manager: &mut self.audio_manager,
                    vfs: vfs_ref,
                    asset_manager,
                    render_state,
                    cursor_lock_out: &mut self.pending_cursor_lock,
                };
                self.script_manager.dispatch_extension_hooks(
                    &mut ScriptTickInputs {
                        world: &mut core.world,
                        physics: self.physics_world.as_mut(),
                        input: Some(&core.input),
                        event_bus: &mut core.event_bus,
                        platform: Some(&mut platform),
                    },
                    &ui_events,
                    ae_scripting::UiScriptEvent::target_entity_bits,
                    step_dt,
                );
            }
            self.audio_bridge.end_script_scope(
                &mut self.audio_manager,
                &mut self.script_manager,
                false,
            );
            self.sprite_bridge.end_script_scope(
                &mut core.world,
                self.active_vfs.as_ref(),
                &mut self.script_manager,
                false,
            );
            self.line_bridge
                .end_script_scope(&mut core.world, &mut self.script_manager);
            self.line_bridge.flush_model_bakes(
                &mut core.world,
                render_state,
                asset_manager,
                &render.camera,
            );
            self.ui_bridge.end_script_scope(
                &mut core.world,
                &mut self.ui_runtime,
                &mut self.script_manager,
                true,
            );
        }
        self.ui_runtime.pending_script_events.clear();
    }

    #[cfg(feature = "ui")]
    fn drain_ui_feedback_to_audio(&mut self) {
        #[cfg(feature = "audio")]
        let _ = self.ui_runtime.feedback_dispatcher.drain_feedback(
            &mut self.ui_runtime.feedback_queue,
            Some(&mut self.audio_manager),
        );
        #[cfg(not(feature = "audio"))]
        let _ = self
            .ui_runtime
            .feedback_dispatcher
            .drain_feedback(&mut self.ui_runtime.feedback_queue);
    }
}
