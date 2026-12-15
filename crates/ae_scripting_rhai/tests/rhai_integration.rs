// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive end-to-end integration and negative boundary verification for
//! `crates/ae_scripting_rhai` (`RhaiBackend` + `RhaiInstance`).

use ae_core::events::{CollisionEnter, DynamicEventBus, TriggerEnter};
use ae_ecs::World;
use ae_input::{ElementState, InputManager, KeyCode};
use ae_light::Light;
use ae_physics::PhysicsWorld;
use ae_plugin_api::{
    CameraRig, Collider, ColliderShape, EntityGuid, PlayerTag, Position, RigidBody, RigidBodyType,
    Rotation, Scale, ScriptAttachment, ScriptLanguageKind, ScriptPropertyValue, ScriptStack,
    ScriptTag,
};
use ae_scripting::{
    ExtensionCommandQueue, PlayerLookupCache, ScriptBackend, ScriptDirectOutput, ScriptHostContext,
    ScriptLifecyclePhase, ScriptLogLevel, ScriptManager, ScriptPropertyKind, ScriptReadView,
    ScriptRuntimeStatus, ScriptTickInputs, SymbolInterner,
};
use ae_scripting_rhai::{RhaiBackend, RhaiSandboxLimits};
use std::collections::BTreeMap;

fn make_inputs<'a>(
    world: &'a mut World,
    physics: Option<&'a mut PhysicsWorld>,
    input: Option<&'a InputManager>,
    event_bus: &'a mut DynamicEventBus,
) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics,
        input,
        event_bus,
        platform: None,
    }
}

#[test]
fn test_rhai_scope_isolation_lifecycle_timers_signals_and_custom_calls() {
    let actor_rhai = br#"
/// @group Movement
/// @range 0.0..50.0
let speed = 2.0;
let step_count = 0;

fn on_validate(self_ent) {
    self_ent.set_position(1.0, 0.0, 0.0);
}

fn on_start(self_ent) {
    subscribe_signal("boost");
    schedule_timer("burst", 0.015, false);
}

fn on_update(self_ent, dt) {
    step_count += 1;
    self_ent.translate(speed * dt, 0.0, 0.0);
    log_info("tick");
}

fn on_late_update(self_ent, _dt) {
    let rx = find_by_tag("Rx");
    if rx.len() > 0 && step_count == 1 {
        let ok = call_script(rx[0], "", "ping_custom", "ping");
        if !ok {
            log_error("custom call failed");
        }
    }
}

fn on_timer(self_ent, timer_name) {
    if timer_name == "burst" {
        self_ent.translate(0.0, 10.0, 0.0);
        broadcast_signal("boost", 0.0, 0.0, 4.0, 0.0);
    }
}

fn on_signal(self_ent, _sender, signal_name, payload) {
    if signal_name == "boost" {
        self_ent.translate(0.0, 0.0, payload[2]);
    }
}

fn on_destroy(self_ent) {
    log_warn("destroyed");
}
"#;

    let rx_rhai = br#"
fn on_custom_call(self_ent, fn_name, payload) {
    if fn_name == "ping_custom" && payload == "ping" {
        self_ent.translate(0.0, 77.0, 0.0);
    }
    "pong"
}
"#;

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();

    let mut att_a = ScriptAttachment::new(1, "Scripts/actor.rhai", ScriptLanguageKind::Rhai);
    att_a
        .overrides
        .insert("speed".to_owned(), ScriptPropertyValue::Float(10.0));
    let mut stack_a = ScriptStack::new();
    stack_a.push(att_a);
    let ent_a = world.spawn((stack_a, Position::zero()));

    let mut stack_b = ScriptStack::new();
    stack_b.push(ScriptAttachment::new(
        2,
        "Scripts/actor.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent_b = world.spawn((stack_b, Position::zero()));

    let mut rx_stack = ScriptStack::new();
    rx_stack.push(ScriptAttachment::new(
        3,
        "Scripts/rx.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent_rx = world.spawn((
        rx_stack,
        ScriptTag {
            tag: "Rx".to_owned(),
        },
        Position::zero(),
    ));

    let mut event_bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/actor.rhai" => Some(actor_rhai.to_vec()),
            "Scripts/rx.rhai" => Some(rx_rhai.to_vec()),
            _ => None,
        }
    };

    // Edit-time validation hook sets initial Position to (1, 0, 0).
    manager.invoke_on_validate(
        &mut make_inputs(&mut world, None, None, &mut event_bus),
        ent_a,
        1,
        &mut loader,
    );
    assert_eq!(
        world.get_copied::<Position>(ent_a),
        Ok(Position::new(1.0, 0.0, 0.0))
    );
    assert_eq!(world.get_copied::<Position>(ent_b), Ok(Position::zero()));

    // Frame 0..=2 (dt = 0.01 -> timer fires on Frame 1, broadcast signal arrives on Frame 2).
    for _ in 0..3 {
        manager.step_variable_frame(
            &mut make_inputs(&mut world, None, None, &mut event_bus),
            &mut loader,
            0.01,
        );
    }

    let pos_a = world.get_copied::<Position>(ent_a).expect("pos A");
    let pos_b = world.get_copied::<Position>(ent_b).expect("pos B");
    let pos_rx = world.get_copied::<Position>(ent_rx).expect("pos Rx");

    // Entity A: 1.0 (validate) + 3 * 0.01 * 10.0 = 1.3; y = 10.0 (timer); z = 8.0 (2 signals of 4.0)
    assert!((pos_a.x - 1.3).abs() < 1e-4, "pos_a={pos_a:?}");
    assert!((pos_a.y - 10.0).abs() < 1e-4, "pos_a={pos_a:?}");
    assert!((pos_a.z - 8.0).abs() < 1e-4, "pos_a={pos_a:?}");

    // Entity B stays isolated with default speed = 2.0 (3 * 0.01 * 2.0 = 0.06).
    assert!((pos_b.x - 0.06).abs() < 1e-4, "pos_b={pos_b:?}");
    assert!((pos_b.y - 10.0).abs() < 1e-4, "pos_b={pos_b:?}");
    assert!((pos_b.z - 8.0).abs() < 1e-4, "pos_b={pos_b:?}");

    // Receiver triggered twice during frame 0 (step_count == 1 per entity A & B).
    assert!((pos_rx.y - 154.0).abs() < 1e-4, "pos_rx={pos_rx:?}");

    let logs = manager.drain_logs();
    assert!(
        logs.iter().any(|l| {
            l.message == "tick"
                && l.source_file.as_deref() == Some("Scripts/actor.rhai")
                && l.source_line.is_some()
        }),
        "Rhai log_info must carry file path and line number"
    );

    // Play-to-Edit reset clears all instances cleanly, and `Destroy` hook fires cleanly on instance.
    manager.reset_for_mode_transition();
    assert_eq!(manager.status_of(ent_a.to_bits().get(), 1), None);

    let mut direct_backend = RhaiBackend::new();
    direct_backend
        .load_module("Scripts/actor.rhai", actor_rhai)
        .expect("load actor");
    let mut inst = direct_backend
        .instantiate("Scripts/actor.rhai", ent_a.to_bits().get(), 1)
        .expect("instantiate");
    struct NoProps;
    impl ae_scripting::host_bridge::ScriptPropertyLookup for NoProps {
        fn get_script_property(&self, _: u64, _: &str) -> Option<ScriptPropertyValue> {
            None
        }
    }
    let no_props = NoProps;
    let mut syms = SymbolInterner::new();
    let mut sched = ae_scripting::HostScheduler::default();
    let mut cmds = Vec::new();
    let mut shapes = Vec::new();
    let mut direct_logs = Vec::new();
    let mut calls = Vec::new();
    let mut ext_cmds = ExtensionCommandQueue::new();
    let mut host_ctx = ScriptHostContext::direct(
        ScriptReadView {
            world: &world,
            physics: None,
            input: None,
            properties: &no_props,
            global_symbols: None,
            extensions: None,
            player_cache: PlayerLookupCache::Uncached,
            delta_time: 0.016,
            fixed_delta_time: 0.016,
            total_time: 0.0,
            frame_count: 0,
            self_entity_bits: ent_a.to_bits().get(),
            self_attachment_id: 1,
            self_lane_idx: 0,
        },
        ScriptDirectOutput {
            symbols: &mut syms,
            scheduler: &mut sched,
            commands: &mut cmds,
            ext_commands: &mut ext_cmds,
            debug_shapes: &mut shapes,
            logs: &mut direct_logs,
            pending_calls: &mut calls,
        },
    );
    inst.invoke_lifecycle(ScriptLifecyclePhase::Destroy, &mut host_ctx)
        .expect("destroy hook");
    assert!(
        direct_logs
            .iter()
            .any(|l| l.level == ScriptLogLevel::Warn && l.message == "destroyed")
    );
}

#[test]
fn test_rhai_vec3_batch_transforms_physics_raycast_input_and_collision_hooks() {
    let controller_rhai = br#"
fn on_update(self_ent, dt) {
    let a = vec3(1, 2, 0);
    let b = vec3(0.0, 2.0, 0.0);
    let c = a + b;
    let d = c * 2.0;

    let player = find_player();
    let targets = find_by_tag("Target");
    if player.is_valid() && targets.len() == 1 {
        let hit = physics_raycast(vec3(0.0, 2.0, -5.0), vec3(0.0, 0.0, 1.0), 20.0, self_ent, true);
        let sphere_hits = overlap_sphere(vec3(0.0, 2.0, 0.0), 4.0, true);
        let fov = get_camera_fov(targets[0]);
        let light = get_light_params(targets[0]);
        let tag_prop = get_script_property(targets[0], "damage");

        if is_action_pressed("Jump") && is_key_pressed("Space") && hit.hit && sphere_hits.len() >= 1 && fov == 75.0 && tag_prop == 42 {
            let spawned = spawn_prefab_with_rotation("Prefabs/Crate.aeprefab", vec3(d.x, light.a, d.z), 0.0, 0.0, 0.0, 1.0);
            set_light_params(targets[0], vec3(0.25, 0.5, 1.0), 12.0);
            set_camera_fov(targets[0], 90.0);
            play_audio("Audio/jump.wav", 0.8, 1.1);
            emit_named_event("jumped", fov);
            debug_draw_line(vec3_zero(), hit.point, vec3(0.0, 1.0, 0.0));
            debug_draw_sphere(hit.point, 0.5, vec3(1.0, 0.0, 0.0));
            let next_pos = if spawned.is_valid() { vec3(5.0, hit.distance, 0.0) } else { vec3_zero() };
            set_position(self_ent, next_pos);
        }
    }

    let batch = batch_get_transforms(targets);
    if batch.len() == 1 {
        let item = batch[0];
        let np = item.position + vec3(3.0, 0.0, 0.0);
        item.position = np;
        batch_set_transforms([item]);
    }
}

fn on_collision_enter(self_ent, _other, normal, impulse) {
    self_ent.set_position(normal.y * 10.0, impulse, 0.0);
}

fn on_trigger_enter(self_ent, _other) {
    debug_draw_sphere(vec3_zero(), 1.0, vec3_one());
    self_ent.translate(0.0, 0.0, 99.0);
}
"#;

    let target_rhai = br#"
let damage = 42;
"#;

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut physics = PhysicsWorld::new();

    let mut ctrl_stack = ScriptStack::new();
    ctrl_stack.push(ScriptAttachment::new(
        10,
        "Scripts/controller.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ctrl_ent = world.spawn((ctrl_stack, PlayerTag, Position::zero()));

    let mut target_stack = ScriptStack::new();
    target_stack.push(ScriptAttachment::new(
        20,
        "Scripts/target.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let target_ent = world.spawn((
        target_stack,
        ScriptTag {
            tag: "Target".to_owned(),
        },
        Position::new(0.0, 2.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Light {
            intensity: 9.5,
            ..Light::default()
        },
        CameraRig {
            fov_y: 75.0,
            ..CameraRig::default()
        },
        RigidBody {
            body_type: RigidBodyType::Static,
            mass: 0.0,
            gravity_scale: 0.0,
        },
        Collider {
            shape: ColliderShape::Box {
                half_extents: [1.0, 1.0, 1.0],
            },
            friction: 0.5,
            restitution: 0.0,
            is_sensor: false,
        },
    ));
    let mut event_bus = DynamicEventBus::new();
    physics.sync_ecs_to_physics(&mut world, |_| None);
    physics.step(&mut world, |_| None, 0.016, &mut event_bus);

    let mut input = InputManager::new();
    input.process_key_event(KeyCode::Space, ElementState::Pressed);
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/controller.rhai" => Some(controller_rhai.to_vec()),
            "Scripts/target.rhai" => Some(target_rhai.to_vec()),
            _ => None,
        }
    };

    manager.step_variable_frame(
        &mut make_inputs(&mut world, Some(&mut physics), Some(&input), &mut event_bus),
        &mut loader,
        0.016,
    );
    let ctrl_status = manager.status_of(ctrl_ent.to_bits().get(), 10).cloned();
    assert_eq!(
        ctrl_status,
        Some(ScriptRuntimeStatus::Running),
        "controller.rhai failed: {:?}",
        manager.drain_logs()
    );

    // Ray started at z=-5 hitting box front face at z=-1 => distance == 4.0
    let ctrl_pos = world.get_copied::<Position>(ctrl_ent).expect("ctrl pos");
    assert!((ctrl_pos.x - 5.0).abs() < 1e-4, "ctrl_pos={ctrl_pos:?}");
    assert!((ctrl_pos.y - 4.0).abs() < 1e-3, "ctrl_pos={ctrl_pos:?}");

    // Batch update moved target x by +3.0
    assert_eq!(
        world.get_copied::<Position>(target_ent),
        Ok(Position::new(3.0, 2.0, 0.0))
    );
    assert_eq!(
        world
            .inspect::<CameraRig, f32>(target_ent, |c| c.fov_y)
            .ok(),
        Some(90.0)
    );
    assert_eq!(
        world
            .inspect::<Light, f32>(target_ent, |l| l.intensity)
            .ok(),
        Some(12.0)
    );
    assert!(!manager.take_debug_line_vertices().is_empty());

    // Now test physics collision + trigger hooks
    event_bus.send(CollisionEnter {
        entity_a: ctrl_ent,
        entity_b: target_ent,
        contact_point: Some([0.0, 2.0, 0.0]),
        normal: Some([0.0, 1.0, 0.0]),
        impulse: 14.5,
    });
    event_bus.send(TriggerEnter {
        entity_a: ctrl_ent,
        entity_b: target_ent,
    });
    manager.queue_physics_events_from_bus(&event_bus);
    manager.step_fixed_update(
        &mut make_inputs(&mut world, Some(&mut physics), Some(&input), &mut event_bus),
        0.02,
    );

    let after_phys = world.get_copied::<Position>(ctrl_ent).expect("after phys");
    assert_eq!(after_phys, Position::new(10.0, 14.5, 99.0));
    assert_eq!(
        manager.status_of(ctrl_ent.to_bits().get(), 10),
        Some(&ScriptRuntimeStatus::Running)
    );
}

#[test]
fn test_rhai_property_reflection_overrides_and_hot_reload_preservation() {
    let v1_src = br#"
/// @group Combat
/// @range 1.0..100.0
/// @step 0.5
/// @tooltip Damage multiplier
let damage_scale = 2.5;
let enabled = true;
let ai_mode = enum_value(1, ["Idle", "Chase", "Attack"]);
let tint = color_rgba(1.0, 0.25, 0.5, 1.0);
let offset = vec3(1.0, 2.0, 3.0);
let target = entity_guid("112233445566778899aabbccddeeff00");
let prefab_ref = asset_path("Prefabs/Enemy.aeprefab");
let obsolete_field = 999;

fn on_update(self_ent, _dt) {
    damage_scale += 1.0;
}
"#;

    let v2_src = br#"
let damage_scale = 5.0;
let ai_mode = enum_value(0, ["Idle", "Chase", "Attack"]);
let new_field = 123;
"#;

    let mut backend = RhaiBackend::new();
    backend.load_module("enemy.rhai", v1_src).expect("load v1");

    let descs = backend.describe_properties("enemy.rhai");
    assert_eq!(descs.len(), 8);
    assert_eq!(descs[0].name, "damage_scale");
    assert_eq!(descs[0].group.as_deref(), Some("Combat"));
    assert_eq!(descs[0].range, Some([1.0, 100.0]));
    assert_eq!(descs[0].step, Some(0.5));
    assert_eq!(descs[0].tooltip.as_deref(), Some("Damage multiplier"));
    assert_eq!(
        descs[2].kind,
        ScriptPropertyKind::Enum {
            variants: vec!["Idle".to_owned(), "Chase".to_owned(), "Attack".to_owned()]
        }
    );
    assert_eq!(
        descs[5].default_value,
        ScriptPropertyValue::EntityGuid(EntityGuid::from_raw(
            0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00
        ))
    );

    let mut inst = backend
        .instantiate("enemy.rhai", 55, 1)
        .expect("instantiate");
    // Negative boundary checks on invalid overrides
    let mut bad_missing = BTreeMap::new();
    bad_missing.insert("does_not_exist".to_owned(), ScriptPropertyValue::Int(1));
    assert!(inst.apply_overrides(&bad_missing).is_err());

    let mut bad_type = BTreeMap::new();
    bad_type.insert("enabled".to_owned(), ScriptPropertyValue::Float(3.0));
    assert!(inst.apply_overrides(&bad_type).is_err());

    let mut good = BTreeMap::new();
    good.insert("damage_scale".to_owned(), ScriptPropertyValue::Float(15.0));
    good.insert(
        "ai_mode".to_owned(),
        ScriptPropertyValue::Enum { selected: 2 },
    );
    inst.apply_overrides(&good).expect("valid overrides");

    let mut symbols = SymbolInterner::new();
    let snap = inst.export_fields(&mut symbols);

    // Syntax error during hot reload keeps previous module intact cleanly
    assert!(
        backend
            .load_module("enemy.rhai", b"let broken = (")
            .is_err()
    );
    assert!(backend.instantiate("enemy.rhai", 56, 1).is_ok());

    // Valid reload onto v2 restores matching schema fields while adding `new_field` cleanly
    backend.load_module("enemy.rhai", v2_src).expect("load v2");
    let mut inst_v2 = backend
        .instantiate("enemy.rhai", 55, 1)
        .expect("instantiate v2");
    inst_v2.import_fields(&snap, &symbols);

    assert_eq!(
        inst_v2.read_property("damage_scale"),
        Some(ScriptPropertyValue::Float(15.0))
    );
    assert_eq!(
        inst_v2.read_property("ai_mode"),
        Some(ScriptPropertyValue::Enum { selected: 2 })
    );
    assert_eq!(
        inst_v2.read_property("new_field"),
        Some(ScriptPropertyValue::Int(123))
    );
    assert_eq!(inst_v2.read_property("obsolete_field"), None);
}

#[test]
fn test_rhai_sandbox_quotas_fault_isolation_and_parallel_determinism() {
    let loop_src = br#"
fn on_update(self_ent, _dt) {
    loop {
        let x = 1;
    }
}
"#;
    let recurse_src = br#"
fn dive(n) {
    dive(n + 1)
}
fn on_update(self_ent, _dt) {
    dive(0);
}
"#;
    let worker_src = br#"
fn on_update(self_ent, dt) {
    self_ent.translate(2.5 * dt, 1.0, 0.0);
    debug_draw_line(vec3_zero(), vec3(0.0, 1.0, 0.0), vec3_one());
    log_info("par");
}
"#;

    let run_once = |workers: usize| -> (Vec<Position>, Vec<bool>) {
        let limits = RhaiSandboxLimits {
            max_operations: 500,
            max_call_levels: 8,
            ..RhaiSandboxLimits::default()
        };
        let mut manager = ScriptManager::new();
        manager.set_parallel_worker_count(Some(workers));
        manager.register_backend(Box::new(RhaiBackend::with_limits(limits)));

        let mut world = World::new();
        let mut items = Vec::new();
        for idx in 0..12u64 {
            let path = match idx {
                2 => "loop.rhai",
                7 => "recurse.rhai",
                _ => "worker.rhai",
            };
            let mut stack = ScriptStack::new();
            stack.push(ScriptAttachment::new(
                idx + 1,
                path,
                ScriptLanguageKind::Rhai,
            ));
            items.push((idx + 1, world.spawn((stack, Position::zero()))));
        }

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "loop.rhai" => Some(loop_src.to_vec()),
                "recurse.rhai" => Some(recurse_src.to_vec()),
                "worker.rhai" => Some(worker_src.to_vec()),
                _ => None,
            }
        };

        manager.step_variable_frame(
            &mut make_inputs(&mut world, None, None, &mut event_bus),
            &mut loader,
            0.2,
        );

        let positions = items
            .iter()
            .map(|(_, e)| world.get_copied::<Position>(*e).expect("pos"))
            .collect();
        let faults = items
            .iter()
            .map(|&(id, e)| {
                matches!(
                    manager.status_of(e.to_bits().get(), id),
                    Some(ScriptRuntimeStatus::Faulted { .. })
                )
            })
            .collect();
        (positions, faults)
    };

    let (pos_1, fault_1) = run_once(1);
    let (pos_4, fault_4) = run_once(4);
    assert_eq!(pos_1, pos_4);
    assert_eq!(fault_1, fault_4);
    assert_eq!(
        fault_4,
        vec![
            false, false, true, false, false, false, false, true, false, false, false, false
        ]
    );
    assert_eq!(pos_4[0], Position::new(0.5, 1.0, 0.0));
    assert_eq!(pos_4[2], Position::zero());
    assert_eq!(pos_4[7], Position::zero());
}

#[test]
fn test_rhai_negative_boundaries_hierarchy_look_at_and_parallel_live_queries() {
    // 1. Negative metadata/API boundary validation (NaN, division by zero, bad GUID)
    let bad_src = br#"
/// @range bad..bounds
/// @step -1.0
let val = 1.0;

fn on_update(self_ent, _dt) {
    let v = vec3(1.0, 2.0, 3.0) / 0.0;
    self_ent.set_position(v);
}
"#;
    let bad_guid_src = br#"
fn on_update(self_ent, _dt) {
    let _g = entity_guid("NOT_HEX_GUID");
}
"#;
    let mut backend = RhaiBackend::new();
    backend
        .load_module("bad_div.rhai", bad_src)
        .expect("compile bad_div");
    let descs = backend.describe_properties("bad_div.rhai");
    assert_eq!(descs.len(), 1);
    assert_eq!(descs[0].range, None);
    assert_eq!(descs[0].step, None);

    let mut inst_div = backend
        .instantiate("bad_div.rhai", 1, 1)
        .expect("inst bad_div");
    backend
        .load_module("bad_guid.rhai", bad_guid_src)
        .expect("compile bad_guid");
    let mut inst_guid = backend
        .instantiate("bad_guid.rhai", 2, 1)
        .expect("inst bad_guid");

    let empty_world = World::new();
    struct NoProps;
    impl ae_scripting::host_bridge::ScriptPropertyLookup for NoProps {
        fn get_script_property(&self, _: u64, _: &str) -> Option<ScriptPropertyValue> {
            None
        }
    }
    let no_props = NoProps;
    let mut syms = SymbolInterner::new();
    let mut sched = ae_scripting::HostScheduler::default();
    let mut cmds = Vec::new();
    let mut shapes = Vec::new();
    let mut logs = Vec::new();
    let mut calls = Vec::new();
    let mut ext_cmds = ExtensionCommandQueue::new();
    let mut ctx = ScriptHostContext::direct(
        ScriptReadView {
            world: &empty_world,
            physics: None,
            input: None,
            properties: &no_props,
            global_symbols: None,
            extensions: None,
            player_cache: PlayerLookupCache::Uncached,
            delta_time: 0.016,
            fixed_delta_time: 0.016,
            total_time: 0.0,
            frame_count: 0,
            self_entity_bits: 1,
            self_attachment_id: 1,
            self_lane_idx: 0,
        },
        ScriptDirectOutput {
            symbols: &mut syms,
            scheduler: &mut sched,
            commands: &mut cmds,
            ext_commands: &mut ext_cmds,
            debug_shapes: &mut shapes,
            logs: &mut logs,
            pending_calls: &mut calls,
        },
    );
    assert!(
        inst_div
            .invoke_lifecycle(ScriptLifecyclePhase::Update, &mut ctx)
            .is_err()
    );
    assert!(
        inst_guid
            .invoke_lifecycle(ScriptLifecyclePhase::Update, &mut ctx)
            .is_err()
    );

    // 2. Live-query Rhai script running concurrently across 1 vs 4 parallel worker threads
    let query_worker_src = br#"
fn on_update(self_ent, _dt) {
    let cur = get_position(self_ent);
    look_at(self_ent, vec3(0.0, 0.0, 10.0), vec3(0.0, 1.0, 0.0));
    self_ent.set_position(cur.x + 2.0, cur.y, cur.z + 1.0);
}
"#;
    let run_query_workers = |workers: usize| -> Vec<([u32; 3], [u32; 4])> {
        let mut manager = ScriptManager::new();
        manager.set_parallel_worker_count(Some(workers));
        manager.register_backend(Box::new(RhaiBackend::new()));

        let mut world = World::new();
        let mut ents = Vec::new();
        for idx in 0..12u64 {
            let mut stack = ScriptStack::new();
            stack.push(ScriptAttachment::new(
                idx + 1,
                "q_worker.rhai",
                ScriptLanguageKind::Rhai,
            ));
            ents.push(world.spawn((
                stack,
                Position::new(idx as f32, 0.0, 0.0),
                Rotation::identity(),
            )));
        }
        let mut bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            (path == "q_worker.rhai").then(|| query_worker_src.to_vec())
        };
        manager.step_variable_frame(
            &mut make_inputs(&mut world, None, None, &mut bus),
            &mut loader,
            0.016,
        );
        ents.into_iter()
            .map(|e| {
                let p = world.get_copied::<Position>(e).expect("pos");
                let r = world.get_copied::<Rotation>(e).expect("rot");
                (
                    [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
                    [r.x.to_bits(), r.y.to_bits(), r.z.to_bits(), r.w.to_bits()],
                )
            })
            .collect()
    };

    let res_1 = run_query_workers(1);
    let res_4 = run_query_workers(4);
    assert_eq!(res_1, res_4);
}

#[test]
fn test_dangling_entity_getters_return_unit_without_mutating_recycled_slot() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let victim = world.spawn((
        Position::new(3.0, 4.0, 5.0),
        Rotation::identity(),
        ScriptTag {
            tag: "victim".to_owned(),
        },
    ));
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/dangling_probe.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let observer = world.spawn((stack, Position::new(0.0, 0.0, 0.0)));

    let src = br#"
let saved = entity_invalid();
fn on_start(_self) {
    let list = find_by_tag("victim");
    if list.len() > 0 {
        saved = list[0];
    }
}
fn on_update(_self, _dt) {
    if !is_alive(saved) {
        let p = get_position(saved);
        let wp = get_world_position(saved);
        let v = get_linear_velocity(saved);
        let rq = get_rotation_quat(saved);
        let re = get_rotation_euler(saved);
        let fov = get_camera_fov(saved);
        let lp = get_light_params(saved);
        set_position(saved, 999.0, 999.0, 999.0);
        rotate_y(saved, 45.0);
        if p == () && wp == () && v == () && rq == () && re == () && fov == () && lp == () {
            log_info("DANGLING_UNIT_PASS");
        } else {
            log_error("DANGLING_UNIT_FAIL");
        }
    }
}
"#;
    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/dangling_probe.rhai").then(|| src.to_vec())
    };

    // Frame 1: victim alive -> saved captured.
    manager.step_variable_frame(
        &mut make_inputs(&mut world, None, None, &mut bus),
        &mut loader,
        0.016,
    );
    assert!(world.despawn(victim).is_ok());

    // Reuse slot with new sentinel entity (must keep its exact position cleanly).
    let sentinel = world.spawn((Position::new(10.0, 2.0, 10.0), Rotation::identity()));

    // Frame 2: victim is dead/stale -> all getters return (), writes are safe no-ops.
    manager.step_variable_frame(
        &mut make_inputs(&mut world, None, None, &mut bus),
        &mut loader,
        0.016,
    );
    let logs = manager.drain_logs();
    assert!(logs.iter().any(|l| l.message == "DANGLING_UNIT_PASS"));
    assert!(!logs.iter().any(|l| l.message == "DANGLING_UNIT_FAIL"));
    assert_eq!(
        world
            .get_copied::<Position>(sentinel)
            .expect("sentinel pos"),
        Position::new(10.0, 2.0, 10.0)
    );
    let _ = observer;
}

#[test]
fn test_hot_reload_and_override_with_const_variable_never_panics() {
    let src_v1 = br#"
let MAX_LIMIT = 10;
let counter = 7;
"#;
    let src_v2 = br#"
const MAX_LIMIT = 48;
let counter = 0;
"#;

    let mut backend = RhaiBackend::new();
    backend
        .load_module("Scripts/const_reload.rhai", src_v1)
        .expect("load v1");
    let mut inst_v1 = backend
        .instantiate("Scripts/const_reload.rhai", 1, 1)
        .expect("inst v1");
    let mut symbols = SymbolInterner::new();
    let snap = inst_v1.export_fields(&mut symbols);

    // Hot-reload to v2 where MAX_LIMIT changed from `let` to `const`:
    // import_fields must skip the constant instead of panicking inside rhai::Scope::set_value.
    backend
        .load_module("Scripts/const_reload.rhai", src_v2)
        .expect("load v2");
    let mut inst_v2 = backend
        .instantiate("Scripts/const_reload.rhai", 1, 1)
        .expect("inst v2");
    inst_v2.import_fields(&snap, &symbols);

    assert_eq!(
        inst_v2.read_property("counter"),
        Some(ScriptPropertyValue::Int(7))
    );
    assert_eq!(
        inst_v2.read_property("MAX_LIMIT"),
        Some(ScriptPropertyValue::Int(48))
    );

    // Negative path: Inspector override targeting `const` must return Err instead of panicking.
    let mut overrides = std::collections::BTreeMap::new();
    overrides.insert("MAX_LIMIT".to_string(), ScriptPropertyValue::Int(99));
    let err = inst_v2
        .apply_overrides(&overrides)
        .expect_err("overriding const property must return Err cleanly");
    assert!(err.contains("constant"), "unexpected error: {err}");
}

#[test]
fn test_rhai_top_level_const_accessible_in_helper_functions_after_timer_merge() {
    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/const_helper.rhai",
        ScriptLanguageKind::Rhai,
    ));
    world.spawn((stack,));

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let src = br#"
const MAX_LIMIT = 48;
const TAG_PREFIX = "CAP";

fn compute_capped(n) {
    let cap = if n > MAX_LIMIT { MAX_LIMIT } else { n };
    TAG_PREFIX + ":" + cap
}

fn on_start(_self) {
    log_info(compute_capped(120));
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/const_helper.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, None, None, &mut bus),
        &mut loader,
        0.016,
    );

    let logs = manager.drain_logs();
    assert_eq!(
        logs.len(),
        1,
        "expected exactly 1 log entry without duplicates"
    );
    assert_eq!(logs[0].message, "CAP:48");
    assert!(manager.drain_logs().is_empty());
}
