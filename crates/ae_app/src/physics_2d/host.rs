// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `Mode2D` runtime physics state, fixed-timestep + `max_steps_per_frame` orchestration, render
//! interpolation synchronization, and script `ExtensionReadRegistry` / `ExtensionCommandQueue` bridges.

use super::queries::Physics2DQueryContainer;
use crate::core_world::CoreWorld;
use ae_2d::physics::{
    Physics2DWorld, PhysicsCommand2D, PhysicsWorld2DId, PhysicsWorld2DSet,
    StepAccumulationOutcome2D,
};
use ae_core::events::DynamicEventBus;
use ae_core::modules::EngineModule;
use ae_ecs::Entity;
use ae_physics::glam::Vec2;
use ae_plugin_api::{
    CharacterController2D, Collider2D, CollisionEnter2D, CollisionExit2D, CollisionStay2D,
    ContactForce2D, Joint2D, JointBroken2D, JointKind2D, Physics2DSettings,
    PhysicsSimulationMode2D, RigidBody2D, TriggerEnter2D, TriggerExit2D, TriggerStay2D,
};
use ae_scripting::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, ExtensionReadRegistry, Physics2DBodySnapshot,
    Physics2DReadCache, Physics2DScriptCommand, ScriptManager,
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
            cache.push_collider_enabled_unsorted(ent.to_bits().get(), col.enabled);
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

        let cmds = script_manager.drain_extension_commands::<Physics2DScriptCommand>();
        if !cmds.is_empty() {
            self.apply_script_commands(world, settings, event_bus, step_dt, &cmds);
            let cache = script_manager
                .extensions_mut()
                .get_or_default_mut::<Physics2DReadCache>();
            self.populate_read_cache(world, cache);
        }
        script_manager.clear_frame_shadows();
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
                    sync_ecs_side_effects(world, &other);
                    if let Some(mapped) = map_script_cmd_to_physics_2d(&other) {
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
        let p_t0 = std::time::Instant::now();
        script_manager
            .collect_stay_subscriptions_2d(&mut self.stay_col_scratch, &mut self.stay_trig_scratch);
        {
            let main = self.worlds.main_mut();
            main.ecs_sync
                .set_script_stay_subscriptions(&self.stay_col_scratch, &self.stay_trig_scratch);
            main.tick_debug_rays();
            main.sync_ecs(&mut core.world, settings);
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
        {
            let mut inputs = ae_scripting::ScriptTickInputs {
                world: &mut core.world,
                physics: None,
                input: Some(&core.input),
                event_bus: &mut core.event_bus,
                platform: None,
            };
            script_manager.step_fixed_update(&mut inputs, fixed_dt);
        }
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

fn sync_ecs_side_effects(world: &mut ae_ecs::World, cmd: &Physics2DScriptCommand) {
    match *cmd {
        Physics2DScriptCommand::SetTargetJoint2D {
            entity_bits,
            slot_token: 0,
            target,
        } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(joint) = world.get_mut::<Joint2D>(ent)
                && let JointKind2D::Target {
                    target: ref mut t, ..
                } = joint.kind
            {
                *t = target;
            }
        }
        Physics2DScriptCommand::SetColliderEnabled2D {
            entity_bits,
            enabled,
        } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(col) = world.get_mut::<Collider2D>(ent)
            {
                col.enabled = enabled;
            }
        }
        Physics2DScriptCommand::SetSimulated2D {
            entity_bits,
            simulated,
        } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(rb) = world.get_mut::<RigidBody2D>(ent)
            {
                rb.simulated = simulated;
            }
        }
        Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(joint) = world.get_mut::<Joint2D>(ent)
            {
                joint.broken = true;
            }
        }
        _ => {}
    }
}

fn map_dynamic_joint_kind(spec: DynamicJointScriptSpec2D) -> JointKind2D {
    match spec.kind {
        DynamicJointKind2D::Fixed => JointKind2D::Fixed {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            reference_angle_rad: 0.0,
        },
        DynamicJointKind2D::Revolute => JointKind2D::Revolute {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            reference_angle_rad: 0.0,
            enable_limits: spec.enable_limits,
            lower_angle_rad: spec.lower_rad,
            upper_angle_rad: spec.upper_rad,
            enable_motor: spec.enable_motor,
            motor_speed_rad_s: spec.motor_speed,
            max_motor_torque: spec.max_motor_torque,
        },
        DynamicJointKind2D::Distance => {
            let auto_configure_distance =
                spec.auto_anchor && spec.min_distance.is_none() && spec.max_distance.is_none();
            let min_distance = spec.min_distance.unwrap_or(0.0);
            let max_distance = spec.max_distance.unwrap_or(min_distance.max(1.0));
            JointKind2D::Distance {
                local_anchor_a: spec.local_anchor_a,
                local_anchor_b: spec.local_anchor_b,
                min_distance,
                max_distance,
                is_rope: spec.max_distance.is_some() && spec.min_distance.is_none(),
                auto_configure_distance,
            }
        }
        DynamicJointKind2D::Spring => JointKind2D::Spring {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            rest_length: spec.rest_length,
            frequency_hz: spec.frequency,
            damping_ratio: spec.damping_ratio,
            auto_configure_distance: false,
        },
        DynamicJointKind2D::Target => JointKind2D::Target {
            local_anchor: spec.local_anchor_a,
            target: spec.target_point,
            max_force: spec.max_force,
            frequency_hz: spec.frequency,
            damping_ratio: spec.damping_ratio,
        },
    }
}

fn map_script_cmd_to_physics_2d(cmd: &Physics2DScriptCommand) -> Option<PhysicsCommand2D> {
    match *cmd {
        Physics2DScriptCommand::SetVelocity2D {
            entity_bits,
            linear,
            angular,
        } => Some(PhysicsCommand2D::SetVelocity {
            entity_bits,
            linear: Vec2::new(linear[0], linear[1]),
            angular,
        }),
        Physics2DScriptCommand::MovePosition2D {
            entity_bits,
            position,
        } => Some(PhysicsCommand2D::MovePosition {
            entity_bits,
            position: Vec2::new(position[0], position[1]),
        }),
        Physics2DScriptCommand::MoveRotation2D {
            entity_bits,
            angle_rad,
        } => Some(PhysicsCommand2D::MoveRotation {
            entity_bits,
            angle_rad,
        }),
        Physics2DScriptCommand::MovePose2D {
            entity_bits,
            position,
            angle_rad,
        } => Some(PhysicsCommand2D::MovePose {
            entity_bits,
            position: Vec2::new(position[0], position[1]),
            angle_rad,
        }),
        Physics2DScriptCommand::AddForce2D { entity_bits, force } => {
            Some(PhysicsCommand2D::AddForce {
                entity_bits,
                force: Vec2::new(force[0], force[1]),
            })
        }
        Physics2DScriptCommand::AddForceAtPoint2D {
            entity_bits,
            force,
            point,
        } => Some(PhysicsCommand2D::AddForceAtPoint {
            entity_bits,
            force: Vec2::new(force[0], force[1]),
            point: Vec2::new(point[0], point[1]),
        }),
        Physics2DScriptCommand::ApplyImpulse2D {
            entity_bits,
            impulse,
        } => Some(PhysicsCommand2D::ApplyImpulse {
            entity_bits,
            impulse: Vec2::new(impulse[0], impulse[1]),
        }),
        Physics2DScriptCommand::ApplyImpulseAtPoint2D {
            entity_bits,
            impulse,
            point,
        } => Some(PhysicsCommand2D::ApplyImpulseAtPoint {
            entity_bits,
            impulse: Vec2::new(impulse[0], impulse[1]),
            point: Vec2::new(point[0], point[1]),
        }),
        Physics2DScriptCommand::AddTorque2D {
            entity_bits,
            torque,
        } => Some(PhysicsCommand2D::AddTorque {
            entity_bits,
            torque,
        }),
        Physics2DScriptCommand::ApplyAngularImpulse2D {
            entity_bits,
            impulse,
        } => Some(PhysicsCommand2D::ApplyAngularImpulse {
            entity_bits,
            impulse,
        }),
        Physics2DScriptCommand::SetTargetJoint2D {
            entity_bits,
            slot_token,
            target,
        } => Some(PhysicsCommand2D::SetTargetJoint {
            entity_bits,
            slot_token,
            target: Vec2::new(target[0], target[1]),
        }),
        Physics2DScriptCommand::SetColliderEnabled2D {
            entity_bits,
            enabled,
        } => Some(PhysicsCommand2D::SetColliderEnabled {
            entity_bits,
            enabled,
        }),
        Physics2DScriptCommand::AttachDynamicJoint2D {
            owner_bits,
            target_bits,
            slot_token,
            spec,
        } => Some(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits,
            slot_token,
            target_bits,
            auto_configure_connected_anchor: spec.auto_anchor,
            collide_connected: spec.collide_connected,
            break_force: spec.break_force,
            break_torque: spec.break_torque,
            kind: map_dynamic_joint_kind(spec),
        }),
        Physics2DScriptCommand::DetachDynamicJoint2D {
            owner_bits,
            slot_token,
        } => Some(PhysicsCommand2D::DetachDynamicJoint {
            owner_bits,
            slot_token,
        }),
        Physics2DScriptCommand::SetJointMotor2D {
            owner_bits,
            slot_token,
            enabled,
            speed,
            max_force_or_torque,
        } => Some(PhysicsCommand2D::SetJointMotor {
            entity_bits: owner_bits,
            slot_token,
            enable_motor: enabled,
            motor_speed: speed,
            max_force_or_torque,
        }),
        Physics2DScriptCommand::IgnoreCollision2D {
            entity_a_bits,
            entity_b_bits,
            ignore,
        } => Some(PhysicsCommand2D::IgnoreCollision {
            entity_a_bits,
            entity_b_bits,
            ignore,
        }),
        Physics2DScriptCommand::SetDropThrough2D {
            entity_bits,
            duration_secs,
        } => Some(PhysicsCommand2D::SetDropThrough {
            entity_bits,
            duration_secs,
        }),
        Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
            Some(PhysicsCommand2D::BreakJoint { entity_bits })
        }
        Physics2DScriptCommand::Sleep2D { entity_bits } => {
            Some(PhysicsCommand2D::Sleep { entity_bits })
        }
        Physics2DScriptCommand::WakeUp2D { entity_bits } => {
            Some(PhysicsCommand2D::WakeUp { entity_bits })
        }
        Physics2DScriptCommand::SetSimulated2D {
            entity_bits,
            simulated,
        } => Some(PhysicsCommand2D::SetSimulated {
            entity_bits,
            simulated,
        }),
        Physics2DScriptCommand::MoveCharacter2D { .. }
        | Physics2DScriptCommand::StepManual2D { .. } => None,
    }
}
