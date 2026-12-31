// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `Mode2D` runtime physics state, fixed-timestep + `max_steps_per_frame` orchestration, render
//! interpolation synchronization, and script `ExtensionReadRegistry` / `ExtensionCommandQueue` bridges.

use super::command_map::sync_ecs_and_map_command;
use super::queries::Physics2DQueryContainer;
use crate::core_world::CoreWorld;
use ae_2d::physics::{
    Physics2DWorld, PhysicsWorld2DId, PhysicsWorld2DSet, StepAccumulationOutcome2D,
};
use ae_core::events::DynamicEventBus;
use ae_core::modules::EngineModule;
use ae_ecs::Entity;
use ae_physics::glam::Vec2;
use ae_plugin_api::{
    CharacterController2D, Collider2D, CollisionEnter2D, CollisionExit2D, CollisionStay2D,
    ContactForce2D, Joint2D, JointBroken2D, JointKind2D, Physics2DSettings,
    PhysicsSimulationMode2D, TriggerEnter2D, TriggerExit2D, TriggerStay2D,
};
use ae_scripting::{
    ExtensionReadRegistry, Physics2DBodySnapshot, Physics2DColliderSnapshot, Physics2DReadCache,
    Physics2DScriptCommand, ScriptManager,
};
use std::sync::Arc;

/// Cohesive `Mode2D` Rapier2D runtime state owned by [`crate::SimulationHost`].
///
/// Strictly isolated from 3D `PhysicsWorld` and allocates zero query copies when stepping.
pub struct Physics2DRuntimeState {
    /// Multi-world 2D physics container (`PhysicsWorld2DId::MAIN` + optional secondary worlds).
    pub worlds: PhysicsWorld2DSet,
    query_container: Arc<Physics2DQueryContainer>,
    last_settings: Physics2DSettings,
    record_debug_rays: bool,
    kcc_move_scratch: Vec<Entity>,
    stay_col_scratch: Vec<u64>,
    stay_trig_scratch: Vec<u64>,
}

impl Default for Physics2DRuntimeState {
    fn default() -> Self {
        Self::new()
    }
}

impl Physics2DRuntimeState {
    /// Constructs a new `Mode2D` runtime host initialized with default gravity.
    #[must_use]
    pub fn new() -> Self {
        Self {
            worlds: PhysicsWorld2DSet::default(),
            query_container: Arc::new(Physics2DQueryContainer::default()),
            last_settings: Physics2DSettings::default(),
            record_debug_rays: false,
            kcc_move_scratch: Vec::new(),
            stay_col_scratch: Vec::new(),
            stay_trig_scratch: Vec::new(),
        }
    }

    /// Enables or disables recording of script spatial ray/cast traces into `Physics2DWorld::debug_rays`.
    pub const fn set_record_debug_rays(&mut self, enabled: bool) {
        self.record_debug_rays = enabled;
    }

    /// Extracts an authoritative `curr_isometry` debug snapshot from the main 2D physics world.
    pub fn extract_debug_snapshot(
        &self,
        options: &ae_2d::physics::Physics2DDebugOptions,
        out: &mut ae_2d::physics::Physics2DDebugSnapshot,
    ) {
        ae_2d::physics::extract_debug_snapshot_2d(self.worlds.main(), options, out);
    }

    /// Updates cached `Physics2DSettings` directly from ECS [`ae_core::Resources`].
    pub fn refresh_settings(&mut self, resources: &ae_core::Resources) {
        if let Some(s) = resources.get::<Physics2DSettings>()
            && *s != self.last_settings
        {
            self.last_settings = s.clone();
        }
    }

    /// Reads active [`Physics2DSettings`] from ECS resources, falling back to last known/default.
    #[must_use]
    pub fn settings_from_core(&mut self, core: &CoreWorld) -> Physics2DSettings {
        self.refresh_settings(&core.resources);
        self.last_settings.clone()
    }

    /// Rebuilds the primary 2D world cleanly when switching Edit ↔ Play modes.
    pub fn reset_for_mode_transition(
        &mut self,
        world: &mut ae_ecs::World,
        extensions: &mut ExtensionReadRegistry,
    ) {
        let settings = &self.last_settings;
        let gravity = Vec2::new(settings.gravity[0], settings.gravity[1]);
        let mut fresh = Physics2DWorld::new(gravity);
        fresh.sync_ecs(world, settings);
        fresh.drain_physics_events_to_bus(&mut DynamicEventBus::new());
        self.worlds.replace_world(PhysicsWorld2DId::MAIN, fresh);
        let cache = extensions.get_or_default_mut::<Physics2DReadCache>();
        cache.clear_bodies();
        cache.set_query_backend(None);
    }

    /// Incrementally removes rigid bodies, colliders, joints, and caches belonging to `despawned`
    /// entities across **all** 2D physics worlds (`MAIN` and any secondary worlds) without
    /// disturbing other loaded additive scenes.
    pub fn remove_despawned_entities(&mut self, despawned: &[Entity]) -> usize {
        self.worlds.remove_despawned_entities_all(despawned)
    }

    /// Authoritatively updates 2D gravity on `MAIN`, cached [`Self::last_settings`], and optional
    /// ECS `Resources<Physics2DSettings>` so subsequent `sync_ecs`/`step_ecs` ticks never revert it.
    pub fn set_gravity(&mut self, gravity: [f32; 2], resources: Option<&mut ae_core::Resources>) {
        if !gravity[0].is_finite() || !gravity[1].is_finite() {
            return;
        }
        self.last_settings.gravity = gravity;
        self.worlds.main_mut().gravity = Vec2::from_array(gravity);
        if let Some(res) = resources {
            if let Some(settings) = res.get_mut::<Physics2DSettings>() {
                settings.gravity = gravity;
            } else {
                res.insert(self.last_settings.clone());
            }
        }
    }

    /// Returns the authoritative main-world 2D gravity vector in world units/s².
    #[inline]
    #[must_use]
    pub const fn gravity(&self) -> [f32; 2] {
        self.last_settings.gravity
    }

    /// Synchronizes Edit-mode structural or transform edits onto Rapier2D + BVH caches.
    pub fn sync_dirty_edit(&mut self, world: &mut ae_ecs::World) {
        let settings = &self.last_settings;
        let main = self.worlds.main_mut();
        main.sync_ecs(world, settings);
        main.prepare_queries(world, settings);
    }

    /// Refreshes [`Physics2DReadCache`] inside `extensions` from authoritative 2D Rapier & ECS state.
    pub fn populate_read_cache(&self, world: &ae_ecs::World, cache: &mut Physics2DReadCache) {
        cache.clear_bodies();
        let main = self.worlds.main();
        for (&entity_bits, &rb_handle) in &main.ecs_sync.entity_to_body {
            let Some(rb) = main.rigid_body_set.get(rb_handle) else {
                continue;
            };
            let mut snap = Physics2DBodySnapshot {
                has_rigid_body: true,
                position: [rb.translation().x, rb.translation().y],
                angle_rad: rb.rotation().angle(),
                linear_velocity: [rb.linvel().x, rb.linvel().y],
                angular_velocity: rb.angvel(),
                is_sleeping: rb.is_sleeping(),
                simulated: rb.is_enabled(),
                gravity_scale: rb.gravity_scale(),
                ..Physics2DBodySnapshot::default()
            };
            if let Some(ent) = Entity::from_bits(entity_bits) {
                enrich_snapshot_from_ecs(world, ent, &mut snap);
            }
            cache.push_snapshot_unsorted(entity_bits, snap);
        }

        // Also mirror pure-ECS KCC or Joint entities without a registered rigid-body handle.
        for (ent, kcc) in world.query::<(Entity, &CharacterController2D)>().iter() {
            let bits = ent.to_bits().get();
            if main.ecs_sync.entity_to_body.contains_key(&bits) {
                continue;
            }
            let mut snap = Physics2DBodySnapshot {
                has_rigid_body: false,
                is_grounded: kcc.is_grounded,
                ceiling_blocked: kcc.ceiling_blocked,
                time_since_grounded: kcc.time_since_grounded,
                ..Physics2DBodySnapshot::default()
            };
            enrich_snapshot_from_ecs(world, ent, &mut snap);
            cache.push_snapshot_unsorted(bits, snap);
        }

        for (ent, col) in world.query::<(Entity, &Collider2D)>().iter() {
            cache.push_collider_unsorted(
                ent.to_bits().get(),
                Physics2DColliderSnapshot {
                    enabled: col.enabled,
                    size: col.shape.planar_size(),
                    offset: col.offset,
                },
            );
        }

        cache.set_dynamic_joint_epoch(
            main.ecs_sync.joints.dynamic_joint_epoch,
            main.ecs_sync.joints.epoch_wrapped,
        );
        for &((owner_bits, slot_token), _) in &main.ecs_sync.joints.dynamic_joints {
            cache.push_dynamic_joint_unsorted(owner_bits, slot_token);
        }
        cache.finish_populate();
    }

    /// Mounts the temporary `O(1)` spatial query bridge in `extensions` prior to script execution.
    pub fn begin_script_scope(
        &mut self,
        world: &ae_ecs::World,
        settings: &Physics2DSettings,
        script_manager: &mut ScriptManager,
    ) {
        let cache = script_manager
            .extensions_mut()
            .get_or_default_mut::<Physics2DReadCache>();
        self.populate_read_cache(world, cache);
        if let Some(container) = Arc::get_mut(&mut self.query_container) {
            core::mem::swap(&mut container.world, self.worlds.main_mut());
            container.settings = settings.clone();
            container.record_debug_rays = self.record_debug_rays;
            if let Ok(mut buf) = container.recorded_rays.lock() {
                buf.clear();
            }
            cache.set_query_backend(Some(Arc::clone(&self.query_container) as Arc<_>));
        }
    }

    /// Unmounts the query bridge and drains/applies any queued [`Physics2DScriptCommand`] packets
    /// in strict FIFO order.
    pub fn end_script_scope(
        &mut self,
        world: &mut ae_ecs::World,
        settings: &Physics2DSettings,
        event_bus: &mut DynamicEventBus,
        step_dt: f32,
        script_manager: &mut ScriptManager,
    ) {
        if let Some(cache) = script_manager
            .extensions_mut()
            .get_mut::<Physics2DReadCache>()
        {
            cache.set_query_backend(None);
        }
        if let Some(container) = Arc::get_mut(&mut self.query_container) {
            core::mem::swap(&mut container.world, self.worlds.main_mut());
            if let Ok(mut buf) = container.recorded_rays.lock() {
                let main = self.worlds.main_mut();
                for ray in buf.drain(..) {
                    main.record_debug_ray(ray);
                }
            }
        }

        self.flush_script_commands(world, settings, event_bus, step_dt, script_manager);
        script_manager.clear_frame_shadows();
    }

    /// Drains queued [`Physics2DScriptCommand`] packets in strict FIFO order and refreshes
    /// [`Physics2DReadCache`] without swapping the scoped spatial query container.
    ///
    /// Safe to invoke after out-of-band script scopes such as scene-transition `on_start` hooks
    /// where [`Self::begin_script_scope`] was not mounted.
    pub fn flush_script_commands(
        &mut self,
        world: &mut ae_ecs::World,
        settings: &Physics2DSettings,
        event_bus: &mut DynamicEventBus,
        step_dt: f32,
        script_manager: &mut ScriptManager,
    ) {
        let cmds = script_manager.drain_extension_commands::<Physics2DScriptCommand>();
        if !cmds.is_empty() {
            self.apply_script_commands(world, settings, event_bus, step_dt, &cmds);
            let cache = script_manager
                .extensions_mut()
                .get_or_default_mut::<Physics2DReadCache>();
            self.populate_read_cache(world, cache);
        }
    }

    /// Applies drained script FIFO [`Physics2DScriptCommand`] packets onto the active 2D world,
    /// keeping ECS components (`Joint2D::Target`, `RigidBody2D::simulated`) consistent for future syncs.
    pub fn apply_script_commands(
        &mut self,
        world: &mut ae_ecs::World,
        settings: &Physics2DSettings,
        event_bus: &mut DynamicEventBus,
        step_dt: f32,
        cmds: &[Physics2DScriptCommand],
    ) {
        let mut need_flush = false;
        let kcc_dt = if step_dt.is_finite() && step_dt > 0.0 {
            step_dt
        } else {
            1.0 / 60.0
        };

        for &cmd in cmds {
            match cmd {
                Physics2DScriptCommand::MoveCharacter2D {
                    entity_bits,
                    desired,
                } => {
                    if let Some(entity) = Entity::from_bits(entity_bits) {
                        if need_flush {
                            self.worlds
                                .main_mut()
                                .flush_commands(settings.auto_sync_transforms);
                            need_flush = false;
                        }
                        self.worlds.main_mut().move_character_2d(
                            world,
                            entity,
                            Vec2::new(desired[0], desired[1]),
                            kcc_dt,
                        );
                    }
                }
                Physics2DScriptCommand::StepManual2D { dt } => {
                    if need_flush {
                        self.worlds
                            .main_mut()
                            .flush_commands(settings.auto_sync_transforms);
                        need_flush = false;
                    }
                    if self
                        .worlds
                        .step_manual(PhysicsWorld2DId::MAIN, world, settings, dt)
                    {
                        self.worlds
                            .main_mut()
                            .drain_physics_events_to_bus(event_bus);
                    }
                }
                other => {
                    if let Some(mapped) =
                        sync_ecs_and_map_command(world, self.worlds.main(), &other)
                    {
                        self.worlds
                            .main_mut()
                            .ecs_sync
                            .command_queue
                            .push_back(mapped);
                        need_flush = true;
                    }
                }
            }
        }

        if need_flush {
            self.worlds
                .main_mut()
                .flush_commands(settings.auto_sync_transforms);
        }
    }

    /// Executes accumulated `Mode2D` fixed physics steps bounded by `settings.max_steps_per_frame`,
    /// forwarding 2D collision/trigger/joint-break events, running `FixedUpdate` scripts inside an
    /// active 2D query scope, and applying render interpolation (`Interpolate`/`Extrapolate`).
    pub fn step_fixed_frame(
        &mut self,
        core: &mut CoreWorld,
        script_manager: &mut ScriptManager,
        state_manager: &mut ae_state::StateManager,
        run_play_simulation: bool,
        is_paused: bool,
        kcc_scratch: &mut ae_ecs::EntityCommandBuffer,
    ) -> (f32, f32, StepAccumulationOutcome2D) {
        let physics_enabled = core.event_bus.is_module_enabled(EngineModule::Physics);
        if !physics_enabled {
            while core.time.consume_fixed_step() {}
            return (0.0, 0.0, StepAccumulationOutcome2D::default());
        }

        let settings = self.settings_from_core(core);
        if matches!(
            settings.simulation_mode,
            PhysicsSimulationMode2D::ScriptManual
        ) {
            while core.time.consume_fixed_step() {}
            let fixed_dt = core.time.fixed_time_step.max(1e-6);
            let alpha = (core.time.accumulator / fixed_dt).clamp(0.0, 1.0);
            return (
                0.0,
                0.0,
                StepAccumulationOutcome2D {
                    steps_executed: 0,
                    render_alpha: alpha,
                    extrapolate_dt: core.time.accumulator.max(0.0),
                    capped_by_max_steps: false,
                },
            );
        }

        let max_steps = settings.max_steps_per_frame.max(1);
        let mut physics_ms = 0.0f32;
        let mut fixed_script_ms = 0.0f32;
        let mut steps_executed = 0u32;

        while core.time.consume_fixed_step() {
            if !run_play_simulation || is_paused {
                continue;
            }
            let (step_p_ms, step_s_ms) = self.step_single_fixed_2d(
                core,
                &settings,
                script_manager,
                state_manager,
                kcc_scratch,
            );
            physics_ms += step_p_ms;
            fixed_script_ms += step_s_ms;

            steps_executed += 1;
            if steps_executed >= max_steps {
                let backlog_discarded = core.time.consume_fixed_step();
                while core.time.consume_fixed_step() {}
                let fixed_dt = core.time.fixed_time_step.max(1e-6);
                let alpha = (core.time.accumulator / fixed_dt).clamp(0.0, 1.0);
                if run_play_simulation && !is_paused {
                    self.worlds.main_mut().sync_physics_to_ecs(
                        &mut core.world,
                        alpha,
                        core.time.accumulator.max(0.0),
                    );
                }
                return (
                    physics_ms,
                    fixed_script_ms,
                    StepAccumulationOutcome2D {
                        steps_executed,
                        render_alpha: alpha,
                        extrapolate_dt: core.time.accumulator.max(0.0),
                        capped_by_max_steps: backlog_discarded,
                    },
                );
            }
        }

        let fixed_dt = core.time.fixed_time_step.max(1e-6);
        let alpha = (core.time.accumulator / fixed_dt).clamp(0.0, 1.0);
        let extrapolate_dt = core.time.accumulator.max(0.0);
        if run_play_simulation && !is_paused {
            self.worlds
                .main_mut()
                .sync_physics_to_ecs(&mut core.world, alpha, extrapolate_dt);
        }

        (
            physics_ms,
            fixed_script_ms,
            StepAccumulationOutcome2D {
                steps_executed,
                render_alpha: alpha,
                extrapolate_dt,
                capped_by_max_steps: false,
            },
        )
    }

    /// Executes one deterministic `Mode2D` fixed physics tick + `FixedUpdate` script wave.
    pub fn step_single_fixed_2d(
        &mut self,
        core: &mut CoreWorld,
        settings: &Physics2DSettings,
        script_manager: &mut ScriptManager,
        state_manager: &mut ae_state::StateManager,
        kcc_scratch: &mut ae_ecs::EntityCommandBuffer,
    ) -> (f32, f32) {
        self.step_single_fixed_2d_with_scripts(
            core,
            settings,
            script_manager,
            state_manager,
            kcc_scratch,
            |mgr, world, input, event_bus, dt| {
                let mut inputs = ae_scripting::ScriptTickInputs {
                    world,
                    physics: None,
                    input,
                    event_bus,
                    platform: None,
                };
                mgr.step_fixed_update(&mut inputs, dt);
            },
        )
    }

    /// Executes one deterministic `Mode2D` fixed physics tick delegating the `FixedUpdate`
    /// script wave to `run_scripts` so callers can attach runtime platform executors without
    /// coupling `physics_2d` to rendering/audio hosts.
    pub fn step_single_fixed_2d_with_scripts(
        &mut self,
        core: &mut CoreWorld,
        settings: &Physics2DSettings,
        script_manager: &mut ScriptManager,
        state_manager: &mut ae_state::StateManager,
        kcc_scratch: &mut ae_ecs::EntityCommandBuffer,
        run_scripts: impl FnOnce(
            &mut ScriptManager,
            &mut ae_ecs::World,
            Option<&ae_input::InputManager>,
            &mut DynamicEventBus,
            f32,
        ),
    ) -> (f32, f32) {
        let p_t0 = std::time::Instant::now();
        script_manager
            .collect_stay_subscriptions_2d(&mut self.stay_col_scratch, &mut self.stay_trig_scratch);
        {
            let main = self.worlds.main_mut();
            main.ecs_sync
                .set_script_stay_subscriptions(&self.stay_col_scratch, &self.stay_trig_scratch);
            main.tick_debug_rays();
            main.sync_ecs(&mut core.world, settings);
            super::player_movement::step_2d_player_movement(
                &core.input,
                &mut core.world,
                main,
                core.time.fixed_time_step,
                core.resources.get::<ae_plugin_api::GameplayConfig>(),
                &mut self.kcc_move_scratch,
            );
            main.step_ecs(&mut core.world, settings, core.time.fixed_time_step);
            main.drain_physics_events_to_bus(&mut core.event_bus);
        }
        let physics_ms = p_t0.elapsed().as_secs_f32() * 1000.0;
        self.worlds.main_mut().last_step_ms = physics_ms;

        let s_t0 = std::time::Instant::now();
        state_manager.fixed_update(
            &mut core.world,
            &mut core.event_bus,
            kcc_scratch,
            core.time.fixed_time_step,
        );
        kcc_scratch.apply(&mut core.world);
        script_manager.queue_physics_events_from_bus(&core.event_bus);

        let fixed_dt = core.time.fixed_time_step;
        self.begin_script_scope(&core.world, settings, script_manager);
        run_scripts(
            script_manager,
            &mut core.world,
            Some(&core.input),
            &mut core.event_bus,
            fixed_dt,
        );
        self.end_script_scope(
            &mut core.world,
            settings,
            &mut core.event_bus,
            fixed_dt,
            script_manager,
        );
        clear_2d_physics_bus_channels(&mut core.event_bus);
        let fixed_script_ms = s_t0.elapsed().as_secs_f32() * 1000.0;
        (physics_ms, fixed_script_ms)
    }
}

fn clear_2d_physics_bus_channels(bus: &mut DynamicEventBus) {
    bus.clear_channel::<CollisionEnter2D>();
    bus.clear_channel::<CollisionStay2D>();
    bus.clear_channel::<CollisionExit2D>();
    bus.clear_channel::<TriggerEnter2D>();
    bus.clear_channel::<TriggerStay2D>();
    bus.clear_channel::<TriggerExit2D>();
    bus.clear_channel::<ContactForce2D>();
    bus.clear_channel::<JointBroken2D>();
}

fn enrich_snapshot_from_ecs(
    world: &ae_ecs::World,
    entity: Entity,
    snap: &mut Physics2DBodySnapshot,
) {
    if let Ok(kcc) = world.get_copied::<CharacterController2D>(entity) {
        snap.is_grounded = kcc.is_grounded;
        snap.ceiling_blocked = kcc.ceiling_blocked;
        snap.time_since_grounded = kcc.time_since_grounded;
    }
    if let Ok(joint) = world.inspect::<Joint2D, _>(entity, |j| {
        let target = match j.kind {
            JointKind2D::Target { target, .. } if !j.broken => Some(target),
            _ => None,
        };
        (target, j.reaction_force, j.reaction_torque)
    }) {
        snap.target_joint_anchor = joint.0;
        snap.reaction_force = joint.1;
        snap.reaction_torque = joint.2;
    }
}
