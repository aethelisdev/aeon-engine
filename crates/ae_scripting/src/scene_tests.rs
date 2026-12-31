// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests for selective script pruning, `on_destroy` / `on_awake` hook dispatch,
//! and deterministic broadcast extension hooks on [`ScriptManager`].

use crate::backend::{ScriptBackend, ScriptInstance};
use crate::host_bridge::ScriptHostContext;
use crate::host_bridge::scene::{
    EntityAwakeEvent, SceneScriptCommand, SceneScriptEvent, SessionValue,
};
use crate::manager::{ScriptManager, ScriptTickInputs};
use crate::types::ScriptLifecyclePhase;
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
    trace: Arc<Mutex<Vec<String>>>,
}

impl ScriptInstance for RecordingInstance {
    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if phase == ScriptLifecyclePhase::Destroy {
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
        if let Some(SceneScriptEvent::Loaded { handle, name, mode }) =
            hook.downcast_ref::<SceneScriptEvent>()
        {
            self.trace.lock().expect("trace lock").push(format!(
                "loaded:{}:{}:{name}:{mode:?}",
                self.label, handle.0
            ));
            ctx.push_extension_command(SceneScriptCommand::SetActiveScene {
                scene_handle: *handle,
            });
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
fn selective_prune_preserves_persistent_script_timers_and_props() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RecordingBackend {
        trace: Arc::clone(&trace),
    }));

    let mut world = World::new();
    let persistent = world.spawn((PersistAcrossScenes::unique(),));
    let transient = world.spawn(());
    attach_script(&mut world, persistent, "game_mgr", 0, 1);
    attach_script(&mut world, transient, "level_a", 10, 2);

    let mut loader = |_path: &str, _lang: ScriptLanguageKind| Some(Vec::new());
    mgr.sync_instances(&world, &mut loader);

    let timer_sym = mgr.symbols_mut().intern("tick");
    let sig_sym = mgr.symbols_mut().intern("wave");
    let p_bits = persistent.to_bits().get();
    let t_bits = transient.to_bits().get();
    mgr.scheduler_mut()
        .schedule_timer(p_bits, 1, timer_sym, 5.0, true);
    mgr.scheduler_mut()
        .schedule_timer(t_bits, 2, timer_sym, 5.0, true);
    mgr.scheduler_mut().subscribe_signal(p_bits, 1, sig_sym);
    mgr.scheduler_mut().subscribe_signal(t_bits, 2, sig_sym);

    // Orphan timer on a non-existent entity must also be pruned cleanly.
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
        mgr.dispatch_destroy_hooks(&mut inputs, &[transient], 1.0 / 60.0);
    }
    assert_eq!(
        trace.lock().expect("trace lock").as_slice(),
        &["destroy:level_a:alive=true"]
    );
    assert_eq!(
        mgr.drain_extension_commands::<SceneScriptCommand>(),
        vec![SceneScriptCommand::SessionSet {
            key: "last_hp".to_owned(),
            value: SessionValue::Int(42),
        }]
    );

    let _ = world.despawn(transient);
    assert_eq!(mgr.prune_despawned_entities(&world), 1);

    // Persistent instance, timer, signal subscription, and cached property remain intact.
    assert!(mgr.status_of(p_bits, 1).is_some());
    assert!(mgr.status_of(t_bits, 2).is_none());
    assert_eq!(mgr.scheduler().active_timers().len(), 1);
    assert_eq!(mgr.scheduler().active_timers()[0].entity_bits, p_bits);
    assert!(mgr.scheduler().is_subscribed(p_bits, 1, sig_sym));
    assert!(!mgr.scheduler().is_subscribed(t_bits, 2, sig_sym));
    assert!(mgr.get_cached_property(p_bits, "tag").is_some());
    assert!(mgr.get_cached_property(t_bits, "tag").is_none());
}

#[test]
fn broadcast_and_awake_hooks_follow_deterministic_order_and_respect_module_gate() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RecordingBackend {
        trace: Arc::clone(&trace),
    }));

    let mut world = World::new();
    let ent_late = world.spawn(());
    let ent_early = world.spawn(());
    attach_script(&mut world, ent_late, "late_script", 20, 1);
    attach_script(&mut world, ent_early, "early_script", -5, 2);

    let mut loader = |_path: &str, _lang: ScriptLanguageKind| Some(Vec::new());
    mgr.sync_instances(&world, &mut loader);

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
        mgr.dispatch_awake_hooks(&mut inputs, &[ent_late, ent_early], 0.016);
        mgr.dispatch_broadcast_extension_hook(
            &mut inputs,
            &SceneScriptEvent::Loaded {
                handle: SceneHandle(2),
                name: "Episode2".to_owned(),
                mode: SceneLoadMode::Single,
            },
            0.016,
        );
    }
    assert!(trace.lock().expect("trace lock").is_empty());

    bus.set_module_enabled(EngineModule::Scripting, true);
    {
        let mut inputs = ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        };
        mgr.dispatch_awake_hooks(&mut inputs, &[ent_late, ent_early], 0.016);
        mgr.dispatch_broadcast_extension_hook(
            &mut inputs,
            &SceneScriptEvent::Loaded {
                handle: SceneHandle(2),
                name: "Episode2".to_owned(),
                mode: SceneLoadMode::Single,
            },
            0.016,
        );
    }

    let early_bits = ent_early.to_bits().get();
    let late_bits = ent_late.to_bits().get();
    assert_eq!(
        trace.lock().expect("trace lock").as_slice(),
        &[
            format!("awake:early_script:{early_bits}"),
            format!("awake:late_script:{late_bits}"),
            "loaded:early_script:2:Episode2:Single".to_owned(),
            "loaded:late_script:2:Episode2:Single".to_owned(),
        ]
    );
    // Extension commands emitted inside hooks remain queued for host re-entrancy deferral.
    assert_eq!(
        mgr.drain_extension_commands::<SceneScriptCommand>().len(),
        2
    );
}
