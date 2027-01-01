// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive [`SimulationHost`] container, fixed-step physics dispatcher, audio listener updates,
//! VFS script/prefab loading helpers, and Edit ↔ Play transition resets.

use super::audio_bridge::AudioScriptBridge;
use super::platform::sync_world_transforms_and_physics;
use super::sprite::SpriteScriptBridge;
use super::types::FixedStepTimings;
#[cfg(feature = "ui")]
use super::ui::UiRuntimeState;
#[cfg(all(feature = "scripting", feature = "ui"))]
use super::ui::UiScriptBridge;
use crate::animator_pipeline::AnimatorPipeline;
use crate::core_world::CoreWorld;
use crate::render_host::RenderHost;
use crate::simulation::{PlayerMovementParams, step_player_movement};
use ae_audio::AudioManager;
use ae_camera::Camera;
use ae_core::events::DynamicEventBus;
use ae_core::modules::EngineModule;
use ae_ecs::{Entity, EntityCommandBuffer, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{CameraRig, GameplayConfig};
use ae_renderer::asset::AssetManager;
use ae_scene::RuntimeStreamingManager;
use ae_scripting::{AnimatorScriptCommand, ScriptManager, ScriptTickInputs};
use ae_state::StateManager;
#[cfg(feature = "2d")]
use ae_transform::update_hierarchy_transforms;
use ae_transform::{
    HierarchyTransformScratch, clear_transform_dirty,
    integrate_unconstrained_velocities_with_scratch,
};
use ae_world::VfsProvider;
use std::sync::Arc;

/// Cohesive runtime simulation container uniting physics, audio, gameplay FSM, HUD, modular
/// scripting, and runtime chunk streaming.
pub struct SimulationHost {
    /// Rapier3D physics world and collider caches (`None` in pure 2D sessions).
    pub physics_world: Option<PhysicsWorld>,
    /// Isolated Rapier2D multi-world physics runtime state (`Mode2D` only).
    #[cfg(feature = "2d")]
    pub physics_2d: crate::physics_2d::Physics2DRuntimeState,
    /// Spatial 3D audio playback manager.
    pub audio_manager: AudioManager,
    /// Stack-based pushdown gameplay/pause state machine.
    pub state_manager: StateManager,
    /// Modular multi-language scripting host coordinator.
    pub script_manager: ScriptManager,
    /// Host bridge populating `SpriteReadCache`, non-blocking textures, and FIFO sprite commands.
    pub sprite_bridge: SpriteScriptBridge,
    /// Host bridge populating `LineReadCache`, FIFO line commands, and deferred model bakes.
    pub line_bridge: super::line::LineScriptBridge,
    /// Host bridge populating `AudioReadCache` and flushing FIFO runtime audio channel commands.
    pub audio_bridge: AudioScriptBridge,
    /// Runtime Play-session UI subsystems (`ViewModel`, `ScreenFlow`, themes, locales, focus, animations).
    #[cfg(feature = "ui")]
    pub ui_runtime: UiRuntimeState,
    /// Host bridge populating `UiReadCache`, flushing `UiScriptCommand`s, and dispatching `UiScriptEvent` hooks.
    #[cfg(all(feature = "scripting", feature = "ui"))]
    pub ui_bridge: UiScriptBridge,
    /// Runtime spatial chunk streamer (populated when a partitioned world is mounted).
    pub streaming: Option<RuntimeStreamingManager>,
    /// Multi-scene runtime lifecycle manager, session store, and transition executor.
    pub scene_manager: super::scene::SceneRuntimeManager,
    /// Strict 6-step animation simulation pipeline (eval, `rayon` merge, root motion, IK, hooks).
    pub animator_pipeline: AnimatorPipeline,
    /// Background `rayon` pre-decoder feeding 2D sprite clip textures without stalling Play entry.
    #[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
    pub(crate) anim_preloader: Option<crate::animator_pipeline::AnimatorTexturePreloader>,
    /// Active VFS backend used to load script bytes and prefabs requested by scripts.
    pub(crate) active_vfs: Option<Arc<dyn VfsProvider>>,
    /// Zero-copy shared `.aedata` cache preloaded on demand across scripting runtimes.
    pub script_data_cache: ae_world::ScriptDataCache,
    /// Editor Play-mode freeze lock allowing Pause + single-frame stepping without triggering
    /// the in-game pause menu stack (`StateManager`).
    pub(super) editor_paused: bool,
    /// Single-frame script debug wireframe vertices retained across paused inspection frames.
    pub(super) last_script_debug_lines: Vec<ae_gizmos::DebugLineVertex>,
    /// Pending window cursor lock transition requested from gameplay scripts.
    pub(super) pending_cursor_lock: Option<bool>,
    /// Deterministic unscaled camera shake state driven by combat-feel script commands.
    pub(super) camera_shake: ae_camera_controller::CameraShakeState,
    /// Dirty flag triggering lazy ECS->Rapier resync after structural world edits.
    pub physics_sync_dirty: bool,
    kcc_scratch: Vec<Entity>,
    transform_scratch: HierarchyTransformScratch,
}

#[cfg(feature = "ui")]
fn has_visible_ui_button(world: &World) -> bool {
    const MAX_DEPTH: usize = 64;
    for (ent, btn) in world.query::<(Entity, &ae_plugin_api::UiButton)>().iter() {
        if !btn.is_enabled {
            continue;
        }
        let mut cur = ent;
        let mut visible = true;
        let mut has_canvas = false;
        for _ in 0..MAX_DEPTH {
            if let Ok(el) = world.get_copied::<ae_plugin_api::UiElement>(cur)
                && !el.visible
            {
                visible = false;
                break;
            }
            if world.has::<ae_plugin_api::UiCanvas>(cur) {
                has_canvas = true;
                break;
            }
            match world.get_copied::<ae_plugin_api::Parent>(cur) {
                Ok(parent) if parent.0 != cur => cur = parent.0,
                _ => break,
            }
        }
        if visible && has_canvas {
            return true;
        }
    }
    false
}

impl SimulationHost {
    /// Creates a new [`SimulationHost`] with default subsystems and derives `active_vfs`
    /// automatically when `streaming` is present.
    ///
    /// Passing `enable_3d_physics = false` leaves [`Self::physics_world`] unallocated (`None`)
    /// for lightweight 2D-only execution.
    #[must_use]
    pub fn new(
        audio_manager: AudioManager,
        streaming: Option<RuntimeStreamingManager>,
        enable_3d_physics: bool,
    ) -> Self {
        let active_vfs = streaming.as_ref().map(|s| Arc::clone(s.vfs()));
        let mut host = Self {
            physics_world: enable_3d_physics.then(PhysicsWorld::new),
            #[cfg(feature = "2d")]
            physics_2d: crate::physics_2d::Physics2DRuntimeState::new(),
            audio_manager,
            state_manager: StateManager::new(),
            script_manager: ScriptManager::new(),
            sprite_bridge: SpriteScriptBridge::new(),
            line_bridge: super::line::LineScriptBridge::new(),
            audio_bridge: AudioScriptBridge::new(),
            #[cfg(feature = "ui")]
            ui_runtime: UiRuntimeState::new(),
            #[cfg(all(feature = "scripting", feature = "ui"))]
            ui_bridge: UiScriptBridge::new(),
            streaming,
            scene_manager: super::scene::SceneRuntimeManager::new(),
            animator_pipeline: {
                let mut pipeline = AnimatorPipeline::new();
                #[cfg(feature = "ui")]
                {
                    let anim_report = crate::animator_pipeline::load_animations_from_dir(
                        &mut pipeline.assets,
                        std::path::Path::new("Content/Animations"),
                    );
                    if anim_report.controllers_loaded > 0 || anim_report.clips_loaded > 0 {
                        log::info!(
                            "Loaded {} animator controller(s) and {} 2D clip(s) from Content/Animations",
                            anim_report.controllers_loaded,
                            anim_report.clips_loaded
                        );
                    }
                }
                pipeline
            },
            #[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
            anim_preloader: None,
            active_vfs,
            script_data_cache: ae_world::ScriptDataCache::new(),
            editor_paused: false,
            last_script_debug_lines: Vec::new(),
            pending_cursor_lock: None,
            camera_shake: ae_camera_controller::CameraShakeState::new(),
            physics_sync_dirty: false,
            kcc_scratch: Vec::new(),
            transform_scratch: HierarchyTransformScratch::default(),
        };
        #[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
        {
            host.anim_preloader = crate::animator_pipeline::AnimatorTexturePreloader::start(
                &mut host.animator_pipeline.assets,
            );
        }
        host
    }

    /// Uploads any background-decoded 2D sprite clip textures without blocking the UI thread.
    ///
    /// Called during Edit-mode frames so clicking Play encounters zero decode stall.
    #[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
    pub fn pump_anim_preloader(&mut self, render: &mut RenderHost) {
        if let Some(ref mut preloader) = self.anim_preloader {
            let _ = preloader.pump_ready(
                &mut self.animator_pipeline.assets,
                &render.render_state,
                &mut render.asset_manager,
                crate::animator_pipeline::AnimatorTexturePreloader::DEFAULT_PRELOAD_MAX_UPLOADS_PER_FRAME,
                crate::animator_pipeline::AnimatorTexturePreloader::DEFAULT_PRELOAD_BUDGET_PER_FRAME,
            );
            if !preloader.is_active() {
                self.anim_preloader = None;
            }
        }
    }

    /// Returns the active [`VfsProvider`] mounted on this simulation host, if any.
    #[inline]
    #[must_use]
    pub const fn active_vfs(&self) -> Option<&Arc<dyn VfsProvider>> {
        self.active_vfs.as_ref()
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
    ///
    /// When no active [`CameraRig`] is present in 3D mode, scenes exposing a visible interactive
    /// [`ae_plugin_api::UiButton`] keep the cursor unlocked so menus and HUD controls remain
    /// hoverable and clickable without locking out the pointer on frame 1.
    #[must_use]
    pub fn camera_wants_cursor_lock(&self, world: &World, is_2d: bool) -> bool {
        camera_wants_cursor_lock_for_world(world, is_2d)
    }

    /// Runs accumulated fixed-timestep physics and player/FSM stepping when `run_play_simulation`
    /// is active (draining accumulated steps otherwise to avoid spiral catch-up).
    pub fn step_fixed_physics(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
        run_play_simulation: bool,
    ) -> FixedStepTimings {
        #[cfg(feature = "2d")]
        if render.is_2d() {
            return self.step_fixed_physics_2d(core, &render.asset_manager, run_play_simulation);
        }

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

    /// Runs accumulated fixed-timestep 2D physics and `FixedUpdate` script scopes cleanly.
    #[cfg(feature = "2d")]
    pub fn step_fixed_physics_2d(
        &mut self,
        core: &mut CoreWorld,
        asset_manager: &ae_renderer::asset::AssetManager,
        run_play_simulation: bool,
    ) -> FixedStepTimings {
        let mut cmd_scratch = EntityCommandBuffer::new();
        let paused = self.is_simulation_paused();
        self.sprite_bridge.begin_script_scope(
            &core.world,
            asset_manager,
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
        let (physics_ms, fixed_script_ms, _outcome) = self.physics_2d.step_fixed_frame(
            core,
            &mut self.script_manager,
            &mut self.state_manager,
            run_play_simulation,
            paused,
            &mut cmd_scratch,
        );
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
        FixedStepTimings {
            physics_ms,
            fixed_script_ms,
        }
    }

    pub(super) fn run_single_fixed_physics_step(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
    ) -> FixedStepTimings {
        let default_gameplay = GameplayConfig::default();
        let is_2d = render.is_2d();

        #[cfg(feature = "2d")]
        if is_2d {
            let settings = self.physics_2d.settings_from_core(core);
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
            let mut cmd_scratch = EntityCommandBuffer::new();
            let vfs_ref = self.active_vfs.as_deref();
            let (physics_ms, fixed_script_ms) = {
                let audio_manager = &mut self.audio_manager;
                let asset_manager = &mut render.asset_manager;
                let render_state = &render.render_state;
                let pending_cursor_lock = &mut self.pending_cursor_lock;
                self.physics_2d.step_single_fixed_2d_with_scripts(
                    core,
                    &settings,
                    &mut self.script_manager,
                    &mut self.state_manager,
                    &mut cmd_scratch,
                    |mgr, world, input, event_bus, dt| {
                        let mut platform = super::platform::AppScriptPlatformExecutor {
                            audio_manager,
                            vfs: vfs_ref,
                            asset_manager,
                            render_state,
                            cursor_lock_out: pending_cursor_lock,
                        };
                        let mut inputs = ae_scripting::ScriptTickInputs {
                            world,
                            physics: None,
                            input,
                            event_bus,
                            platform: Some(&mut platform),
                        };
                        mgr.step_fixed_update(&mut inputs, dt);
                    },
                )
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
            self.physics_2d
                .worlds
                .main_mut()
                .sync_physics_to_ecs(&mut core.world, 1.0, 0.0);
            return FixedStepTimings {
                physics_ms,
                fixed_script_ms,
            };
        }

        let physics_t0 = std::time::Instant::now();
        let physics_world = self.physics_world.get_or_insert_with(PhysicsWorld::new);
        self.animator_pipeline.record_pre_fixed_step(&core.world);
        self.animator_pipeline.consume_fixed_root_motion(
            &mut core.world,
            physics_world,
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
            physics_world,
            camera: &render.camera,
            is_2d,
            dt: core.time.fixed_time_step,
            config: gameplay_cfg,
            kcc_scratch: &mut self.kcc_scratch,
        });
        physics_world.step(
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
        {
            let vfs_ref = self.active_vfs.as_deref();
            let mut platform = super::platform::AppScriptPlatformExecutor {
                audio_manager: &mut self.audio_manager,
                vfs: vfs_ref,
                asset_manager: &mut render.asset_manager,
                render_state: &render.render_state,
                cursor_lock_out: &mut self.pending_cursor_lock,
            };
            self.script_manager.step_fixed_update(
                &mut ScriptTickInputs {
                    world: &mut core.world,
                    physics: self.physics_world.as_mut(),
                    input: Some(&core.input),
                    event_bus: &mut core.event_bus,
                    platform: Some(&mut platform),
                },
                core.time.fixed_time_step,
            );
        }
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
            false,
        );
        self.line_bridge
            .end_script_scope(&mut core.world, &mut self.script_manager);
        let fixed_anim_cmds = self
            .script_manager
            .drain_extension_commands::<AnimatorScriptCommand>();
        self.animator_pipeline
            .apply_script_commands(&mut core.world, &fixed_anim_cmds);
        self.script_manager.clear_frame_shadows();
        let fixed_script_ms = script_t0.elapsed().as_secs_f32() * 1000.0;

        FixedStepTimings {
            physics_ms,
            fixed_script_ms,
        }
    }
}

impl SimulationHost {
    /// Ensures 3D `PhysicsWorld` and `SpatialGrid` are provisioned and synchronizes ECS transforms
    /// and 3D physics colliders (used by `Mode3D` scenes and MCP edits).
    pub fn sync_world_transforms_3d(&mut self, world: &mut World, render: &mut RenderHost) {
        let physics_world = self.physics_world.get_or_insert_with(PhysicsWorld::new);
        let _ = render.ensure_spatial_grid();
        sync_world_transforms_and_physics(
            world,
            render.spatial_grid.as_mut(),
            &render.asset_manager,
            false,
            Some(physics_world),
        );
    }

    /// Performs lazy ECS-to-Rapier synchronization when [`Self::physics_sync_dirty`] is set,
    /// updating hierarchy transforms and spatial partitioning before clearing `TransformDirty`.
    pub fn sync_dirty_physics(&mut self, world: &mut World, render: &mut RenderHost) {
        if !self.physics_sync_dirty {
            return;
        }
        self.physics_sync_dirty = false;
        let is_2d = render.is_2d();
        #[cfg(feature = "2d")]
        if is_2d {
            update_hierarchy_transforms(world);
            self.physics_2d.sync_dirty_edit(world);
            clear_transform_dirty(world);
            return;
        }
        if !is_2d {
            self.sync_world_transforms_3d(world, render);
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

    /// Flushes queued scene transition commands and advances in-flight async preloads/uploads
    /// using the canonical end-of-frame lifecycle order.
    ///
    /// Takes an O(1), zero-allocation early exit when no scene work is pending.
    pub fn flush_scene_transitions<F>(
        &mut self,
        world: &mut World,
        resources: Option<&mut ae_core::Resources>,
        render: &mut RenderHost,
        on_event: &mut F,
    ) -> super::scene::SceneFlushReport
    where
        F: FnMut(
            &mut super::scene::SceneRuntimeManager,
            &mut World,
            &mut ae_scripting::ExtensionReadRegistry,
            super::scene::SceneLifecycleEvent,
        ),
    {
        if !self.scene_manager.has_pending_work() {
            return super::scene::SceneFlushReport::default();
        }
        let mut ctx = super::scene::SceneFlushContext {
            world,
            render,
            resources,
            physics_world: self.physics_world.as_mut(),
            #[cfg(feature = "2d")]
            physics_2d: Some(&mut self.physics_2d),
            audio_manager: &mut self.audio_manager,
            audio_bridge: &mut self.audio_bridge,
            line_bridge: &mut self.line_bridge,
            #[cfg(feature = "ui")]
            ui_runtime: &mut self.ui_runtime,
        };
        let report = super::scene::flush_scene_transitions(
            &mut self.scene_manager,
            &mut ctx,
            self.script_manager.extensions_mut(),
            on_event,
        );
        if report.scenes_activated > 0 || report.scenes_unloaded > 0 {
            self.physics_sync_dirty = true;
        }
        report
    }

    /// Resets transient HUD, state machine, and Rapier poses when switching Edit ↔ Play modes.
    pub fn reset_for_mode_transition(&mut self, world: &mut World, asset_manager: &AssetManager) {
        self.audio_bridge.reset(
            &mut self.audio_manager,
            self.script_manager.extensions_mut(),
        );
        self.sprite_bridge
            .reset(self.script_manager.extensions_mut());
        self.line_bridge.reset(self.script_manager.extensions_mut());
        #[cfg(all(feature = "scripting", feature = "ui"))]
        self.ui_bridge
            .reset(&mut self.ui_runtime, self.script_manager.extensions_mut());
        #[cfg(all(feature = "ui", not(feature = "scripting")))]
        self.ui_runtime.reset();
        self.script_manager.reset_for_mode_transition();
        if self.scene_manager.active_scene().is_valid() {
            self.sync_scene_read_cache();
        }
        self.animator_pipeline.reset_for_mode_transition();
        self.editor_paused = false;
        self.last_script_debug_lines.clear();
        self.pending_cursor_lock = None;
        self.camera_shake.reset();
        self.state_manager = StateManager::new();
        if let Some(ref mut pw) = self.physics_world {
            pw.sync_ecs_to_physics(world, |handle| {
                asset_manager
                    .get_physics_mesh_data(handle)
                    .map(|(v, i)| (v.as_slice(), i.as_slice()))
            });
            pw.reset_simulation_poses(world);
        }
        #[cfg(feature = "2d")]
        self.physics_2d
            .reset_for_mode_transition(world, self.script_manager.extensions_mut());
        clear_transform_dirty(world);
        self.physics_sync_dirty = false;
    }

    /// Reads raw bytes for `path` from the active VFS provider or disk workspace fallback.
    pub(crate) fn read_vfs_or_disk_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.active_vfs
            .as_deref()
            .and_then(|v| v.read_bytes(path).ok())
            .or_else(|| std::fs::read(path).ok())
    }
}

fn camera_wants_cursor_lock_for_world(world: &World, is_2d: bool) -> bool {
    for (_, rig) in world.query::<(Entity, &CameraRig)>().iter() {
        if rig.is_active {
            return rig.lock_cursor;
        }
    }
    #[cfg(feature = "ui")]
    if !is_2d && has_visible_ui_button(world) {
        return false;
    }
    !is_2d
}

#[cfg(all(test, feature = "ui"))]
mod cursor_lock_tests {
    use super::*;
    use ae_plugin_api::{Parent, UiAnchor, UiButton, UiCanvas, UiElement};

    #[test]
    fn camera_wants_cursor_lock_unlocks_only_for_visible_enabled_ui_buttons() {
        let mut world = World::new();
        assert!(camera_wants_cursor_lock_for_world(&world, false));
        assert!(!camera_wants_cursor_lock_for_world(&world, true));

        let canvas = world.spawn((UiCanvas::default(),));
        let mut panel_el = UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [200.0, 100.0]);
        panel_el.visible = false;
        let hidden_panel = world.spawn((Parent(canvas), panel_el));
        let hidden_btn = world.spawn((
            Parent(hidden_panel),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [100.0, 40.0]),
            UiButton::new("Hidden"),
        ));
        assert!(
            camera_wants_cursor_lock_for_world(&world, false),
            "Hidden UI buttons must not suppress 3D mouselook cursor lock"
        );

        let _ = world.mutate::<UiElement, _>(hidden_panel, |el| el.visible = true);
        assert!(
            !camera_wants_cursor_lock_for_world(&world, false),
            "Visible enabled UI buttons must keep 3D Play cursor unlocked"
        );

        let _ = world.mutate::<UiButton, _>(hidden_btn, |b| b.is_enabled = false);
        assert!(camera_wants_cursor_lock_for_world(&world, false));

        let _ = world.mutate::<UiButton, _>(hidden_btn, |b| b.is_enabled = true);
        world.spawn((CameraRig {
            is_active: true,
            lock_cursor: true,
            ..Default::default()
        },));
        assert!(
            camera_wants_cursor_lock_for_world(&world, false),
            "Explicit active CameraRig lock_cursor must take precedence"
        );
    }
}
