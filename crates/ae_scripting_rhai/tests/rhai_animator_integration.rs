// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration tests for Rhai animator host queries, commands, and Step-6 hooks.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, ScriptManager, ScriptTickInputs,
};
use ae_scripting_rhai::RhaiBackend;

#[test]
fn test_rhai_animator_api_queries_montage_warp_and_callbacks() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/anim_ctrl.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((stack,));
    let bits = ent.to_bits().get();

    let mut cache = AnimatorReadCache::new();
    let entry = cache.entry_mut(bits);
    entry.bool_params.push(("Grounded".to_owned(), true));
    entry.int_params.push(("ComboStep".to_owned(), 2));
    entry.float_params.push(("Speed".to_owned(), 3.5));
    entry.curves.push(("ik_weight".to_owned(), 0.75));
    entry.active_states.push((0, "Locomotion".to_owned()));
    manager.extensions_mut().insert(cache);

    let src = br#"
fn on_update(e, dt) {
    let g = anim_get_bool(e, "Grounded");
    let c = anim_get_int(e, "ComboStep");
    let s = anim_get_float(e, "Speed");
    let w = anim_get_curve(e, "ik_weight");
    let in_loco = anim_is_in_state(e, 0, "Locomotion");
    log_info("ANIM:" + g + ":" + c + ":" + s + ":" + w + ":" + in_loco);
    anim_set_float(e, "Speed", 6.0);
    anim_set_trigger(e, "Attack");
    montage_play(e, "Combo", "Swing1", 1.5);
    anim_set_warp_target(e, "Enemy", vec3(2.0, 0.0, -4.0));
}

fn on_animation_event(e, name, fv, iv) {
    log_info("EV:" + name + ":" + fv + ":" + iv);
}

fn on_animation_event_window(e, name, phase, fv, iv) {
    log_info("WIN:" + name + ":" + phase + ":" + fv + ":" + iv);
}

fn on_state_enter(e, layer, state) {
    log_info("ENTER:" + layer + ":" + state);
}

fn on_state_exit(e, layer, state) {
    anim_clear_warp_target(e, "Enemy");
    log_info("EXIT:" + layer + ":" + state);
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/anim_ctrl.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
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

    let cmds = manager.drain_extension_commands::<AnimatorScriptCommand>();
    assert_eq!(cmds.len(), 4);
    assert_eq!(
        cmds[0].action,
        AnimatorScriptAction::SetFloat {
            param: "Speed".to_owned(),
            value: 6.0
        }
    );
    assert_eq!(
        cmds[2].action,
        AnimatorScriptAction::MontagePlay {
            montage: "Combo".to_owned(),
            section: Some("Swing1".to_owned()),
            play_rate: 1.5
        }
    );

    manager.dispatch_extension_hooks(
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
                state_name: "Idle".to_owned(),
                state_id: 0,
                phase: AnimatorStatePhase::Exit,
            },
            AnimatorScriptEvent::StateTransition {
                entity_bits: bits,
                layer_id: 0,
                state_name: "Attack".to_owned(),
                state_id: 1,
                phase: AnimatorStatePhase::Enter,
            },
            AnimatorScriptEvent::PointEvent {
                entity_bits: bits,
                event_name: "Whoosh".to_owned(),
                event_id: 1,
                float_val: 0.5,
                int_val: 3,
            },
            AnimatorScriptEvent::EventWindow {
                entity_bits: bits,
                event_name: "Hitbox".to_owned(),
                event_id: 2,
                phase: AnimationWindowPhase::Start,
                float_val: 1.0,
                int_val: 9,
            },
        ],
        AnimatorScriptEvent::entity_bits,
        0.016,
    );

    let post_cmds = manager.drain_extension_commands::<AnimatorScriptCommand>();
    assert_eq!(post_cmds.len(), 1);
    assert_eq!(
        post_cmds[0].action,
        AnimatorScriptAction::ClearWarpTarget {
            target: "Enemy".to_owned()
        }
    );

    let logs: Vec<String> = manager
        .drain_logs()
        .into_iter()
        .map(|l| l.message)
        .collect();
    assert!(
        logs.iter().any(|m| m == "ANIM:true:2:3.5:0.75:true"),
        "logs={logs:?}"
    );
    assert!(logs.iter().any(|m| m == "EXIT:0:Idle"), "logs={logs:?}");
    assert!(logs.iter().any(|m| m == "ENTER:0:Attack"), "logs={logs:?}");
    assert!(logs.iter().any(|m| m == "EV:Whoosh:0.5:3"), "logs={logs:?}");
    assert!(
        logs.iter().any(|m| m == "WIN:Hitbox:start:1.0:9"),
        "logs={logs:?}"
    );
}
