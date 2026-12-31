// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests for selective script pruning (including stale event/call/signal queues),
//! `on_destroy` / `EntityDestroyEvent` / `on_awake` hook dispatch, fault isolation, and
//! deterministic broadcast extension hooks with deferred teardown command flushing.

use crate::backend::{ScriptBackend, ScriptInstance};
use crate::host_bridge::ScriptHostContext;
use crate::host_bridge::scene::{
    EntityAwakeEvent, EntityDestroyEvent, SceneScriptCommand, SceneScriptEvent, SessionValue,
};
use crate::manager::{ScriptManager, ScriptTickInputs};
use crate::scheduler::HostSignal;
use crate::types::{
    ContactPhase, JointBrokenScriptEvent2D, ScriptCollisionEvent, ScriptCustomCall,
    ScriptLifecyclePhase, ScriptTriggerEvent,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    EngineModule, PersistAcrossScenes, SceneHandle, SceneLoadMode, ScriptAttachment,
    ScriptLanguageKind, ScriptPropertyValue, ScriptStack,
};
use std::any::Any;
use std::sync::{Arc, Mutex};

struct RecordingInstance {
    label: String,
    entity_bits: u64,
    wants_awake: bool,
    wants_destroy_ev: bool,
    fail_on_phase: bool,
    trace: Arc<Mutex<Vec<String>>>,
}

impl ScriptInstance for RecordingInstance {
    fn wants_awake_hook(&self) -> bool {
        self.wants_awake
    }

    fn wants_destroy_event(&self) -> bool {
        self.wants_destroy_ev
    }

    fn export_fields(
        &mut self,
        _symbols: &mut crate::symbols::SymbolInterner,
    ) -> crate::types::ScriptStateSnapshot {
        self.trace
            .lock()
            .expect("trace lock")
            .push(format!("export_fields:{}", self.label));
        crate::types::ScriptStateSnapshot::new()
    }

    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if phase == ScriptLifecyclePhase::Destroy {
            if self.fail_on_phase {
                return Err("boom_destroy".to_owned());
            }
            let alive = ctx.is_alive(self.entity_bits);
            self.trace
                .lock()
                .expect("trace lock")
                .push(format!("destroy:{}:alive={alive}", self.label));
            if self.label == "level_a" {
                let cmd = SceneScriptCommand::session_set("last_hp", SessionValue::Int(42))
                    .expect("valid session set");
                ctx.push_extension_command(cmd);
            }
        }
        Ok(())
    }

    fn invoke_extension_hook(
        &mut self,
        hook: &dyn Any,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(ev) = hook.downcast_ref::<EntityAwakeEvent>() {
            self.trace
                .lock()
                .expect("trace lock")
                .push(format!("awake:{}:{}", self.label, ev.entity_bits));
        }
        if let Some(ev) = hook.downcast_ref::<EntityDestroyEvent>() {
            self.trace
                .lock()
                .expect("trace lock")
                .push(format!("destroy_ev:{}:{}", self.label, ev.entity_bits));
        }
        if let Some(ev) = hook.downcast_ref::<SceneScriptEvent>() {
            if self.fail_on_phase {
                return Err("boom_broadcast".to_owned());
            }
            match ev {
                SceneScriptEvent::Loaded { handle, name, mode } => {
                    self.trace.lock().expect("trace lock").push(format!(
                        "loaded:{}:{}:{name}:{mode:?}",
                        self.label, handle.0
                    ));
                    ctx.push_extension_command(SceneScriptCommand::SetActiveScene {
                        scene_handle: *handle,
                    });
                }
                SceneScriptEvent::Unloading { handle, name } => {
                    self.trace
                        .lock()
                        .expect("trace lock")
                        .push(format!("unloading:{}:{}:{name}", self.label, handle.0));
                    ctx.spawn_empty();
                }
                SceneScriptEvent::Unloaded { handle, name } => {
                    self.trace
                        .lock()
                        .expect("trace lock")
                        .push(format!("unloaded:{}:{}:{name}", self.label, handle.0));
                }
                SceneScriptEvent::ActiveSceneChanged { prev, next } => {
                    self.trace.lock().expect("trace lock").push(format!(
                        "active_changed:{}:{}>{}",
                        self.label, prev.0, next.0
                    ));
                }
                SceneScriptEvent::LoadFailed { .. } => {}
            }
        }
        Ok(())
    }
}

struct RecordingBackend {
    trace: Arc<Mutex<Vec<String>>>,
}

impl ScriptBackend for RecordingBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Rhai
    }

    fn load_module(&mut self, _script_path: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        Ok(Box::new(RecordingInstance {
            label: script_path.to_owned(),
            entity_bits,
            wants_awake: script_path != "no_awake",
            wants_destroy_ev: script_path == "level_a",
            fail_on_phase: script_path == "faulty",
            trace: Arc::clone(&self.trace),
        }))
    }
}

fn attach_script(world: &mut World, entity: ae_ecs::Entity, path: &str, order: i32, aid: u64) {
    let mut stack = ScriptStack::default();
    let mut att = ScriptAttachment::new(aid, path.to_owned(), ScriptLanguageKind::Rhai);
    att.execution_order = order;
    att.overrides
        .insert("tag".to_owned(), ScriptPropertyValue::Int(order as i64));
    stack.entries.push(att);
    let _ = world.insert_one(entity, stack);
}

#[test]
fn selective_prune_preserves_persistent_state_and_drops_stale_queues() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RecordingBackend {
        trace: Arc::clone(&trace),
    }));

    let mut world = World::new();
    let persistent = world.spawn((PersistAcrossScenes::unique(),));
    let transient = world.spawn(());
    let faulty = world.spawn(());
    attach_script(&mut world, persistent, "game_mgr", 0, 1);
    attach_script(&mut world, transient, "level_a", 10, 2);
    attach_script(&mut world, faulty, "faulty", 5, 3);

    let mut loader = |_path: &str, _lang: ScriptLanguageKind| Some(Vec::new());
    mgr.sync_instances(&world, &mut loader);
    trace.lock().expect("trace lock").clear();

    let timer_sym = mgr.symbols_mut().intern("tick");
    let sig_sym = mgr.symbols_mut().intern("wave");
    let fn_sym = mgr.symbols_mut().intern("ping");
    let p_bits = persistent.to_bits().get();
    let t_bits = transient.to_bits().get();
    let f_bits = faulty.to_bits().get();
    mgr.scheduler_mut()
        .schedule_timer(p_bits, 1, timer_sym, 5.0, true);
    mgr.scheduler_mut()
        .schedule_timer(t_bits, 2, timer_sym, 5.0, true);
    mgr.scheduler_mut().subscribe_signal(p_bits, 1, sig_sym);
    mgr.scheduler_mut().subscribe_signal(t_bits, 2, sig_sym);
    mgr.scheduler_mut().push_signal(HostSignal {
        sender_bits: p_bits,
        target_bits: Some(t_bits),
        signal_sym: sig_sym,
        payload: [0.0; 4],
    });
    mgr.scheduler_mut().push_signal(HostSignal {
        sender_bits: p_bits,
        target_bits: None,
        signal_sym: sig_sym,
        payload: [1.0; 4],
    });
    mgr.test_inject_pending_events(
        ScriptCollisionEvent {
            entity_a_bits: p_bits,
            entity_b_bits: t_bits,
            normal: [0.0, 1.0, 0.0],
            impulse: 1.0,
            phase: ContactPhase::Enter,
        },
        ScriptCollisionEvent {
            entity_a_bits: p_bits,
            entity_b_bits: t_bits,
            normal: [0.0, 1.0, 0.0],
            impulse: 0.0,
            phase: ContactPhase::Exit,
        },
        ScriptTriggerEvent {
            entity_a_bits: t_bits,
            entity_b_bits: f_bits,
            phase: ContactPhase::Enter,
        },
        JointBrokenScriptEvent2D {
            owner_entity_bits: t_bits,
            connected_entity_bits: p_bits,
            dynamic_joint_id: 1,
            peak_force: 10.0,
            peak_torque: 2.0,
        },
        vec![
            ScriptCustomCall {
                target_entity_bits: t_bits,
                script_sym: crate::symbols::SymbolId::INVALID,
                fn_sym,
                payload: Vec::new(),
            },
            ScriptCustomCall {
                target_entity_bits: p_bits,
                script_sym: crate::symbols::SymbolId::INVALID,
                fn_sym,
                payload: Vec::new(),
            },
        ],
    );
    mgr.scheduler_mut()
        .schedule_timer(u64::MAX - 1, 99, timer_sym, 1.0, false);

    let mut bus = DynamicEventBus::new();
    {
        let mut inputs = ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        };
        mgr.dispatch_destroy_hooks(&mut inputs, &[faulty, transient], 1.0 / 60.0);
    }
    // Faulty script isolates cleanly; transient still runs Destroy + DestroyEvent without export_fields.
    let recorded = trace.lock().expect("trace lock").clone();
    assert_eq!(
        recorded,
        vec![
            "destroy:level_a:alive=true".to_owned(),
            format!("destroy_ev:level_a:{t_bits}"),
        ]
    );
    assert_eq!(
        mgr.drain_extension_commands::<SceneScriptCommand>(),
        vec![SceneScriptCommand::SessionSet {
            key: "last_hp".to_owned(),
            value: SessionValue::Int(42),
        }]
    );

    let _ = world.despawn(transient);
    let _ = world.despawn(faulty);
    assert_eq!(mgr.prune_despawned_entities(&world), 2);

    assert!(mgr.status_of(p_bits, 1).is_some());
    assert!(mgr.status_of(t_bits, 2).is_none());
    assert_eq!(mgr.scheduler().active_timers().len(), 1);
    assert_eq!(mgr.scheduler().active_timers()[0].entity_bits, p_bits);
    assert!(mgr.scheduler().is_subscribed(p_bits, 1, sig_sym));
    assert!(!mgr.scheduler().is_subscribed(t_bits, 2, sig_sym));
    assert!(mgr.get_cached_property(p_bits, "tag").is_some());
    assert!(mgr.get_cached_property(t_bits, "tag").is_none());

    // Enter collision involving dead entity dropped; Exit kept for surviving persistent entity.
    assert_eq!(
        mgr.test_pending_queue_counts(),
        (1, Some(ContactPhase::Exit), 0, 0, vec![p_bits])
    );
    let remaining_signals = mgr.scheduler_mut().drain_signals();
    assert_eq!(remaining_signals.len(), 1);
    assert_eq!(remaining_signals[0].target_bits, None);
}

#[test]
fn awake_sync_wants_guard_and_deferred_teardown_broadcast_behave_cleanly() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RecordingBackend {
        trace: Arc::clone(&trace),
    }));

    let mut world = World::new();
    let ent_late = world.spawn(());
    let ent_early = world.spawn(());
    let ent_no_awake = world.spawn(());
    let ent_faulty = world.spawn(());
    attach_script(&mut world, ent_late, "late_script", 20, 1);
    attach_script(&mut world, ent_early, "early_script", -5, 2);
    attach_script(&mut world, ent_no_awake, "no_awake", 0, 3);
    attach_script(&mut world, ent_faulty, "faulty", -10, 4);

    let mut loader = |_path: &str, _lang: ScriptLanguageKind| Some(Vec::new());
    let mut bus = DynamicEventBus::new();
    bus.set_module_enabled(EngineModule::Scripting, false);
    {
        let mut inputs = ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        };
        mgr.sync_and_dispatch_awake_hooks(
            &mut inputs,
            &[ent_late, ent_early, ent_no_awake],
            0.016,
            &mut loader,
        );
    }
    assert!(trace.lock().expect("trace lock").is_empty());

    bus.set_module_enabled(EngineModule::Scripting, true);
    trace.lock().expect("trace lock").clear();
    let initial_entity_count = world.len();
    {
        let mut inputs = ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        };
        // `sync_and_dispatch_awake_hooks` syncs unsynced newly spawned entities and skips `no_awake`.
        mgr.sync_and_dispatch_awake_hooks(
            &mut inputs,
            &[ent_late, ent_early, ent_no_awake],
            0.016,
            &mut loader,
        );
        // Teardown broadcast with `flush_world_commands = false` isolates faulty script and defers `spawn_empty`.
        mgr.dispatch_broadcast_extension_hook_with_flush(
            &mut inputs,
            &SceneScriptEvent::Unloading {
                handle: SceneHandle(2),
                name: "Ep1".to_owned(),
            },
            0.016,
            false,
        );
    }
    assert_eq!(world.len(), initial_entity_count);
    assert!(mgr.test_drain_raw_commands_len() > 0);

    let early_bits = ent_early.to_bits().get();
    let late_bits = ent_late.to_bits().get();
    let non_sync_events: Vec<String> = trace
        .lock()
        .expect("trace lock")
        .iter()
        .filter(|entry| !entry.starts_with("export_fields:"))
        .cloned()
        .collect();
    assert_eq!(
        non_sync_events.as_slice(),
        &[
            format!("awake:early_script:{early_bits}"),
            format!("awake:late_script:{late_bits}"),
            "unloading:early_script:2:Ep1".to_owned(),
            "unloading:no_awake:2:Ep1".to_owned(),
            "unloading:late_script:2:Ep1".to_owned(),
        ]
    );
    trace.lock().expect("trace lock").clear();

    {
        let mut inputs = ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        };
        mgr.dispatch_broadcast_extension_hook(
            &mut inputs,
            &SceneScriptEvent::Loaded {
                handle: SceneHandle(2),
                name: "Episode2".to_owned(),
                mode: SceneLoadMode::Single,
            },
            0.016,
        );
        mgr.dispatch_broadcast_extension_hook(
            &mut inputs,
            &SceneScriptEvent::ActiveSceneChanged {
                prev: SceneHandle(1),
                next: SceneHandle(2),
            },
            0.016,
        );
        mgr.dispatch_broadcast_extension_hook(
            &mut inputs,
            &SceneScriptEvent::Unloaded {
                handle: SceneHandle(1),
                name: "Ep0".to_owned(),
            },
            0.016,
        );
    }
    assert_eq!(
        mgr.drain_extension_commands::<SceneScriptCommand>().len(),
        3
    );
    assert!(
        trace
            .lock()
            .expect("trace lock")
            .iter()
            .any(|s| s == "active_changed:early_script:1>2")
    );
    assert!(
        trace
            .lock()
            .expect("trace lock")
            .iter()
            .any(|s| s == "unloaded:late_script:1:Ep0")
    );
}
