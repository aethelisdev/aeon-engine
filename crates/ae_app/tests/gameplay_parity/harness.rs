// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Reusable headless [`SimulationHost`] 2D test harness executing fixed Rapier2D steps,
//! variable script callbacks, Sprite write-through flushing, Animator pipeline evaluation,
//! and Step-6 extension hook dispatching without requiring a GPU adapter.

use ae_2d::physics::{DynamicJointKind2D, Physics2DWorld, PhysicsWorld2DId};
use ae_animator::AnimatorControllerAsset;
use ae_app::{
    CoreWorld, SimulationHost, WasmVmPreference, configure_script_backends,
    sync_world_transforms_and_physics,
};
use ae_audio::AudioManager;
use ae_ecs::{Entity, EntityCommandBuffer};
use ae_plugin_api::{
    AssetGuid, Collider2D, ColliderShape2D, InterpolationMode2D, Physics2DSettings, Position,
    RigidBody2D, RigidBodyType2D, Rotation, Scale, ScriptAttachment, ScriptLanguageKind,
    ScriptStack, TransformDirty, Velocity2D,
};
use ae_renderer::asset::AssetManager;
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptCommand, AnimatorScriptEvent, ScriptTickInputs,
    decode_asset_handle_u64, encode_asset_handle_u64,
};
use ae_scripting_wasm::WASM_JOINT_DESC_V1_BYTES;
use ae_transform::SpatialGrid;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Self-contained headless 2D simulation driver mirroring `play_step.rs` ordering cleanly.
pub(crate) struct ParityHarness {
    /// Core ECS world, input manager, event bus, and fixed/variable clock.
    pub(crate) core: CoreWorld,
    /// Shared simulation subsystems (2D Rapier physics, Sprite bridge, Animator, ScriptManager).
    pub(crate) sim: SimulationHost,
    /// Headless texture/material handle registry populated before Play steps.
    pub(crate) assets: AssetManager,
    /// Monotonic counter generating synthetic GPU-free texture handles.
    next_tex_idx: u64,
    /// In-memory virtual script repository keyed by project script path.
    pub(crate) scripts: BTreeMap<String, Vec<u8>>,
}

impl ParityHarness {
    /// Constructs a new headless 2D harness with both `WasmiBackend` and `RhaiBackend` registered.
    #[must_use]
    pub(crate) fn new(gravity: [f32; 2], fixed_hz: f32) -> Self {
        Self::with_wasm_preference(gravity, fixed_hz, WasmVmPreference::Wasmi)
    }

    /// Constructs a new headless 2D harness with a specific WASM VM backend preference.
    #[must_use]
    pub(crate) fn with_wasm_preference(
        gravity: [f32; 2],
        fixed_hz: f32,
        pref: WasmVmPreference,
    ) -> Self {
        let mut core = CoreWorld::new();
        core.time.set_fixed_hz(fixed_hz);
        core.resources.insert(Physics2DSettings {
            gravity,
            ..Physics2DSettings::default()
        });
        let mut sim = SimulationHost::new(AudioManager::new(), None);
        configure_script_backends(&mut sim, pref);
        Self {
            core,
            sim,
            assets: AssetManager::new(),
            next_tex_idx: 1,
            scripts: BTreeMap::new(),
        }
    }

    /// Registers an in-memory script source or compiled WASM module under `path`.
    pub(crate) fn register_script(&mut self, path: &str, bytes: Vec<u8>) {
        self.scripts.insert(path.to_owned(), bytes);
    }

    /// Registers a path-mapped texture handle inside `assets` without requiring a GPU device.
    #[must_use]
    pub(crate) fn register_texture(&mut self, path: &str) -> u64 {
        let raw = (1_u64 << 32) | self.next_tex_idx;
        self.next_tex_idx += 1;
        let handle = decode_asset_handle_u64(raw).expect("valid synthetic texture handle");
        self.assets
            .texture_path_map
            .insert(PathBuf::from(path), handle);
        encode_asset_handle_u64(Some(handle))
    }

    /// Compiles and registers an [`AnimatorControllerAsset`] under `guid`.
    pub(crate) fn register_controller(&mut self, guid: AssetGuid, asset: &AnimatorControllerAsset) {
        let diags = self
            .sim
            .animator_pipeline
            .assets
            .compile_and_register_controller(guid, asset);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != ae_animator::DiagnosticSeverity::Error),
            "controller compile diagnostics contained errors: {diags:?}"
        );
    }

    /// Synchronizes ECS transforms into 2D physics prior to launching simulation frames.
    pub(crate) fn sync_initial_2d(&mut self) {
        let mut grid = SpatialGrid::new(128.0);
        sync_world_transforms_and_physics(
            &mut self.core.world,
            &mut grid,
            &self.assets,
            true,
            &mut self.sim.physics_world,
        );
        self.sim.physics_2d.sync_dirty_edit(&mut self.core.world);
    }

    /// Spawns a 2D physics box entity with transform, velocity, rigid body, and collider components.
    pub(crate) fn spawn_box_2d(
        &mut self,
        pos: [f32; 2],
        body_type: RigidBodyType2D,
        half_extents: [f32; 2],
        is_sensor: bool,
        report_events: bool,
    ) -> Entity {
        self.core.world.spawn((
            Position::new(pos[0], pos[1], 0.0),
            Rotation::identity(),
            Scale::one(),
            TransformDirty,
            RigidBody2D {
                body_type,
                interpolation: InterpolationMode2D::None,
                ..RigidBody2D::default()
            },
            Velocity2D::default(),
            Collider2D {
                shape: ColliderShape2D::Cuboid {
                    half_extents,
                    edge_radius: 0.0,
                },
                is_sensor,
                report_collision_events: report_events,
                ..Collider2D::default()
            },
        ))
    }

    /// Attaches a primary script component to an existing entity.
    pub(crate) fn attach_script(
        &mut self,
        entity: Entity,
        id: u64,
        path: &str,
        lang: ScriptLanguageKind,
    ) {
        self.attach_script_with(entity, id, path, lang, 0, false);
    }

    /// Attaches a script component with explicit deterministic ordering and parallel eligibility.
    pub(crate) fn attach_script_with(
        &mut self,
        entity: Entity,
        id: u64,
        path: &str,
        lang: ScriptLanguageKind,
        execution_order: i32,
        parallel: bool,
    ) {
        let mut stack = ScriptStack::new();
        let mut att = ScriptAttachment::new(id, path, lang).with_parallel(parallel);
        att.execution_order = execution_order;
        stack.push(att);
        let _ = self.core.world.insert_one(entity, stack);
    }

    /// Captures a deterministic snapshot of the main 2D physics world.
    #[must_use]
    pub(crate) fn capture_physics_2d_snapshot(&self) -> Vec<u8> {
        self.sim
            .physics_2d
            .worlds
            .main()
            .capture_snapshot()
            .expect("2D physics snapshot capture should succeed")
    }

    /// Restores a previously captured 2D physics world snapshot and clears stale shadows.
    pub(crate) fn restore_physics_2d_snapshot(&mut self, bytes: &[u8]) {
        let restored = Physics2DWorld::restore_snapshot(bytes)
            .expect("2D physics snapshot restore should succeed");
        self.sim
            .physics_2d
            .worlds
            .replace_world(PhysicsWorld2DId::MAIN, restored);
        self.sim.script_manager.clear_frame_shadows();
    }

    /// Returns all active `(owner_bits, slot_token)` dynamic joints in deterministic sorted order.
    #[must_use]
    pub(crate) fn dynamic_joint_tokens(&self) -> Vec<(u64, u64)> {
        self.sim
            .physics_2d
            .worlds
            .main()
            .ecs_sync
            .joints
            .dynamic_joints
            .iter()
            .map(|(key, _)| *key)
            .collect()
    }

    /// Reads Rapier2D body translation and linear velocity for `entity`.
    #[must_use]
    pub(crate) fn body_pos_vel_2d(&self, entity: Entity) -> Option<([f32; 2], [f32; 2])> {
        let main = self.sim.physics_2d.worlds.main();
        let handle = main
            .ecs_sync
            .entity_to_body
            .get(&entity.to_bits().get())
            .copied()?;
        let rb = main.rigid_body_set.get(handle)?;
        let pos = rb.translation();
        let vel = rb.linvel();
        Some(([pos.x, pos.y], [vel.x, vel.y]))
    }

    /// Reads Rapier2D body mass for `entity`, returning `None` if no rigid body is bound.
    #[must_use]
    pub(crate) fn body_mass_2d(&self, entity: Entity) -> Option<f32> {
        let main = self.sim.physics_2d.worlds.main();
        let handle = main
            .ecs_sync
            .entity_to_body
            .get(&entity.to_bits().get())
            .copied()?;
        main.rigid_body_set.get(handle).map(|rb| rb.mass())
    }

    /// Steps one complete Play frame (`fixed_2d` -> `Update` -> `Sprite/Physics` flush -> `AnimatorPipeline` -> `Step-6` hooks).
    pub(crate) fn step_frame(&mut self, dt: f32) {
        self.core.time.tick_with_delta(dt);
        let step_dt = self.core.time.delta_time;

        let mut cmd_scratch = EntityCommandBuffer::new();
        let _ = self.sim.physics_2d.step_fixed_frame(
            &mut self.core,
            &mut self.sim.script_manager,
            &mut self.sim.state_manager,
            true,
            false,
            &mut cmd_scratch,
        );

        let settings = self.sim.physics_2d.settings_from_core(&self.core);
        self.sim.sprite_bridge.begin_script_scope(
            &self.core.world,
            &self.assets,
            self.sim.script_manager.extensions_mut(),
        );
        self.sim.physics_2d.begin_script_scope(
            &self.core.world,
            &settings,
            &mut self.sim.script_manager,
        );

        let scripts_ref = &self.scripts;
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            scripts_ref.get(path).cloned()
        };
        self.sim.script_manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut self.core.world,
                physics: None,
                input: Some(&self.core.input),
                event_bus: &mut self.core.event_bus,
                platform: None,
            },
            &mut loader,
            step_dt,
        );

        self.sim.physics_2d.end_script_scope(
            &mut self.core.world,
            &settings,
            &mut self.core.event_bus,
            step_dt,
            &mut self.sim.script_manager,
        );
        self.sim.sprite_bridge.end_script_scope(
            &mut self.core.world,
            None,
            &mut self.sim.script_manager,
            false,
        );

        if !self.sim.animator_pipeline.assets.montages().is_empty()
            || self
                .core
                .world
                .query::<&ae_plugin_api::Animator>()
                .iter()
                .next()
                .is_some()
        {
            let anim_cmds = self
                .sim
                .script_manager
                .drain_extension_commands::<AnimatorScriptCommand>();
            self.sim
                .animator_pipeline
                .apply_script_commands(&mut self.core.world, &anim_cmds);
            self.sim.animator_pipeline.evaluate_and_merge(
                &mut self.core.world,
                self.sim
                    .script_manager
                    .extensions_mut()
                    .get_or_default_mut::<AnimatorReadCache>(),
                step_dt,
            );
        }
        self.sim.script_manager.clear_frame_shadows();

        let step6_events = self.sim.animator_pipeline.take_step6_events();
        if !step6_events.is_empty() {
            self.sim.sprite_bridge.begin_script_scope(
                &self.core.world,
                &self.assets,
                self.sim.script_manager.extensions_mut(),
            );
            self.sim.physics_2d.begin_script_scope(
                &self.core.world,
                &settings,
                &mut self.sim.script_manager,
            );
            self.sim.script_manager.dispatch_extension_hooks(
                &mut ScriptTickInputs {
                    world: &mut self.core.world,
                    physics: None,
                    input: Some(&self.core.input),
                    event_bus: &mut self.core.event_bus,
                    platform: None,
                },
                &step6_events,
                AnimatorScriptEvent::entity_bits,
                step_dt,
            );
            self.sim.physics_2d.end_script_scope(
                &mut self.core.world,
                &settings,
                &mut self.core.event_bus,
                step_dt,
                &mut self.sim.script_manager,
            );
            self.sim.sprite_bridge.end_script_scope(
                &mut self.core.world,
                None,
                &mut self.sim.script_manager,
                false,
            );
            let reactive_cmds = self
                .sim
                .script_manager
                .drain_extension_commands::<AnimatorScriptCommand>();
            self.sim
                .animator_pipeline
                .apply_script_commands(&mut self.core.world, &reactive_cmds);
            self.sim.script_manager.clear_frame_shadows();
        }
        self.core.event_bus.clear();
    }

    /// Drains formatted log messages produced across script callbacks.
    pub(crate) fn drain_log_messages(&mut self) -> Vec<String> {
        self.sim
            .script_manager
            .drain_logs()
            .into_iter()
            .map(|entry| entry.message)
            .collect()
    }
}

/// Structured builder parameters for generating 100-byte `WasmJointAttachDescV1` WAT segments.
#[derive(Clone, Copy)]
pub(crate) struct WasmJointDescInput {
    /// Target joint topology variant (`Fixed`, `Spring`, `Target`, `Revolute`, etc.).
    pub(crate) kind: DynamicJointKind2D,
    /// Explicit bitflags from `WASM_JOINT_FLAG_*`.
    pub(crate) flags: u32,
    /// Enables automatic world-space anchor resolution when attaching.
    pub(crate) auto_anchor: bool,
    /// Enables motor actuation for revolute/prismatic joints.
    pub(crate) enable_motor: bool,
    /// Local anchor on owner rigid body.
    pub(crate) local_anchor_a: [f32; 2],
    /// Local anchor on target rigid body.
    pub(crate) local_anchor_b: [f32; 2],
    /// World-space target anchor (`Target` joint).
    pub(crate) target_point: [f32; 2],
    /// Force breaking threshold in Newtons.
    pub(crate) break_force: f32,
    /// Target motor angular velocity in radians/sec.
    pub(crate) motor_speed: f32,
    /// Maximum motor torque in Newton-meters.
    pub(crate) max_motor_torque: f32,
    /// Natural frequency in Hertz (`Spring` / `Target`).
    pub(crate) frequency: f32,
    /// Damping ratio (`Spring` / `Target`).
    pub(crate) damping_ratio: f32,
    /// Rest distance for `Spring` joints.
    pub(crate) rest_length: f32,
    /// Maximum driving force for `Target` joints.
    pub(crate) max_force: f32,
}

impl Default for WasmJointDescInput {
    fn default() -> Self {
        Self {
            kind: DynamicJointKind2D::Fixed,
            flags: 0,
            auto_anchor: true,
            enable_motor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            target_point: [0.0, 0.0],
            break_force: 0.0,
            motor_speed: 0.0,
            max_motor_torque: 0.0,
            frequency: 0.0,
            damping_ratio: 0.0,
            rest_length: 0.0,
            max_force: 0.0,
        }
    }
}

/// Encodes a [`WasmJointDescInput`] into an escaped WAT `(data ...)` byte literal string.
#[must_use]
pub(crate) fn encode_wasm_joint_desc_v1_wat(desc: WasmJointDescInput) -> String {
    let mut buf = [0_u8; WASM_JOINT_DESC_V1_BYTES];
    let write_u32 = |dst: &mut [u8], off: usize, v: u32| {
        dst[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };
    let write_f32 = |dst: &mut [u8], off: usize, v: f32| {
        dst[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };
    write_u32(&mut buf, 0, 1);
    write_u32(&mut buf, 4, desc.kind as u32);
    write_u32(&mut buf, 8, desc.flags);
    write_u32(&mut buf, 12, u32::from(desc.auto_anchor));
    write_u32(&mut buf, 24, u32::from(desc.enable_motor));
    write_f32(&mut buf, 28, desc.local_anchor_a[0]);
    write_f32(&mut buf, 32, desc.local_anchor_a[1]);
    write_f32(&mut buf, 36, desc.local_anchor_b[0]);
    write_f32(&mut buf, 40, desc.local_anchor_b[1]);
    write_f32(&mut buf, 44, desc.target_point[0]);
    write_f32(&mut buf, 48, desc.target_point[1]);
    write_f32(&mut buf, 52, desc.break_force);
    write_f32(&mut buf, 68, desc.motor_speed);
    write_f32(&mut buf, 72, desc.max_motor_torque);
    write_f32(&mut buf, 84, desc.frequency);
    write_f32(&mut buf, 88, desc.damping_ratio);
    write_f32(&mut buf, 92, desc.rest_length);
    write_f32(&mut buf, 96, desc.max_force);

    let mut escaped = String::with_capacity(WASM_JOINT_DESC_V1_BYTES * 3);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(&mut escaped, "\\{b:02x}");
    }
    escaped
}
