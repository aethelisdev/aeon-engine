// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration tests for Rhai animator host queries, commands, and Step-6 hooks.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStateDurationSource, AnimatorStatePhase,
    AnimatorStateTimingSnapshot, LayerAnimatorStateSnapshot, ScriptManager, ScriptTickInputs,
    animator_name_hash,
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

#[test]
fn test_rhai_animator_playback_shadow_durations_and_telemetry() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/anim_telemetry.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((stack,));
    let bits = ent.to_bits().get();

    let run_hash = animator_name_hash("Run");
    let atk_hash = animator_name_hash("Attack");
    let mul_hash = animator_name_hash("SpeedMul");
    let mut cache = AnimatorReadCache::new();
    {
        let entry = cache.entry_mut(bits);
        entry.instance_speed = 1.0;
        entry.float_params = vec![("SpeedMul".to_owned(), 1.0)];
        entry.state_timings = vec![
            AnimatorStateTimingSnapshot {
                layer_id: 0,
                state_hash: run_hash,
                base_speed: 1.0,
                speed_param: String::new(),
                speed_param_hash: 0,
                duration_source: AnimatorStateDurationSource::Fixed(1.2),
            },
            AnimatorStateTimingSnapshot {
                layer_id: 0,
                state_hash: atk_hash,
                base_speed: 1.0,
                speed_param: "SpeedMul".to_owned(),
                speed_param_hash: mul_hash,
                duration_source: AnimatorStateDurationSource::Fixed(2.0),
            },
        ];
        entry
            .state_timings
            .sort_by_key(|t| (t.layer_id, t.state_hash));
        entry.layers = vec![LayerAnimatorStateSnapshot {
            layer_id: 0,
            state_name: "Run".to_owned(),
            state_hash: run_hash,
            next_state_name: "Attack".to_owned(),
            next_state_hash: atk_hash,
            transition_progress: 0.4,
            normalized_time: 0.25,
            loop_count: 2,
            total_normalized_time: 2.25,
            is_transitioning: true,
            is_paused: false,
            is_finished: false,
        }];
    }
    manager.extensions_mut().insert(cache);

    let src = br#"
fn on_update(e, dt) {
    let base_dur = anim_clip_duration(e, 0, "Attack");
    let h = anim_name_hash("Attack");
    let hash_dur = anim_clip_duration_by_hash(e, 0, h);
    let pz_before = anim_is_paused(e, 0);
    let eff_before = anim_state_effective_duration(e, 0, "Attack");
    anim_set_float(e, "SpeedMul", 2.0);
    let eff_after_param = anim_state_effective_duration(e, 0, "Attack");
    anim_set_speed(e, 0.5);
    let eff_after_global = anim_state_effective_duration_by_hash(e, 0, h);
    anim_set_speed(e, 0.0);
    let eff_paused = anim_state_effective_duration(e, 0, "Attack");
    let eff_missing = anim_state_effective_duration(e, 0, "Missing");
    log_info("DUR:" + base_dur + ":" + hash_dur + ":" + eff_before + ":" + eff_after_param + ":" + eff_after_global + ":" + eff_paused + ":" + eff_missing + ":" + pz_before);

    let s = anim_state_name(e, 0);
    let sh = anim_state_hash(e, 0);
    let ns = anim_next_state_name(e, 0);
    let nsh = anim_next_state_hash(e, 0);
    let nt = anim_normalized_time(e, 0);
    let tp = anim_transition_progress(e, 0);
    let tr = anim_is_transitioning(e, 0);
    let lc = anim_loop_count(e, 0);
    let tnt = anim_total_normalized_time(e, 0);
    let pz = anim_is_paused(e, 0);
    let fin = anim_is_finished(e, 0);
    log_info("TEL:" + s + ":" + (sh != 0) + ":" + ns + ":" + (nsh != 0) + ":" + nt + ":" + tp + ":" + tr + ":" + lc + ":" + tnt + ":" + pz + ":" + fin);

    anim_play(e, 0, "Attack", 0.5);
    anim_crossfade(e, 0, "Run", 0.25);
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/anim_telemetry.rhai").then(|| src.to_vec())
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
    assert_eq!(cmds.len(), 5);
    assert_eq!(
        cmds[2].action,
        AnimatorScriptAction::SetSpeed { speed: 0.0 }
    );
    assert_eq!(
        cmds[3].action,
        AnimatorScriptAction::PlayState {
            layer_id: 0,
            state_hash: atk_hash,
            state_name: Some("Attack".to_owned()),
            normalized_time: 0.5,
        }
    );
    assert_eq!(
        cmds[4].action,
        AnimatorScriptAction::CrossfadeState {
            layer_id: 0,
            state_hash: run_hash,
            state_name: Some("Run".to_owned()),
            duration_secs: 0.25,
        }
    );

    let logs: Vec<String> = manager
        .drain_logs()
        .into_iter()
        .map(|l| l.message)
        .collect();
    assert!(
        logs.iter()
            .any(|m| m == "DUR:2.0:2.0:2.0:1.0:2.0:0.0:-1.0:false"),
        "logs={logs:?}"
    );
    assert!(
        logs.iter()
            .any(|m| m.starts_with("TEL:Run:true:Attack:true:0.25:0.4")
                && m.ends_with(":true:2:2.25:true:false")),
        "logs={logs:?}"
    );
}
