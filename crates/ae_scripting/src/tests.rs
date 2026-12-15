// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic behavioral, schema-evolution hot-reload, scheduling, host timer/signal,
//! reserved spawn, and negative fault-isolation unit tests for [`crate`].

use crate::{
    MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptBackend, ScriptHostContext, ScriptInstance,
    ScriptLifecyclePhase, ScriptLogLevel, ScriptManager, ScriptPlatformExecutor,
    ScriptStateSnapshot, ScriptTickInputs, SymbolId, SymbolInterner, types::ScriptRuntimeStatus,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::{Entity, World};
use ae_light::Light;
use ae_plugin_api::{
    CameraRig, EntityGuid, Position, Rotation, ScriptAttachment, ScriptLanguageKind,
    ScriptPropertyValue, ScriptStack, ScriptTag,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

type CustomCallLog = Arc<Mutex<Vec<(String, String, Vec<u8>)>>>;

struct MockInstance {
    entity_bits: u64,
    attachment_id: u64,
    script_path: String,
    fields: BTreeMap<String, ScriptPropertyValue>,
    exec_log: Arc<Mutex<Vec<String>>>,
    spawned_target: Arc<Mutex<Option<u64>>>,
    observed_cross_prop: Arc<Mutex<Option<ScriptPropertyValue>>>,
    timers_fired: Arc<Mutex<Vec<String>>>,
    signals_received: Arc<Mutex<Vec<String>>>,
    validated_entities: Arc<Mutex<Vec<u64>>>,
    collisions_received: Arc<Mutex<Vec<(u64, u64, crate::ContactPhase)>>>,
    custom_calls_received: CustomCallLog,
}

struct MockBackend {
    modules: HashMap<String, Vec<u8>>,
    exec_log: Arc<Mutex<Vec<String>>>,
    spawned_target: Arc<Mutex<Option<u64>>>,
    observed_cross_prop: Arc<Mutex<Option<ScriptPropertyValue>>>,
    timers_fired: Arc<Mutex<Vec<String>>>,
    signals_received: Arc<Mutex<Vec<String>>>,
    validated_entities: Arc<Mutex<Vec<u64>>>,
    collisions_received: Arc<Mutex<Vec<(u64, u64, crate::ContactPhase)>>>,
    custom_calls_received: CustomCallLog,
}

impl MockBackend {
    fn new(exec_log: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            modules: HashMap::new(),
            exec_log,
            spawned_target: Arc::new(Mutex::new(None)),
            observed_cross_prop: Arc::new(Mutex::new(None)),
            timers_fired: Arc::new(Mutex::new(Vec::new())),
            signals_received: Arc::new(Mutex::new(Vec::new())),
            validated_entities: Arc::new(Mutex::new(Vec::new())),
            collisions_received: Arc::new(Mutex::new(Vec::new())),
            custom_calls_received: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl ScriptBackend for MockBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Wasm
    }

    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        if bytes == b"CORRUPT" {
            return Err(format!("Corrupt module header in '{script_path}'"));
        }
        self.modules.insert(script_path.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        let Some(bytes) = self.modules.get(script_path) else {
            return Err(format!("Module '{script_path}' not loaded"));
        };
        let mut fields = BTreeMap::new();
        if bytes == b"V1_HERO" {
            fields.insert("hp".to_string(), ScriptPropertyValue::Int(100));
            fields.insert("speed".to_string(), ScriptPropertyValue::Float(5.0));
        } else if bytes == b"V2_HERO" {
            fields.insert("hp".to_string(), ScriptPropertyValue::Int(100));
            fields.insert("stamina".to_string(), ScriptPropertyValue::Float(100.0));
        }
        Ok(Box::new(MockInstance {
            entity_bits,
            attachment_id,
            script_path: script_path.to_owned(),
            fields,
            exec_log: Arc::clone(&self.exec_log),
            spawned_target: Arc::clone(&self.spawned_target),
            observed_cross_prop: Arc::clone(&self.observed_cross_prop),
            timers_fired: Arc::clone(&self.timers_fired),
            signals_received: Arc::clone(&self.signals_received),
            validated_entities: Arc::clone(&self.validated_entities),
            collisions_received: Arc::clone(&self.collisions_received),
            custom_calls_received: Arc::clone(&self.custom_calls_received),
        }))
    }
}

impl ScriptInstance for MockInstance {
    fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        let mut snap = ScriptStateSnapshot::new();
        for (k, v) in &self.fields {
            let sym = symbols.intern(k);
            snap.insert(sym, v.clone());
        }
        snap
    }

    fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        for (name, val) in &mut self.fields {
            if let Some(sym) = symbols.get(name)
                && let Some(old_val) = snapshot.get_matching(sym, val)
            {
                *val = old_val.clone();
            }
        }
    }

    fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        for (k, v) in overrides {
            self.fields.insert(k.clone(), v.clone());
        }
        Ok(())
    }

    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let tag = format!("{}:{}:{:?}", self.script_path, self.attachment_id, phase);
        if let Ok(mut log) = self.exec_log.lock() {
            log.push(tag);
        }

        if self.script_path == "faulty.wasm" && phase == ScriptLifecyclePhase::Update {
            return Err("Exceeded fuel budget".to_string());
        }

        match (self.script_path.as_str(), phase) {
            ("hero.wasm", ScriptLifecyclePhase::Start) => {
                self.fields
                    .insert("hp".to_string(), ScriptPropertyValue::Int(80));
                let timer_sym = ctx.intern("heal_tick");
                let sig_sym = ctx.intern("Alert");
                ctx.schedule_timer(timer_sym, 2.0, true);
                ctx.subscribe_signal(sig_sym);
            }
            ("spawner.wasm", ScriptLifecyclePhase::Update) => {
                let reserved = ctx.spawn_empty();
                ctx.set_position(reserved, [3.0, 4.0, 5.0]);
                ctx.translate(reserved, [1.0, 0.0, 0.0]);
                if let Ok(mut slot) = self.spawned_target.lock() {
                    *slot = Some(reserved);
                }
                self.fields
                    .insert("is_blocking".to_string(), ScriptPropertyValue::Bool(true));
                ctx.debug_draw_line([0.0, 0.0, 0.0], [0.0, 5.0, 0.0], [1.0, 0.0, 0.0]);
                ctx.debug_draw_sphere([1.0, 1.0, 1.0], 2.0, [0.0, 1.0, 0.0]);
                ctx.log_info("spawned reserved entity cleanly");
            }
            ("observer.wasm", ScriptLifecyclePhase::Update) => {
                let prop_sym = ctx.intern("is_blocking");
                let tag_sym = ctx.intern("HeroTag");
                let tagged = ctx.find_by_tag(tag_sym);
                if let Some(&target) = tagged.first() {
                    let val = ctx.get_script_property(target, prop_sym);
                    if let Ok(mut out) = self.observed_cross_prop.lock() {
                        *out = val;
                    }
                }
            }
            ("validator.wasm", ScriptLifecyclePhase::Validate) => {
                if let Ok(mut validated) = self.validated_entities.lock() {
                    validated.push(self.entity_bits);
                }
                ctx.set_position(self.entity_bits, [9.0, 0.0, 0.0]);
            }
            ("caller.wasm", ScriptLifecyclePhase::Update) => {
                let prefab_sym = ctx.intern("Prefabs/Crate.aeprefab");
                let invalid = ctx.spawn_prefab_with_rotation(
                    prefab_sym,
                    [1.0, 2.0, 3.0],
                    [f32::NAN, 0.0, 0.0, 1.0],
                );
                if invalid == 0 {
                    let rot = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
                    let spawned_bits = ctx.spawn_prefab_with_rotation(
                        prefab_sym,
                        [1.0, 2.0, 3.0],
                        [rot.x, rot.y, rot.z, rot.w],
                    );
                    if let Ok(mut slot) = self.spawned_target.lock() {
                        *slot = Some(spawned_bits);
                    }
                }
                let target_tag = ctx.intern("TargetTag");
                if let Some(&target_bits) = ctx.find_by_tag(target_tag).first()
                    && let (Some((color, intensity)), Some(fov)) = (
                        ctx.get_light_params(target_bits),
                        ctx.get_camera_fov(target_bits),
                    )
                {
                    let summary = format!(
                        "{:.2},{:.2},{:.2}:{:.1}:{:.1}:f{}:dt{:.2}",
                        color[0],
                        color[1],
                        color[2],
                        intensity,
                        fov,
                        ctx.read.frame_count,
                        ctx.read.fixed_delta_time
                    );
                    let script_sym = ctx.intern("target.wasm");
                    let fn_sym = ctx.intern("on_damage");
                    let oversized = vec![1u8; MAX_CUSTOM_CALL_PAYLOAD_BYTES + 1];
                    let rejected_oversized =
                        ctx.call_script_fn(target_bits, script_sym, fn_sym, &oversized);
                    let rejected_zero = ctx.call_script_fn(0, script_sym, fn_sym, b"bad");
                    if !rejected_oversized && !rejected_zero {
                        ctx.call_script_fn(target_bits, script_sym, fn_sym, summary.as_bytes());
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn invoke_collision(
        &mut self,
        other_bits: u64,
        _normal: [f32; 3],
        _impulse: f32,
        phase: crate::ContactPhase,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Ok(mut cols) = self.collisions_received.lock() {
            cols.push((self.entity_bits, other_bits, phase));
        }
        Ok(())
    }

    fn invoke_signal(
        &mut self,
        signal: &crate::HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let name = ctx.resolve_symbol(signal.signal_sym).unwrap_or("?");
        if let Ok(mut rec) = self.signals_received.lock() {
            rec.push(format!("{}:{}", self.script_path, name));
        }
        Ok(())
    }

    fn invoke_timer(
        &mut self,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let name = ctx.resolve_symbol(timer_sym).unwrap_or("?");
        if let Ok(mut rec) = self.timers_fired.lock() {
            rec.push(format!("{}:{name}", self.script_path));
        }
        Ok(())
    }

    fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        if let Ok(mut calls) = self.custom_calls_received.lock() {
            calls.push((
                self.script_path.clone(),
                fn_name.to_string(),
                payload.to_vec(),
            ));
        }
        Ok(Vec::new())
    }
}

#[test]
fn test_hot_reload_preserves_matching_fields_timers_and_signals() {
    let exec_log = Arc::new(Mutex::new(Vec::new()));
    let timers_fired = Arc::new(Mutex::new(Vec::new()));
    let signals_received = Arc::new(Mutex::new(Vec::new()));

    let mut backend = MockBackend::new(Arc::clone(&exec_log));
    backend.timers_fired = Arc::clone(&timers_fired);
    backend.signals_received = Arc::clone(&signals_received);
    backend
        .load_module("hero.wasm", b"V1_HERO")
        .expect("load v1");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(backend));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    let mut hero_att = ScriptAttachment::new(10, "hero.wasm", ScriptLanguageKind::Wasm);
    hero_att
        .overrides
        .insert("damage".to_string(), ScriptPropertyValue::Float(25.0));
    stack.push(hero_att);
    let hero_ent = world.spawn((stack, EntityGuid::from_raw(1)));
    let hero_bits = hero_ent.to_bits().get();

    let mut event_bus = DynamicEventBus::new();
    let mut no_load = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { None };

    // Frame 1: Start sets hp=80, schedules 2.0s timer, subscribes "Alert"; step dt=1.0 -> 1.0s left.
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut no_load,
        1.0,
    );
    assert_eq!(manager.scheduler().active_timers().len(), 1);
    assert!((manager.scheduler().active_timers()[0].remaining_sec - 1.0).abs() < 1e-5);
    assert!(timers_fired.lock().expect("lock").is_empty());

    // Atomic reload to V2_HERO (speed removed, stamina added with default 100.0, hp kept at 80).
    let swapped = manager
        .swap_reloaded_module(ScriptLanguageKind::Wasm, "hero.wasm", b"V2_HERO", &world)
        .expect("reload v2");
    assert_eq!(swapped, 1);
    assert_eq!(manager.reload_count(hero_bits, 10), Some(1));

    // Verify timer was preserved across reload & broadcast signal routes cleanly next frame.
    assert!((manager.scheduler().active_timers()[0].remaining_sec - 1.0).abs() < 1e-5);
    let alert_sym = manager.symbols_mut().intern("Alert");
    manager.scheduler_mut().push_signal(crate::HostSignal {
        sender_bits: 0,
        target_bits: None,
        signal_sym: alert_sym,
        payload: [1.0, 0.0, 0.0, 0.0],
    });

    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut no_load,
        1.0,
    );

    assert_eq!(
        timers_fired.lock().expect("lock").as_slice(),
        &["hero.wasm:heal_tick"]
    );
    assert_eq!(
        signals_received.lock().expect("lock").as_slice(),
        &["hero.wasm:Alert"]
    );
    assert_eq!(
        manager.get_cached_property(hero_bits, "hp"),
        Some(ScriptPropertyValue::Int(80))
    );
    assert_eq!(
        manager.get_cached_property(hero_bits, "stamina"),
        Some(ScriptPropertyValue::Float(100.0))
    );
    assert_eq!(manager.get_cached_property(hero_bits, "speed"), None);
    assert_eq!(
        manager.get_cached_property(hero_bits, "damage"),
        Some(ScriptPropertyValue::Float(25.0))
    );
}

#[test]
fn test_deterministic_execution_order_and_stack_order() {
    let exec_log = Arc::new(Mutex::new(Vec::new()));
    let mut backend = MockBackend::new(Arc::clone(&exec_log));
    backend.load_module("a.wasm", b"OK").expect("load a");
    backend.load_module("b.wasm", b"OK").expect("load b");
    backend.load_module("c.wasm", b"OK").expect("load c");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(backend));

    let mut world = World::new();
    let mut s_late = ScriptStack::new();
    let mut att_late = ScriptAttachment::new(1, "c.wasm", ScriptLanguageKind::Wasm);
    att_late.execution_order = 50;
    s_late.push(att_late);
    world.spawn((s_late,));

    let mut s_mid = ScriptStack::new();
    let mut att_mid_0 = ScriptAttachment::new(2, "b.wasm", ScriptLanguageKind::Wasm);
    att_mid_0.execution_order = 0;
    let mut att_mid_1 = ScriptAttachment::new(3, "a.wasm", ScriptLanguageKind::Wasm);
    att_mid_1.execution_order = 0;
    s_mid.push(att_mid_0);
    s_mid.push(att_mid_1);
    world.spawn((s_mid,));

    let mut s_early = ScriptStack::new();
    let mut att_early = ScriptAttachment::new(4, "a.wasm", ScriptLanguageKind::Wasm);
    att_early.execution_order = -10;
    s_early.push(att_early);
    world.spawn((s_early,));

    let mut event_bus = DynamicEventBus::new();
    let mut no_load = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { None };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut no_load,
        1.0 / 60.0,
    );

    let log = exec_log.lock().expect("lock");
    let updates: Vec<&str> = log
        .iter()
        .filter(|s| s.ends_with(":Update"))
        .map(String::as_str)
        .collect();
    assert_eq!(
        updates,
        vec![
            "a.wasm:4:Update",
            "b.wasm:2:Update",
            "a.wasm:3:Update",
            "c.wasm:1:Update",
        ]
    );
}

#[test]
fn test_same_frame_reserved_spawn_cross_script_read_and_debug_draw() {
    let exec_log = Arc::new(Mutex::new(Vec::new()));
    let spawned_target = Arc::new(Mutex::new(None));
    let observed_cross = Arc::new(Mutex::new(None));

    let mut backend = MockBackend::new(Arc::clone(&exec_log));
    backend.spawned_target = Arc::clone(&spawned_target);
    backend.observed_cross_prop = Arc::clone(&observed_cross);
    backend
        .load_module("spawner.wasm", b"OK")
        .expect("load spawner");
    backend
        .load_module("observer.wasm", b"OK")
        .expect("load observer");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(backend));

    let mut world = World::new();
    let mut spawner_stack = ScriptStack::new();
    let mut spawner_att = ScriptAttachment::new(10, "spawner.wasm", ScriptLanguageKind::Wasm);
    spawner_att.execution_order = 0;
    spawner_att
        .overrides
        .insert("is_blocking".to_string(), ScriptPropertyValue::Bool(false));
    spawner_stack.push(spawner_att);
    world.spawn((spawner_stack, ScriptTag::new("HeroTag")));

    let mut obs_stack = ScriptStack::new();
    let mut obs_att = ScriptAttachment::new(11, "observer.wasm", ScriptLanguageKind::Wasm);
    obs_att.execution_order = 10;
    obs_stack.push(obs_att);
    world.spawn((obs_stack,));

    let mut event_bus = DynamicEventBus::new();
    let mut no_load = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { None };

    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut no_load,
        1.0 / 60.0,
    );

    let spawned_bits = spawned_target
        .lock()
        .expect("lock")
        .expect("reserved spawn bits");
    let spawned_ent = ae_ecs::Entity::from_bits(spawned_bits).expect("valid entity");
    let pos = world
        .get_copied::<Position>(spawned_ent)
        .expect("spawned pos");
    assert_eq!(pos, Position::new(4.0, 4.0, 5.0));

    assert_eq!(
        *observed_cross.lock().expect("lock"),
        Some(ScriptPropertyValue::Bool(true))
    );

    let logs = manager.drain_logs();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].level, ScriptLogLevel::Info);
    assert!(logs[0].source_file.is_some());
    assert!(logs[0].source_line.is_some());

    let verts = manager.take_debug_line_vertices();
    assert!(verts.len() > 2);
    assert!(manager.take_debug_line_vertices().is_empty());
}

#[test]
fn test_fault_isolation_negative_inputs_edit_validate_and_mode_reset() {
    let exec_log = Arc::new(Mutex::new(Vec::new()));
    let validated = Arc::new(Mutex::new(Vec::new()));

    let mut backend = MockBackend::new(Arc::clone(&exec_log));
    backend.validated_entities = Arc::clone(&validated);
    assert!(backend.load_module("bad.wasm", b"CORRUPT").is_err());
    backend
        .load_module("faulty.wasm", b"OK")
        .expect("load faulty");
    backend
        .load_module("validator.wasm", b"OK")
        .expect("load validator");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(backend));

    // Reject invalid negative/NaN timers cleanly.
    let bad_sym = manager.symbols_mut().intern("");
    assert!(bad_sym.is_invalid());
    let valid_sym = manager.symbols_mut().intern("tick");
    manager
        .scheduler_mut()
        .schedule_timer(0, 1, valid_sym, 1.0, false);
    manager
        .scheduler_mut()
        .schedule_timer(1, 1, valid_sym, f32::NAN, true);
    manager
        .scheduler_mut()
        .schedule_timer(1, 1, valid_sym, -5.0, false);
    assert!(manager.scheduler().active_timers().is_empty());

    let mut world = World::new();
    let mut bad_stack = ScriptStack::new();
    bad_stack.push(ScriptAttachment::new(
        1,
        "faulty.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let faulty_ent = world.spawn((bad_stack,));

    let mut val_stack = ScriptStack::new();
    val_stack.push(ScriptAttachment::new(
        2,
        "validator.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let val_ent = world.spawn((val_stack, Position::zero()));

    let mut event_bus = DynamicEventBus::new();
    let mut no_load = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { None };

    // Edit-time validate moves validator_ent without running Play mode Update.
    manager.invoke_on_validate(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        val_ent,
        2,
        &mut no_load,
    );
    assert_eq!(
        world.get_copied::<Position>(val_ent),
        Ok(Position::new(9.0, 0.0, 0.0))
    );

    // Play frame faults faulty.wasm on Update while validator.wasm still succeeds.
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut no_load,
        1.0 / 60.0,
    );

    assert!(matches!(
        manager.status_of(faulty_ent.to_bits().get(), 1),
        Some(ScriptRuntimeStatus::Faulted { .. })
    ));
    assert_eq!(
        manager.status_of(val_ent.to_bits().get(), 2),
        Some(&ScriptRuntimeStatus::Running)
    );
    assert_eq!(manager.budget_snapshot().total_faulted, 1);
    assert_eq!(manager.budget_snapshot().total_instances, 2);

    // Clearing fault and resetting Play -> Edit cleans all live instances & state.
    assert!(manager.reset_fault(faulty_ent.to_bits().get(), 1));
    manager.reset_for_mode_transition();
    assert!(manager.status_of(faulty_ent.to_bits().get(), 1).is_none());
    assert_eq!(manager.budget_snapshot().total_instances, 0);
}

struct MockPlatformRecorder {
    spawned_prefabs: Vec<(Entity, String, [f32; 3])>,
}

impl ScriptPlatformExecutor for MockPlatformRecorder {
    fn spawn_prefab(
        &mut self,
        world: &mut World,
        reserved_root: Entity,
        path: &str,
        position: [f32; 3],
    ) -> Result<(), String> {
        let _ = world.insert_one(
            reserved_root,
            Position::new(position[0], position[1], position[2]),
        );
        self.spawned_prefabs
            .push((reserved_root, path.to_string(), position));
        Ok(())
    }

    fn play_audio(&mut self, _clip_path: &str, _volume: f32, _pitch: f32) {}
}

#[test]
fn test_custom_script_calls_prefab_rotation_and_component_read_queries() {
    let exec_log = Arc::new(Mutex::new(Vec::new()));
    let custom_calls = Arc::new(Mutex::new(Vec::new()));
    let spawned_target = Arc::new(Mutex::new(None));
    let mut backend = MockBackend::new(exec_log);
    backend.custom_calls_received = Arc::clone(&custom_calls);
    backend.spawned_target = Arc::clone(&spawned_target);
    backend.load_module("caller.wasm", b"OK").expect("load");
    backend.load_module("target.wasm", b"OK").expect("load");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(backend));

    let mut world = World::new();
    let mut target_stack = ScriptStack::new();
    target_stack.push(ScriptAttachment::new(
        10,
        "target.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let light = Light {
        color: [0.25, 0.5, 0.75],
        intensity: 4.5,
        ..Light::default()
    };
    let _target_ent = world.spawn((
        target_stack,
        ScriptTag {
            tag: "TargetTag".to_string(),
        },
        light,
        CameraRig {
            fov_y: 72.0,
            ..CameraRig::default()
        },
    ));

    let mut caller_stack = ScriptStack::new();
    caller_stack.push(ScriptAttachment::new(
        11,
        "caller.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let _caller_ent = world.spawn((caller_stack,));

    let mut event_bus = DynamicEventBus::new();
    let mut no_load = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { None };
    let mut platform = MockPlatformRecorder {
        spawned_prefabs: Vec::new(),
    };

    manager.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: Some(&mut platform),
        },
        0.02,
    );
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: Some(&mut platform),
        },
        &mut no_load,
        1.0 / 60.0,
    );

    let spawned_bits = spawned_target
        .lock()
        .expect("lock")
        .expect("spawned prefab");
    let spawned_ent = Entity::from_bits(spawned_bits).expect("valid entity");
    let rot = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let applied_rot = world
        .get_copied::<Rotation>(spawned_ent)
        .expect("rotation applied on prefab spawn");
    assert!((applied_rot.y - rot.y).abs() < 1e-4);
    assert_eq!(platform.spawned_prefabs.len(), 1);
    assert_eq!(
        *custom_calls.lock().expect("lock"),
        vec![(
            "target.wasm".to_string(),
            "on_damage".to_string(),
            b"0.25,0.50,0.75:4.5:72.0:f1:dt0.02".to_vec()
        )]
    );
}

#[test]
fn test_prefab_clones_sharing_attachment_id_keep_signal_subscriptions_on_despawn() {
    let mut syms = crate::SymbolInterner::new();
    let trap_sig = syms.intern("trap_zap");
    let mut sched = crate::HostScheduler::new();

    // Two distinct prefab entities sharing identical prefab attachment_id = 201.
    let clone_a = 1001_u64;
    let clone_b = 1002_u64;
    let shared_att_id = 201_u64;

    sched.subscribe_signal(clone_a, shared_att_id, trap_sig);
    sched.subscribe_signal(clone_b, shared_att_id, trap_sig);
    assert!(sched.is_subscribed(clone_a, shared_att_id, trap_sig));
    assert!(sched.is_subscribed(clone_b, shared_att_id, trap_sig));

    // Negative boundary: entity_bits == 0 or invalid symbol must be rejected safely.
    sched.subscribe_signal(0, shared_att_id, trap_sig);
    assert!(!sched.is_subscribed(0, shared_att_id, trap_sig));

    // Despawning clone_a must ONLY remove clone_a's subscription, leaving clone_b subscribed.
    sched.remove_attachment(clone_a, shared_att_id);
    assert!(!sched.is_subscribed(clone_a, shared_att_id, trap_sig));
    assert!(sched.is_subscribed(clone_b, shared_att_id, trap_sig));

    // Unsubscribing clone_b clears clone_b without touching other state.
    sched.unsubscribe_signal(clone_b, shared_att_id, trap_sig);
    assert!(!sched.is_subscribed(clone_b, shared_att_id, trap_sig));
}
