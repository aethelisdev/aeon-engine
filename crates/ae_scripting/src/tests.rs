// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic behavioral, schema-evolution hot-reload, scheduling, host timer/signal,
//! reserved spawn, and negative fault-isolation unit tests for [`crate`].

use crate::{
    BackendInstanceHandle, ScriptBackend, ScriptHostContext, ScriptLifecyclePhase, ScriptLogLevel,
    ScriptManager, ScriptStateSnapshot, ScriptTickInputs, SymbolId, SymbolInterner,
    types::ScriptRuntimeStatus,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, Position, ScriptAttachment, ScriptLanguageKind, ScriptPropertyValue, ScriptStack,
    ScriptTag,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

struct MockInstance {
    entity_bits: u64,
    attachment_id: u64,
    script_path: String,
    fields: BTreeMap<String, ScriptPropertyValue>,
}

struct MockBackend {
    next_id: u64,
    modules: HashMap<String, Vec<u8>>,
    instances: HashMap<BackendInstanceHandle, MockInstance>,
    exec_log: Arc<Mutex<Vec<String>>>,
    spawned_target: Arc<Mutex<Option<u64>>>,
    observed_cross_prop: Arc<Mutex<Option<ScriptPropertyValue>>>,
    timers_fired: Arc<Mutex<Vec<String>>>,
    signals_received: Arc<Mutex<Vec<String>>>,
    validated_entities: Arc<Mutex<Vec<u64>>>,
    collisions_received: Arc<Mutex<Vec<(u64, u64, bool)>>>,
}

impl MockBackend {
    fn new(exec_log: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            next_id: 1,
            modules: HashMap::new(),
            instances: HashMap::new(),
            exec_log,
            spawned_target: Arc::new(Mutex::new(None)),
            observed_cross_prop: Arc::new(Mutex::new(None)),
            timers_fired: Arc::new(Mutex::new(Vec::new())),
            signals_received: Arc::new(Mutex::new(Vec::new())),
            validated_entities: Arc::new(Mutex::new(Vec::new())),
            collisions_received: Arc::new(Mutex::new(Vec::new())),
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
    ) -> Result<BackendInstanceHandle, String> {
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
        let handle = BackendInstanceHandle(self.next_id);
        self.next_id += 1;
        self.instances.insert(
            handle,
            MockInstance {
                entity_bits,
                attachment_id,
                script_path: script_path.to_owned(),
                fields,
            },
        );
        Ok(handle)
    }

    fn export_fields(
        &mut self,
        instance: BackendInstanceHandle,
        symbols: &mut SymbolInterner,
    ) -> ScriptStateSnapshot {
        let mut snap = ScriptStateSnapshot::new();
        if let Some(inst) = self.instances.get(&instance) {
            for (k, v) in &inst.fields {
                let sym = symbols.intern(k);
                snap.insert(sym, v.clone());
            }
        }
        snap
    }

    fn import_fields(
        &mut self,
        instance: BackendInstanceHandle,
        snapshot: &ScriptStateSnapshot,
        symbols: &SymbolInterner,
    ) {
        if let Some(inst) = self.instances.get_mut(&instance) {
            for (name, val) in &mut inst.fields {
                if let Some(sym) = symbols.get(name)
                    && let Some(old_val) = snapshot.get_matching(sym, val)
                {
                    *val = old_val.clone();
                }
            }
        }
    }

    fn apply_overrides(
        &mut self,
        instance: BackendInstanceHandle,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        if let Some(inst) = self.instances.get_mut(&instance) {
            for (k, v) in overrides {
                inst.fields.insert(k.clone(), v.clone());
            }
        }
        Ok(())
    }

    fn invoke_lifecycle(
        &mut self,
        instance: BackendInstanceHandle,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let inst = self
            .instances
            .get_mut(&instance)
            .ok_or_else(|| "Missing mock instance".to_string())?;
        let tag = format!("{}:{}:{:?}", inst.script_path, inst.attachment_id, phase);
        if let Ok(mut log) = self.exec_log.lock() {
            log.push(tag);
        }

        if inst.script_path == "faulty.wasm" && phase == ScriptLifecyclePhase::Update {
            return Err("Exceeded fuel budget".to_string());
        }

        match (inst.script_path.as_str(), phase) {
            ("hero.wasm", ScriptLifecyclePhase::Start) => {
                inst.fields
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
                inst.fields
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
                    validated.push(inst.entity_bits);
                }
                ctx.set_position(inst.entity_bits, [9.0, 0.0, 0.0]);
            }
            _ => {}
        }
        Ok(())
    }

    fn invoke_collision(
        &mut self,
        instance: BackendInstanceHandle,
        other_bits: u64,
        _normal: [f32; 3],
        _impulse: f32,
        is_enter: bool,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(inst) = self.instances.get(&instance)
            && let Ok(mut cols) = self.collisions_received.lock()
        {
            cols.push((inst.entity_bits, other_bits, is_enter));
        }
        Ok(())
    }

    fn invoke_signal(
        &mut self,
        instance: BackendInstanceHandle,
        signal: &crate::HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let name = ctx.symbols.resolve(signal.signal_sym).unwrap_or("?");
        if let Some(inst) = self.instances.get(&instance)
            && let Ok(mut rec) = self.signals_received.lock()
        {
            rec.push(format!("{}:{}", inst.script_path, name));
        }
        Ok(())
    }

    fn invoke_timer(
        &mut self,
        instance: BackendInstanceHandle,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let name = ctx.symbols.resolve(timer_sym).unwrap_or("?");
        if let Some(inst) = self.instances.get(&instance)
            && let Ok(mut rec) = self.timers_fired.lock()
        {
            rec.push(format!("{}:{name}", inst.script_path));
        }
        Ok(())
    }

    fn destroy_instance(&mut self, instance: BackendInstanceHandle) {
        self.instances.remove(&instance);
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