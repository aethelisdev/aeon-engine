// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared simulation execution host for physics, audio, gameplay behaviors, HUD, streaming,
//! skeletal animations, plugins, and runtime save slots.
//!
//! Eliminates duplicated Play-mode update loops between standalone runtime players and the editor.

use crate::animator_pipeline::AnimatorPipeline;
use crate::behavior_runner::{BehaviorRunnerParams, update_gameplay_behaviors_with_config};
use crate::core_world::CoreWorld;
use crate::render_host::RenderHost;
use crate::simulation::{
    PlayerMovementParams, SaveLoadDispatchContext, process_save_load_requests,
    step_play_state_and_pause, step_player_movement, update_skeletal_animations,
};
use ae_audio::AudioManager;
use ae_camera::Camera;
use ae_camera_controller::{FollowCameraConfig, update_play_camera};
use ae_core::events::DynamicEventBus;
use ae_core::modules::EngineModule;
use ae_ecs::{Entity, EntityCommandBuffer, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{CameraRig, GameplayConfig, Position, ScriptLanguageKind};
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scene::{Prefab, RuntimeStreamingManager, bind_entity_assets_from_binding};
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptCommand, AnimatorScriptEvent, ScriptManager,
    ScriptPlatformExecutor, ScriptTickInputs,
};
use ae_state::StateManager;
use ae_transform::{
    HierarchyTransformScratch, SpatialGrid, clear_transform_dirty,
    integrate_unconstrained_velocities_with_scratch, update_hierarchy_transforms,
};
use ae_ui::InGameHudState;
use ae_world::VfsProvider;
use std::path::Path;
use std::sync::Arc;

/// CPU timing split captured across [`SimulationHost::step_fixed_physics`] so physics solver
/// telemetry stays strictly isolated from `FixedUpdate` script execution.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FixedStepTimings {
    /// Elapsed milliseconds spent in unconstrained integration, KCC movement, and Rapier stepping.
    pub physics_ms: f32,
    /// Elapsed milliseconds spent in state fixed updates, physics callback queuing, and `FixedUpdate` scripts.
    pub fixed_script_ms: f32,
}

/// Configuration parameters passed to [`SimulationHost::step_play_frame`].
pub struct PlayFrameParams<'a> {
    /// Mouse look sensitivity applied to [`update_follow_camera`].
    pub mouse_sensitivity: f32,
    /// Directory storing `.aesave` runtime save slots.
    pub save_games_dir: &'a Path,
    /// Spatial cell size used when capturing savegame cell deltas.
    pub cell_size: f32,
    /// Elapsed gameplay time in seconds written into savegame metadata.
    pub play_time_secs: u64,
    /// Maximum streaming cells instantiated per frame.
    pub streaming_budget_per_frame: usize,
    /// Whether attached script runtimes should tick during this frame.
    pub tick_scripts: bool,
}

/// Pause-state transition observed during a Play frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseTransition {
    /// Pause state did not change this frame.
    Unchanged {
        /// Current pause state.
        is_paused: bool,
    },
    /// Game entered pause state this frame (cursor should release).
    EnteredPause,
    /// Game resumed from pause state this frame (cursor grab may re-engage in 3D).
    ExitedPause,
}

impl PauseTransition {
    /// Returns `true` when gameplay is currently paused.
    #[inline]
    #[must_use]
    pub const fn is_paused(self) -> bool {
        match self {
            Self::Unchanged { is_paused } => is_paused,
            Self::EnteredPause => true,
            Self::ExitedPause => false,
        }
    }
}

/// Cohesive runtime simulation container uniting physics, audio, gameplay FSM, HUD, modular
/// scripting, and runtime chunk streaming.
pub struct SimulationHost {
    /// Rapier3D physics world and collider caches.
    pub physics_world: PhysicsWorld,
    /// Spatial 3D audio playback manager.
    pub audio_manager: AudioManager,
    /// Stack-based pushdown gameplay/pause state machine.
    pub state_manager: StateManager,
    /// Gameplay event HUD state mapper.
    pub in_game_hud: InGameHudState,
    /// Modular multi-language scripting host coordinator.
    pub script_manager: ScriptManager,
    /// Runtime spatial chunk streamer (populated when a partitioned world is mounted).
    pub streaming: Option<RuntimeStreamingManager>,
    /// Strict 6-step animation simulation pipeline (eval, `rayon` merge, root motion, IK, hooks).
    pub animator_pipeline: AnimatorPipeline,
    /// Active VFS backend used to load script bytes and prefabs requested by scripts.
    pub(crate) active_vfs: Option<Arc<dyn VfsProvider>>,
    /// Zero-copy shared `.aedata` cache preloaded on demand across scripting runtimes.
    pub script_data_cache: ae_world::ScriptDataCache,
    /// Editor Play-mode freeze lock allowing Pause + single-frame stepping without triggering
    /// the in-game pause menu stack (`StateManager`).
    editor_paused: bool,
    /// Single-frame script debug wireframe vertices retained across paused inspection frames.
    last_script_debug_lines: Vec<ae_gizmos::DebugLineVertex>,
    /// Pending window cursor lock transition requested from gameplay scripts.
    pending_cursor_lock: Option<bool>,
    /// Dirty flag triggering lazy ECS->Rapier resync after structural world edits.
    pub physics_sync_dirty: bool,
    kcc_scratch: Vec<Entity>,
    transform_scratch: HierarchyTransformScratch,
}

impl SimulationHost {
    /// Creates a new [`SimulationHost`] with default subsystems and derives `active_vfs`
    /// automatically when `streaming` is present.
    #[must_use]
    pub fn new(audio_manager: AudioManager, streaming: Option<RuntimeStreamingManager>) -> Self {
        let active_vfs = streaming.as_ref().map(|s| Arc::clone(s.vfs()));
        Self {
            physics_world: PhysicsWorld::new(),
            audio_manager,
            state_manager: StateManager::new(),
            in_game_hud: InGameHudState::new(),
            script_manager: ScriptManager::new(),
            streaming,
            animator_pipeline: AnimatorPipeline::new(),
            active_vfs,
            script_data_cache: ae_world::ScriptDataCache::new(),
            editor_paused: false,
            last_script_debug_lines: Vec::new(),
            pending_cursor_lock: None,
            physics_sync_dirty: false,
            kcc_scratch: Vec::new(),
            transform_scratch: HierarchyTransformScratch::default(),
        }
    }

    /// Assigns the active [`VfsProvider`] used to resolve script assets and runtime `.aeprefab`
    /// spawns (e.g. workspace disk VFS inside the editor or mounted `.aepak` at runtime).
    pub fn set_vfs_provider(&mut self, vfs: Option<Arc<dyn VfsProvider>>) {
        self.active_vfs = vfs;
        self.script_data_cache.clear();
    }

    /// Loads (or returns zero-copy cached `Arc`) a `.aedata` asset using `active_vfs`
    /// (falling back to workspace disk VFS when `active_vfs` is unset).
    ///
    /// # Errors
    /// Returns [`ae_world::WorldIoError`] on invalid virtual paths, missing files, or decode errors.
    pub fn load_script_data(
        &mut self,
        virtual_path: &str,
    ) -> ae_world::WorldResult<Arc<ae_world::ScriptDataAsset>> {
        if let Some(vfs) = self.active_vfs.as_deref() {
            return self.script_data_cache.load_from_vfs(vfs, virtual_path);
        }
        let disk = ae_world::DiskVfsProvider::new(".");
        self.script_data_cache.load_from_vfs(&disk, virtual_path)
    }

    /// Consumes the latest script-triggered cursor lock/unlock transition, if any.
    pub fn take_script_cursor_lock_request(&mut self) -> Option<bool> {
        self.pending_cursor_lock.take()
    }

    /// Engages or releases the editor Play-mode pause lock cleanly without altering the game's
    /// internal [`StateManager`] pause menu stack.
    pub const fn set_editor_paused(&mut self, paused: bool) {
        self.editor_paused = paused;
    }

    /// Returns `true` when the editor Play-mode freeze lock is engaged.
    #[must_use]
    pub const fn is_editor_paused(&self) -> bool {
        self.editor_paused
    }

    /// Returns `true` when simulation is halted either by the editor freeze lock or in-game FSM pause.
    #[must_use]
    pub fn is_simulation_paused(&self) -> bool {
        self.editor_paused || self.state_manager.is_paused()
    }

    /// Returns the script debug wireframe vertices captured on the most recently executed simulation
    /// step (retained while paused so `Step Frame` inspection keeps lines visible).
    #[must_use]
    pub fn script_debug_lines(&self) -> &[ae_gizmos::DebugLineVertex] {
        &self.last_script_debug_lines
    }

    /// Drains queued script log entries once and forwards each entry to the host `log` backend,
    /// ensuring standalone runtimes never accumulate unbounded script logs or emit duplicates.
    pub fn flush_script_logs_to_log(&mut self) {
        #[cfg(feature = "scripting")]
        for entry in self.script_manager.drain_logs() {
            match (entry.source_file.as_deref(), entry.source_line, entry.level) {
                (Some(file), Some(line), ae_scripting::ScriptLogLevel::Error) => {
                    log::error!("[Script {file}:{line}] {}", entry.message);
                }
                (Some(file), Some(line), ae_scripting::ScriptLogLevel::Warn) => {
                    log::warn!("[Script {file}:{line}] {}", entry.message);
                }
                (Some(file), Some(line), ae_scripting::ScriptLogLevel::Info) => {
                    log::info!("[Script {file}:{line}] {}", entry.message);
                }
                (_, _, ae_scripting::ScriptLogLevel::Error) => {
                    log::error!("[Script] {}", entry.message);
                }
                (_, _, ae_scripting::ScriptLogLevel::Warn) => {
                    log::warn!("[Script] {}", entry.message);
                }
                (_, _, ae_scripting::ScriptLogLevel::Info) => {
                    log::info!("[Script] {}", entry.message);
                }
            }
        }
    }

    /// Returns `true` when the active Play-mode [`CameraRig`] (or default 3D mode fallback)
    /// expects OS cursor locking for mouselook.
    #[must_use]
    pub fn camera_wants_cursor_lock(&self, world: &World, is_2d: bool) -> bool {
        for (_, rig) in world.query::<(Entity, &CameraRig)>().iter() {
            if rig.is_active {
                return rig.lock_cursor;
            }
        }
        !is_2d
    }

    /// Runs accumulated fixed-timestep physics and player/FSM stepping when `run_play_simulation`
    /// is active (draining accumulated steps otherwise to avoid spiral catch-up).
    pub fn step_fixed_physics(
        &mut self,
        core: &mut CoreWorld,
        render: &RenderHost,
        run_play_simulation: bool,
    ) -> FixedStepTimings {
        let mut timings = FixedStepTimings::default();
        let physics_enabled = core.event_bus.is_module_enabled(EngineModule::Physics);
        if !physics_enabled {
            while core.time.consume_fixed_step() {}
            return timings;
        }

        const MAX_FIXED_STEPS_PER_FRAME: u32 = 3;
        let mut executed_steps = 0u32;
        while core.time.consume_fixed_step() {
            if !run_play_simulation || self.is_simulation_paused() {
                continue;
            }
            let step = self.run_single_fixed_physics_step(core, render);
            timings.physics_ms += step.physics_ms;
            timings.fixed_script_ms += step.fixed_script_ms;
            executed_steps += 1;
            if executed_steps >= MAX_FIXED_STEPS_PER_FRAME {
                while core.time.consume_fixed_step() {}
                break;
            }
        }
        timings
    }

    fn run_single_fixed_physics_step(
        &mut self,
        core: &mut CoreWorld,
        render: &RenderHost,
    ) -> FixedStepTimings {
        let default_gameplay = GameplayConfig::default();
        let is_2d = render.is_2d();

        let physics_t0 = std::time::Instant::now();
        self.animator_pipeline.record_pre_fixed_step(&core.world);
        self.animator_pipeline.consume_fixed_root_motion(
            &mut core.world,
            &mut self.physics_world,
            core.time.fixed_time_step,
        );
        integrate_unconstrained_velocities_with_scratch(
            &mut core.world,
            core.time.fixed_time_step,
            &mut self.transform_scratch,
        );
        let gameplay_cfg = core
            .resources
            .get::<GameplayConfig>()
            .unwrap_or(&default_gameplay);
        step_player_movement(PlayerMovementParams {
            input: &core.input,
            world: &mut core.world,
            physics_world: &mut self.physics_world,
            camera: &render.camera,
            is_2d,
            dt: core.time.fixed_time_step,
            config: gameplay_cfg,
            kcc_scratch: &mut self.kcc_scratch,
        });
        self.physics_world.step(
            &mut core.world,
            |handle| {
                render
                    .asset_manager
                    .get_physics_mesh_data(handle)
                    .map(|(v, i)| (v.as_slice(), i.as_slice()))
            },
            core.time.fixed_time_step,
            &mut core.event_bus,
        );
        self.animator_pipeline.record_post_fixed_step(&core.world);
        let physics_ms = physics_t0.elapsed().as_secs_f32() * 1000.0;

        let script_t0 = std::time::Instant::now();
        let mut state_cmd = EntityCommandBuffer::new();
        self.state_manager.fixed_update(
            &mut core.world,
            &mut core.event_bus,
            &mut state_cmd,
            core.time.fixed_time_step,
        );
        state_cmd.apply(&mut core.world);
        self.script_manager
            .queue_physics_events_from_bus(&core.event_bus);
        self.script_manager.step_fixed_update(
            &mut ScriptTickInputs {
                world: &mut core.world,
                physics: Some(&mut self.physics_world),
                input: Some(&core.input),
                event_bus: &mut core.event_bus,
                platform: None,
            },
            core.time.fixed_time_step,
        );
        let fixed_anim_cmds = self
            .script_manager
            .drain_extension_commands::<AnimatorScriptCommand>();
        self.animator_pipeline
            .apply_script_commands(&mut core.world, &fixed_anim_cmds);
        let fixed_script_ms = script_t0.elapsed().as_secs_f32() * 1000.0;

        FixedStepTimings {
            physics_ms,
            fixed_script_ms,
        }
    }

    /// Performs lazy ECS-to-Rapier synchronization when [`Self::physics_sync_dirty`] is set,
    /// updating hierarchy transforms and spatial partitioning before clearing `TransformDirty`.
    pub fn sync_dirty_physics(&mut self, world: &mut World, render: &mut RenderHost) {
        if !self.physics_sync_dirty {
            return;
        }
        self.physics_sync_dirty = false;
        let is_2d = render.is_2d();
        sync_world_transforms_and_physics(
            world,
            &mut render.spatial_grid,
            &render.asset_manager,
            is_2d,
            &mut self.physics_world,
        );
    }

    /// Executes one active Play-mode variable-timestep frame: pause toggle, follow camera,
    /// chunk streaming, gameplay behaviors, scripting plugins, runtime save slots, HUD, audio,
    /// and skeletal skinning.
    pub fn step_play_frame(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
    ) -> PauseTransition {
        let pause_action = core
            .resources
            .get::<GameplayConfig>()
            .map_or_else(|| "Pause".to_string(), |c| c.pause_action.clone());
        let (was_paused, is_paused) = step_play_state_and_pause(
            &mut self.state_manager,
            &mut core.world,
            &mut core.event_bus,
            &core.input,
            &pause_action,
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
        let dt = step_dt
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(core.time.fixed_time_step)
            .clamp(1e-5, 0.1);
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

        self.in_game_hud
            .update_from_events(&mut core.world, &mut core.event_bus);
        self.update_audio(&core.world, &core.event_bus, &render.camera);
        let alpha = if core.time.fixed_time_step.is_finite() && core.time.fixed_time_step > 0.0 {
            (core.time.accumulator / core.time.fixed_time_step).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.animator_pipeline
            .run_step5_ik_pass(&core.world, &self.physics_world, alpha);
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
        }
    }

    fn step_active_play_systems(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        params: &PlayFrameParams<'_>,
    ) {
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

        render.spatial_grid.sync(&core.world);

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

        let cam_fwd = render.camera.get_forward();
        let default_gameplay = GameplayConfig::default();
        let gameplay_cfg = core
            .resources
            .get::<GameplayConfig>()
            .unwrap_or(&default_gameplay);
        update_gameplay_behaviors_with_config(
            BehaviorRunnerParams {
                world: &mut core.world,
                physics_world: &mut self.physics_world,
                input: &core.input,
                event_bus: &mut core.event_bus,
                camera_forward: cam_fwd,
                delta_time: core.time.delta_time,
            },
            gameplay_cfg,
        );

        if params.tick_scripts {
            let vfs_ref = self.active_vfs.as_deref();
            let mut platform = AppScriptPlatformExecutor {
                audio_manager: &mut self.audio_manager,
                vfs: vfs_ref,
                asset_manager: &mut render.asset_manager,
                render_state: &render.render_state,
                cursor_lock_out: &mut self.pending_cursor_lock,
            };
            let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
                vfs_ref
                    .and_then(|v| v.read_bytes(path).ok())
                    .or_else(|| std::fs::read(path).ok())
            };
            self.script_manager.step_variable_frame(
                &mut ScriptTickInputs {
                    world: &mut core.world,
                    physics: Some(&mut self.physics_world),
                    input: Some(&core.input),
                    event_bus: &mut core.event_bus,
                    platform: Some(&mut platform),
                },
                &mut loader,
                core.time.delta_time,
            );
            self.last_script_debug_lines = self.script_manager.take_debug_line_vertices();
        }
        if !self.animator_pipeline.assets.montages().is_empty()
            || core
                .world
                .query::<&ae_plugin_api::Animator>()
                .iter()
                .next()
                .is_some()
        {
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
    }

    /// Updates spatial 3D audio listener and source positions for the current frame.
    pub fn update_audio(&mut self, world: &World, event_bus: &DynamicEventBus, camera: &Camera) {
        let is_audio_enabled = event_bus.is_module_enabled(EngineModule::Audio);
        let cam_pos = ae_audio::Vec3::new(camera.position.x, camera.position.y, camera.position.z);
        let right = camera.get_right();
        let cam_right = ae_audio::Vec3::new(right.x, right.y, right.z);
        self.audio_manager
            .update(world, cam_pos, cam_right, is_audio_enabled);
    }

    /// Resets transient HUD, state machine, and Rapier poses when switching Edit ↔ Play modes.
    pub fn reset_for_mode_transition(&mut self, world: &mut World, asset_manager: &AssetManager) {
        self.script_manager.reset_for_mode_transition();
        self.animator_pipeline.reset_for_mode_transition();
        self.editor_paused = false;
        self.last_script_debug_lines.clear();
        self.pending_cursor_lock = None;
        self.in_game_hud.reset(world);
        self.state_manager = StateManager::new();
        self.physics_world.sync_ecs_to_physics(world, |handle| {
            asset_manager
                .get_physics_mesh_data(handle)
                .map(|(v, i)| (v.as_slice(), i.as_slice()))
        });
        self.physics_world.reset_simulation_poses(world);
        clear_transform_dirty(world);
        self.physics_sync_dirty = false;
    }

    /// Runs `f` with active `ScriptManager`, full `ScriptTickInputs`, and active VFS provider,
    /// keeping `AppScriptPlatformExecutor` wiring encapsulated inside one single helper.
    pub(crate) fn with_script_runtime<R>(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        f: impl FnOnce(&mut ScriptManager, &mut ScriptTickInputs<'_>, Option<&dyn VfsProvider>) -> R,
    ) -> R {
        let vfs_ref = self.active_vfs.as_deref();
        let mut platform = AppScriptPlatformExecutor {
            audio_manager: &mut self.audio_manager,
            vfs: vfs_ref,
            asset_manager: &mut render.asset_manager,
            render_state: &render.render_state,
            cursor_lock_out: &mut self.pending_cursor_lock,
        };
        let mut inputs = ScriptTickInputs {
            world: &mut core.world,
            physics: Some(&mut self.physics_world),
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: Some(&mut platform),
        };
        f(&mut self.script_manager, &mut inputs, vfs_ref)
    }

    /// Reads raw bytes for `path` from the active VFS provider or disk workspace fallback.
    pub(crate) fn read_vfs_or_disk_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.active_vfs
            .as_deref()
            .and_then(|v| v.read_bytes(path).ok())
            .or_else(|| std::fs::read(path).ok())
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
        })?;
        update_hierarchy_transforms(&mut core.world);
        self.physics_sync_dirty = true;
        Ok(result)
    }
}

struct AppScriptPlatformExecutor<'a> {
    audio_manager: &'a mut AudioManager,
    vfs: Option<&'a dyn VfsProvider>,
    asset_manager: &'a mut AssetManager,
    render_state: &'a RenderState,
    cursor_lock_out: &'a mut Option<bool>,
}

impl ScriptPlatformExecutor for AppScriptPlatformExecutor<'_> {
    fn spawn_prefab(
        &mut self,
        world: &mut World,
        reserved_root: Entity,
        path: &str,
        position: [f32; 3],
    ) -> Result<(), String> {
        let bytes = self
            .vfs
            .and_then(|v| v.read_bytes(path).ok())
            .or_else(|| std::fs::read(path).ok())
            .ok_or_else(|| format!("Failed to read prefab '{path}'"))?;
        let prefab = Prefab::from_bytes(&bytes)?;
        let root_ent = prefab.instantiate_with_root(
            world,
            Some(Position::new(position[0], position[1], position[2])),
            Some(reserved_root),
        );
        let binding = world
            .get_cloned::<ae_world::SceneAssetBinding>(root_ent)
            .ok();
        if let Some(ref b) = binding {
            bind_entity_assets_from_binding(
                world,
                self.render_state,
                self.asset_manager,
                self.vfs,
                root_ent,
                b,
            );
        }
        update_hierarchy_transforms(world);
        Ok(())
    }

    fn play_audio(&mut self, clip_path: &str, volume: f32, pitch: f32) {
        let _ = self.audio_manager.play_one_shot(clip_path, volume, pitch);
    }

    fn set_cursor_locked(&mut self, locked: bool) {
        *self.cursor_lock_out = Some(locked);
    }
}

/// Synchronizes hierarchy transforms, 3D spatial partitioning, and Rapier physics poses for
/// all entities in `world`, then clears consumed `TransformDirty` markers across all entities.
///
/// Enforces exact dependency ordering: `update_hierarchy_transforms` produces fresh
/// `GlobalTransform` matrices -> `SpatialGrid::sync` updates spatial cells using current world
/// bounds and dirty/parent flags -> `PhysicsWorld::sync_ecs_to_physics` updates rigid bodies
/// and colliders -> `clear_transform_dirty` removes consumed dirty markers from both physics
/// and non-physics entities alike.
pub fn sync_world_transforms_and_physics(
    world: &mut World,
    spatial_grid: &mut SpatialGrid,
    asset_manager: &AssetManager,
    is_2d: bool,
    physics_world: &mut PhysicsWorld,
) {
    update_hierarchy_transforms(world);
    if !is_2d {
        spatial_grid.sync(world);
    }
    physics_world.sync_ecs_to_physics(world, |handle| {
        asset_manager
            .get_physics_mesh_data(handle)
            .map(|(v, i)| (v.as_slice(), i.as_slice()))
    });
    clear_transform_dirty(world);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pause_transition_state_queries() {
        assert!(!PauseTransition::Unchanged { is_paused: false }.is_paused());
        assert!(PauseTransition::Unchanged { is_paused: true }.is_paused());
        assert!(PauseTransition::EnteredPause.is_paused());
        assert!(!PauseTransition::ExitedPause.is_paused());
    }

    #[test]
    fn test_sync_world_transforms_and_physics_clears_reparent_dirty_on_non_physics_and_shape_entities()
     {
        use ae_plugin_api::{
            GlobalTransform, Position, Rotation, Scale, Shape, SpriteId, TransformDirty,
        };
        use ae_renderer::asset::AssetStorage;

        let mut tex_handles = AssetStorage::<()>::new();
        let tex_h = tex_handles.insert(());

        let mut world = World::new();
        let gate = world.spawn((
            Position::new(15.0, 2.0, -25.0),
            Rotation::identity(),
            Scale::one(),
            Shape::Cube,
        ));
        let emblem = world.spawn((
            Position::new(15.0, 3.0, -25.0),
            Rotation::identity(),
            Scale::one(),
            SpriteId(tex_h),
        ));

        assert!(ae_transform::parent_entity_keep_world_transform(
            &mut world, emblem, gate
        ));
        assert!(world.has::<TransformDirty>(gate));
        assert!(world.has::<TransformDirty>(emblem));

        let mut grid = SpatialGrid::new(10.0);
        let assets = AssetManager::new();
        let mut physics = PhysicsWorld::new();

        sync_world_transforms_and_physics(&mut world, &mut grid, &assets, false, &mut physics);

        assert!(!world.has::<TransformDirty>(gate));
        assert!(!world.has::<TransformDirty>(emblem));
        let emblem_gt = world
            .get_copied::<GlobalTransform>(emblem)
            .expect("emblem GlobalTransform must exist");
        assert!((emblem_gt.0.w.x - 15.0).abs() < 1e-4);
        assert!((emblem_gt.0.w.y - 3.0).abs() < 1e-4);
        assert!((emblem_gt.0.w.z + 25.0).abs() < 1e-4);
        assert_eq!(grid.entity_to_cell.get(&emblem), Some(&(1, 0, -3)));

        // Negative boundary: 2D sync skips 3D spatial grid population while still clearing dirty flags.
        let _ = world.insert_one(emblem, TransformDirty);
        let mut grid_2d = SpatialGrid::new(10.0);
        sync_world_transforms_and_physics(&mut world, &mut grid_2d, &assets, true, &mut physics);
        assert!(!world.has::<TransformDirty>(emblem));
        assert!(grid_2d.cells.is_empty());
    }

    #[test]
    fn test_editor_pause_and_step_single_frame_lock_semantics() {
        let mut sim = SimulationHost::new(AudioManager::new(), None);
        assert!(!sim.is_simulation_paused());
        sim.set_editor_paused(true);
        assert!(sim.is_editor_paused());
        assert!(sim.is_simulation_paused());

        sim.set_editor_paused(false);
        assert!(!sim.is_simulation_paused());
        sim.reset_for_mode_transition(&mut World::new(), &AssetManager::new());
        assert!(!sim.is_editor_paused());
        assert!(sim.script_debug_lines().is_empty());
    }
}
