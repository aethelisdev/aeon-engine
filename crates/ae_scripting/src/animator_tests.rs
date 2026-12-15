// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `ae_scripting` animator command queueing, worker-shard symbol remapping,
//! lock-free `AnimatorReadCache`, and Step-6 deterministic event dispatching.

use crate::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, HostSignal, ScriptBackend, ScriptHostContext,
    ScriptInstance, ScriptLifecyclePhase, ScriptManager, ScriptTickInputs,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use std::any::Any;
use std::sync::{Arc, Mutex};

struct DummyAnimInstance {
    calls: Arc<Mutex<Vec<String>>>,
}

impl ScriptInstance for DummyAnimInstance {
    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if phase != ScriptLifecyclePhase::Update {
            return Ok(());
        }
        let sym = ctx.intern("Speed");
        ctx.anim_set_float(ctx.read.self_entity_bits, sym, 4.25);
        let montage = ctx.intern("Combo");
        let sec = ctx.intern("Hit1");
        ctx.montage_play(ctx.read.self_entity_bits, montage, sec, 1.25);
        let target = ctx.intern("Enemy");
        ctx.anim_set_warp_target(
            ctx.read.self_entity_bits,
            target,
            [1.0, 2.0, 3.0],
            Some([0.0, 0.0, 0.0, 1.0]),
        );

        let f_val = ctx
            .anim_get_float(ctx.read.self_entity_bits, "Speed")
            .unwrap_or(-1.0);
        let c_val = ctx
            .anim_get_curve(ctx.read.self_entity_bits, "FootWeight")
            .unwrap_or(-1.0);
        let in_run = ctx.anim_is_in_state(ctx.read.self_entity_bits, 0, "Run");
        self.calls
            .lock()
            .expect("lock")
            .push(format!("update:{f_val}:{c_val}:{in_run}"));
        Ok(())
    }

    fn invoke_extension_hook(
        &mut self,
        hook: &dyn Any,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let Some(event) = hook.downcast_ref::<AnimatorScriptEvent>() else {
            return Ok(());
        };
        match event {
            AnimatorScriptEvent::PointEvent {
                event_name,
                event_id,
                float_val,
                int_val,
                ..
            } => {
                let reset_sym = ctx.intern("AttackTrig");
                ctx.anim_reset_trigger(ctx.read.self_entity_bits, reset_sym);
                self.calls
                    .lock()
                    .expect("lock")
                    .push(format!("ev:{event_name}:{event_id}:{float_val}:{int_val}"));
            }
            AnimatorScriptEvent::EventWindow {
                event_name,
                event_id,
                phase,
                float_val,
                int_val,
                ..
            } => {
                self.calls.lock().expect("lock").push(format!(
                    "win:{event_name}:{event_id}:{phase:?}:{float_val}:{int_val}"
                ));
            }
            AnimatorScriptEvent::StateTransition {
                layer_id,
                state_name,
                state_id,
                phase,
                ..
            } => {
                let entering = *phase == AnimatorStatePhase::Enter;
                self.calls.lock().expect("lock").push(format!(
                    "state:{layer_id}:{state_name}:{state_id}:{entering}"
                ));
            }
        }
        Ok(())
    }

    fn invoke_signal(
        &mut self,
        _signal: &HostSignal,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }
}

struct DummyBackend {
    calls: Arc<Mutex<Vec<String>>>,
}

impl ScriptBackend for DummyBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Rhai
    }

    fn load_module(&mut self, _script_path: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn instantiate(
        &mut self,
        _script_path: &str,
        _entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        Ok(Box::new(DummyAnimInstance {
            calls: Arc::clone(&self.calls),
        }))
    }
}

#[test]
fn test_animator_script_commands_parallel_remap_cache_and_step6_events() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(DummyBackend {
        calls: Arc::clone(&calls),
    }));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(
        ScriptAttachment::new(1, "Scripts/hero.rhai", ScriptLanguageKind::Rhai).with_parallel(true),
    );
    let e1 = world.spawn((stack,));
    let bits = e1.to_bits().get();

    // Populate lock-free cache exposed during parallel Update.
    let mut cache = AnimatorReadCache::new();
    let entry = cache.entry_mut(bits);
    entry.float_params.push(("Speed".to_owned(), 2.5));
    entry.curves.push(("FootWeight".to_owned(), 0.75));
    entry.active_states.push((0, "Run".to_owned()));
    mgr.extensions_mut().insert(cache);

    let mut bus = DynamicEventBus::new();
    let mut loader = |_: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { Some(b"ok".to_vec()) };
    mgr.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        0.016,
    );

    let cmds = mgr.drain_extension_commands::<AnimatorScriptCommand>();
    assert_eq!(cmds.len(), 3);
    assert_eq!(
        cmds[0].action,
        AnimatorScriptAction::SetFloat {
            param: "Speed".to_owned(),
            value: 4.25
        }
    );
    assert_eq!(
        cmds[1].action,
        AnimatorScriptAction::MontagePlay {
            montage: "Combo".to_owned(),
            section: Some("Hit1".to_owned()),
            play_rate: 1.25
        }
    );
    assert!(matches!(
        cmds[2].action,
        AnimatorScriptAction::SetWarpTarget { .. }
    ));

    // Verify Step 6 callback dispatch + reactive command flush.
    mgr.dispatch_extension_hooks(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &[
            AnimatorScriptEvent::StateTransition {
                entity_bits: bits,
                layer_id: 0,
                state_name: "Run".to_owned(),
                state_id: 2,
                phase: AnimatorStatePhase::Enter,
            },
            AnimatorScriptEvent::PointEvent {
                entity_bits: bits,
                event_name: "Footstep".to_owned(),
                event_id: 4,
                float_val: 0.9,
                int_val: 1,
            },
            AnimatorScriptEvent::EventWindow {
                entity_bits: bits,
                event_name: "Hitbox".to_owned(),
                event_id: 9,
                phase: AnimationWindowPhase::End,
                float_val: 1.0,
                int_val: 2,
            },
        ],
        AnimatorScriptEvent::entity_bits,
        0.016,
    );

    let reactive = mgr.drain_extension_commands::<AnimatorScriptCommand>();
    assert_eq!(reactive.len(), 1);
    assert_eq!(
        reactive[0].action,
        AnimatorScriptAction::ResetTrigger {
            param: "AttackTrig".to_owned()
        }
    );

    let recorded = calls.lock().expect("lock");
    assert!(recorded.iter().any(|s| s == "update:2.5:0.75:true"));
    assert!(recorded.iter().any(|s| s == "state:0:Run:2:true"));
    assert!(recorded.iter().any(|s| s == "ev:Footstep:4:0.9:1"));
    assert!(recorded.iter().any(|s| s == "win:Hitbox:9:End:1:2"));
}
