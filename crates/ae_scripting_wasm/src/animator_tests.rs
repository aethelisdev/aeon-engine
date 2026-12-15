// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cross-backend WebAssembly animator API, read-cache query, and Step-6 callback tests
//! for `WasmiBackend` and optional `WasmtimeBackend`.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{Position, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStateDurationSource, AnimatorStatePhase,
    AnimatorStateTimingSnapshot, LayerAnimatorStateSnapshot, ScriptBackend, ScriptManager,
    ScriptTickInputs, animator_name_hash,
};

fn build_animator_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_anim_get_bool" (func $get_bool (param i64 i32) (result i32)))
            (import "aeon" "ae_anim_get_int" (func $get_int (param i64 i32) (result i32)))
            (import "aeon" "ae_anim_get_float" (func $get_float (param i64 i32) (result f32)))
            (import "aeon" "ae_anim_get_curve" (func $get_curve (param i64 i32) (result f32)))
            (import "aeon" "ae_anim_is_in_state" (func $in_state (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_anim_set_bool" (func $set_bool (param i64 i32 i32)))
            (import "aeon" "ae_anim_set_int" (func $set_int (param i64 i32 i32)))
            (import "aeon" "ae_anim_set_float" (func $set_float (param i64 i32 f32)))
            (import "aeon" "ae_anim_set_trigger" (func $set_trig (param i64 i32)))
            (import "aeon" "ae_anim_reset_trigger" (func $reset_trig (param i64 i32)))
            (import "aeon" "ae_montage_play" (func $m_play (param i64 i32 i32 f32)))
            (import "aeon" "ae_montage_jump_to_section" (func $m_jump (param i64 i32 i32)))
            (import "aeon" "ae_montage_set_next_section" (func $m_next (param i64 i32 i32 i32)))
            (import "aeon" "ae_montage_stop" (func $m_stop (param i64 i32 f32)))
            (import "aeon" "ae_anim_set_warp_target" (func $warp_set (param i64 i32 f32 f32 f32 f32 f32 f32 f32)))
            (import "aeon" "ae_anim_clear_warp_target" (func $warp_clear (param i64 i32)))
            (memory (export "memory") 1)
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (data (i32.const 64) "grounded")
            (data (i32.const 80) "combo")
            (data (i32.const 96) "speed")
            (data (i32.const 112) "ik_weight")
            (data (i32.const 128) "Run")
            (data (i32.const 144) "AttackMontage")
            (data (i32.const 160) "SecA")
            (data (i32.const 176) "SecB")
            (data (i32.const 192) "LungeTarget")
            (data (i32.const 208) "hit")
            (data (i32.const 224) "unknown")
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $s_grounded i32)
                (local $s_combo i32)
                (local $s_speed i32)
                (local $s_curve i32)
                (local $s_run i32)
                (local $s_montage i32)
                (local $s_sec_a i32)
                (local $s_sec_b i32)
                (local $s_warp i32)
                (local $s_hit i32)
                (local $s_unknown i32)

                (local.set $s_grounded (call $intern (i32.const 64) (i32.const 8)))
                (local.set $s_combo (call $intern (i32.const 80) (i32.const 5)))
                (local.set $s_speed (call $intern (i32.const 96) (i32.const 5)))
                (local.set $s_curve (call $intern (i32.const 112) (i32.const 9)))
                (local.set $s_run (call $intern (i32.const 128) (i32.const 3)))
                (local.set $s_montage (call $intern (i32.const 144) (i32.const 13)))
                (local.set $s_sec_a (call $intern (i32.const 160) (i32.const 4)))
                (local.set $s_sec_b (call $intern (i32.const 176) (i32.const 4)))
                (local.set $s_warp (call $intern (i32.const 192) (i32.const 11)))
                (local.set $s_hit (call $intern (i32.const 208) (i32.const 3)))
                (local.set $s_unknown (call $intern (i32.const 224) (i32.const 7)))

                ;; Pack query sum + missing entity fallback check into Position.x / y / z
                (call $set_pos
                    (local.get $ent)
                    (f32.add
                        (call $get_float (local.get $ent) (local.get $s_speed))
                        (call $get_curve (local.get $ent) (local.get $s_curve)))
                    (f32.convert_i32_s
                        (i32.add
                            (call $get_bool (local.get $ent) (local.get $s_grounded))
                            (call $in_state (local.get $ent) (i32.const 0) (local.get $s_run))))
                    (f32.add
                        (f32.convert_i32_s (call $get_int (local.get $ent) (local.get $s_combo)))
                        (call $get_float (i64.const 0) (local.get $s_unknown)))
                )

                (call $set_bool (local.get $ent) (local.get $s_grounded) (i32.const 0))
                (call $set_int (local.get $ent) (local.get $s_combo) (i32.const 3))
                (call $set_float (local.get $ent) (local.get $s_speed) (f32.const 7.25))
                (call $set_trig (local.get $ent) (local.get $s_hit))
                (call $reset_trig (local.get $ent) (local.get $s_hit))
                (call $m_play (local.get $ent) (local.get $s_montage) (local.get $s_sec_a) (f32.const 1.5))
                (call $m_jump (local.get $ent) (local.get $s_montage) (local.get $s_sec_b))
                (call $m_next (local.get $ent) (local.get $s_montage) (local.get $s_sec_a) (local.get $s_sec_b))
                (call $m_stop (local.get $ent) (local.get $s_montage) (f32.const 0.25))
                (call $warp_set (local.get $ent) (local.get $s_warp)
                    (f32.const 1.0) (f32.const 2.0) (f32.const 3.0)
                    (f32.const 0.0) (f32.const 0.0) (f32.const 0.0) (f32.const 1.0))
                (call $warp_clear (local.get $ent) (local.get $s_warp))
            )
            (func (export "ae_on_animation_event")
                (param $ent i64) (param $id i32) (param $ptr i32) (param $len i32) (param $f f32) (param $i i32)
                (call $set_pos (local.get $ent) (f32.convert_i32_u (local.get $id)) (local.get $f) (f32.convert_i32_s (local.get $len)))
            )
            (func (export "ae_on_animation_event_window")
                (param $ent i64) (param $id i32) (param $phase i32) (param $ptr i32) (param $len i32) (param $f f32) (param $i i32)
                (call $set_pos (local.get $ent) (f32.convert_i32_u (local.get $phase)) (local.get $f) (f32.convert_i32_s (local.get $i)))
            )
            (func (export "ae_on_state_enter")
                (param $ent i64) (param $layer i32) (param $state i32) (param $ptr i32) (param $len i32)
                (call $set_pos (local.get $ent) (f32.convert_i32_u (local.get $layer)) (f32.convert_i32_u (local.get $state)) (f32.const 1.0))
            )
            (func (export "ae_on_state_exit")
                (param $ent i64) (param $layer i32) (param $state i32) (param $ptr i32) (param $len i32)
                (call $set_pos (local.get $ent) (f32.convert_i32_u (local.get $layer)) (f32.convert_i32_u (local.get $state)) (f32.const -1.0))
            )
        )
        "#,
    )
    .expect("valid animator WAT")
}

fn run_backend_animator_suite(backend: Box<dyn ScriptBackend>) {
    let wasm = build_animator_wat();
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut world = World::new();
    let mut stack_a = ScriptStack::new();
    stack_a.push(ScriptAttachment::new(
        1,
        "Scripts/anim.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let actor = world.spawn((stack_a, Position::zero()));

    let mut stack_b = ScriptStack::new();
    stack_b.push(ScriptAttachment::new(
        2,
        "Scripts/anim.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let other = world.spawn((stack_b, Position::zero()));

    let mut cache = AnimatorReadCache::default();
    {
        let snap = cache.entry_mut(actor.to_bits().get());
        snap.bool_params.push(("grounded".to_string(), true));
        snap.int_params.push(("combo".to_string(), 2));
        snap.float_params.push(("speed".to_string(), 4.5));
        snap.curves.push(("ik_weight".to_string(), 0.75));
        snap.active_states.push((0, "Run".to_string()));
    }
    manager.extensions_mut().insert(cache);

    let mut event_bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/anim.wasm").then(|| wasm.clone())
    };

    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );

    let actor_pos = world.get_copied::<Position>(actor).expect("actor pos");
    assert!((actor_pos.x - 5.25).abs() < 1e-5, "x={}", actor_pos.x);
    assert!((actor_pos.y - 2.0).abs() < 1e-5, "y={}", actor_pos.y);
    assert!((actor_pos.z - 2.0).abs() < 1e-5, "z={}", actor_pos.z);

    // Negative check: `other` has no cache snapshot, queries return 0.0 / false cleanly.
    let other_pos = world.get_copied::<Position>(other).expect("other pos");
    assert_eq!(other_pos, Position::zero());

    let cmds = manager.drain_extension_commands::<AnimatorScriptCommand>();
    let actor_cmds: Vec<_> = cmds
        .iter()
        .filter(|c| c.entity == actor)
        .map(|c| c.action.clone())
        .collect();
    assert_eq!(
        actor_cmds,
        vec![
            AnimatorScriptAction::SetBool {
                param: "grounded".to_string(),
                value: false,
            },
            AnimatorScriptAction::SetInt {
                param: "combo".to_string(),
                value: 3,
            },
            AnimatorScriptAction::SetFloat {
                param: "speed".to_string(),
                value: 7.25,
            },
            AnimatorScriptAction::SetTrigger {
                param: "hit".to_string(),
            },
            AnimatorScriptAction::ResetTrigger {
                param: "hit".to_string(),
            },
            AnimatorScriptAction::MontagePlay {
                montage: "AttackMontage".to_string(),
                section: Some("SecA".to_string()),
                play_rate: 1.5,
            },
            AnimatorScriptAction::MontageJumpToSection {
                montage: "AttackMontage".to_string(),
                section: "SecB".to_string(),
            },
            AnimatorScriptAction::MontageSetNextSection {
                montage: "AttackMontage".to_string(),
                from_section: "SecA".to_string(),
                next_section: Some("SecB".to_string()),
            },
            AnimatorScriptAction::MontageStop {
                montage: "AttackMontage".to_string(),
                blend_out: Some(0.25),
            },
            AnimatorScriptAction::SetWarpTarget {
                target: "LungeTarget".to_string(),
                position: [1.0, 2.0, 3.0],
                rotation: Some([0.0, 0.0, 0.0, 1.0]),
            },
            AnimatorScriptAction::ClearWarpTarget {
                target: "LungeTarget".to_string(),
            },
        ]
    );

    // Register module on `other` / `actor` first so Step-6 hooks invoke cleanly without loader arg.
    let _ = loader;
    manager.dispatch_extension_hooks(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &[
            AnimatorScriptEvent::PointEvent {
                entity_bits: actor.to_bits().get(),
                event_name: "Footstep".to_string(),
                event_id: 99,
                float_val: 0.8,
                int_val: 4,
            },
            AnimatorScriptEvent::EventWindow {
                entity_bits: other.to_bits().get(),
                event_name: "Hitbox".to_string(),
                event_id: 12,
                phase: AnimationWindowPhase::End,
                float_val: 2.5,
                int_val: 7,
            },
        ],
        AnimatorScriptEvent::entity_bits,
        1.0 / 60.0,
    );

    let step6_actor = world.get_copied::<Position>(actor).expect("step6 actor");
    assert!((step6_actor.x - 99.0).abs() < 1e-5);
    assert!((step6_actor.y - 0.8).abs() < 1e-5);
    assert!((step6_actor.z - 8.0).abs() < 1e-5);

    let step6_other = world.get_copied::<Position>(other).expect("step6 other");
    assert!((step6_other.x - 2.0).abs() < 1e-5);
    assert!((step6_other.y - 2.5).abs() < 1e-5);
    assert!((step6_other.z - 7.0).abs() < 1e-5);

    manager.dispatch_extension_hooks(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut event_bus,
            platform: None,
        },
        &[
            AnimatorScriptEvent::StateTransition {
                entity_bits: actor.to_bits().get(),
                layer_id: 1,
                state_name: "Attack".to_string(),
                state_id: 44,
                phase: AnimatorStatePhase::Enter,
            },
            AnimatorScriptEvent::StateTransition {
                entity_bits: other.to_bits().get(),
                layer_id: 2,
                state_name: "Idle".to_string(),
                state_id: 55,
                phase: AnimatorStatePhase::Exit,
            },
        ],
        AnimatorScriptEvent::entity_bits,
        1.0 / 60.0,
    );

    let enter_pos = world.get_copied::<Position>(actor).expect("enter pos");
    assert_eq!(enter_pos, Position::new(1.0, 44.0, 1.0));
    let exit_pos = world.get_copied::<Position>(other).expect("exit pos");
    assert_eq!(exit_pos, Position::new(2.0, 55.0, -1.0));
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_animator_api_and_callbacks() {
    run_backend_animator_suite(Box::new(crate::WasmiBackend::new()));
}

#[cfg(feature = "backend-wasmtime")]
#[test]
fn test_wasmtime_animator_api_and_callbacks() {
    run_backend_animator_suite(Box::new(crate::WasmtimeBackend::new()));
}

fn run_backend_animator_snprintf_oob_and_hash_parity(backend: Box<dyn ScriptBackend>) {
    let atk_hash = animator_name_hash("Attack");
    let run_hash = animator_name_hash("Run");
    let mul_hash = animator_name_hash("SpeedMul");
    let wat = format!(
        r#"
    (module
        (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
        (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
        (import "aeon" "ae_anim_set_float" (func $set_float (param i64 i32 f32)))
        (import "aeon" "ae_anim_set_speed" (func $set_speed (param i64 f32)))
        (import "aeon" "ae_anim_clip_duration" (func $clip_dur (param i64 i32 i32 i32) (result f32)))
        (import "aeon" "ae_anim_clip_duration_by_hash" (func $clip_dur_hash (param i64 i32 i64) (result f32)))
        (import "aeon" "ae_anim_state_effective_duration" (func $eff_dur (param i64 i32 i32 i32) (result f32)))
        (import "aeon" "ae_anim_state_effective_duration_by_hash" (func $eff_dur_hash (param i64 i32 i64) (result f32)))
        (import "aeon" "ae_anim_state_hash" (func $state_hash (param i64 i32) (result i64)))
        (import "aeon" "ae_anim_next_state_hash" (func $next_hash (param i64 i32) (result i64)))
        (import "aeon" "ae_anim_loop_count" (func $loop_count (param i64 i32) (result i32)))
        (import "aeon" "ae_anim_total_normalized_time" (func $total_norm (param i64 i32) (result f64)))
        (import "aeon" "ae_anim_normalized_time" (func $norm_time (param i64 i32) (result f32)))
        (import "aeon" "ae_anim_transition_progress" (func $trans_prog (param i64 i32) (result f32)))
        (import "aeon" "ae_anim_is_transitioning" (func $is_trans (param i64 i32) (result i32)))
        (import "aeon" "ae_anim_is_paused" (func $is_paused (param i64 i32) (result i32)))
        (import "aeon" "ae_anim_is_finished" (func $is_finished (param i64 i32) (result i32)))
        (import "aeon" "ae_anim_state_name" (func $state_name (param i64 i32 i32 i32) (result i32)))
        (import "aeon" "ae_anim_next_state_name" (func $next_name (param i64 i32 i32 i32) (result i32)))
        (import "aeon" "ae_anim_play" (func $play (param i64 i32 i32 i32 f32) (result i32)))
        (import "aeon" "ae_anim_crossfade" (func $crossfade (param i64 i32 i32 i32 f32) (result i32)))

        (memory (export "memory") 1)
        (data (i32.const 0) "Attack")
        (data (i32.const 16) "SpeedMul")
        (data (i32.const 32) "Run")

        (func (export "ae_on_update") (param $self i64) (param $dt f32)
            (local $mul_sym i32)
            ;; Test OOB rejection (-2.0 / -2)
            (if (f32.ne (call $clip_dur (local.get $self) (i32.const 0) (i32.const 90000) (i32.const 4)) (f32.const -2.0))
                (then (unreachable)))
            (if (f32.ne (call $eff_dur (local.get $self) (i32.const 0) (i32.const -1) (i32.const 4)) (f32.const -2.0))
                (then (unreachable)))
            (if (i32.ne (call $state_name (local.get $self) (i32.const 0) (i32.const 90000) (i32.const 4)) (i32.const -2))
                (then (unreachable)))
            (if (i32.ne (call $next_name (local.get $self) (i32.const 0) (i32.const 200) (i32.const -1)) (i32.const -2))
                (then (unreachable)))
            (if (i32.ne (call $play (local.get $self) (i32.const 0) (i32.const 90000) (i32.const 4) (f32.const 0.0)) (i32.const -2))
                (then (unreachable)))
            (if (i32.ne (call $crossfade (local.get $self) (i32.const 0) (i32.const 90000) (i32.const 4) (f32.const 0.2)) (i32.const -2))
                (then (unreachable)))

            ;; Test _by_hash <-> named parity before shadow mutations
            (if (f32.ne
                    (call $clip_dur (local.get $self) (i32.const 0) (i32.const 0) (i32.const 6))
                    (call $clip_dur_hash (local.get $self) (i32.const 0) (i64.const {atk_hash})))
                (then (unreachable)))

            ;; Write-through SpeedMul=2.0 -> eff=1.0, then speed=0.0 -> eff=0.0
            (local.set $mul_sym (call $intern (i32.const 16) (i32.const 8)))
            (call $set_float (local.get $self) (local.get $mul_sym) (f32.const 2.0))
            (if (f32.ne (call $eff_dur (local.get $self) (i32.const 0) (i32.const 0) (i32.const 6)) (f32.const 1.0))
                (then (unreachable)))
            (if (f32.ne (call $eff_dur_hash (local.get $self) (i32.const 0) (i64.const {atk_hash})) (f32.const 1.0))
                (then (unreachable)))
            ;; Before speed=0.0, layer is NOT paused (0)
            (if (i32.ne (call $is_paused (local.get $self) (i32.const 0)) (i32.const 0))
                (then (unreachable)))
            (call $set_speed (local.get $self) (f32.const 0.0))
            (if (f32.ne (call $eff_dur_hash (local.get $self) (i32.const 0) (i64.const {atk_hash})) (f32.const 0.0))
                (then (unreachable)))

            ;; Test snprintf truncation ("Attack" length=6 written into cap=3 at ptr=256 with sentinel 'Z')
            (i32.store8 (i32.const 259) (i32.const 90))
            (if (i32.ne (call $state_name (local.get $self) (i32.const 0) (i32.const 256) (i32.const 3)) (i32.const 6))
                (then (unreachable)))
            (if (i32.ne (i32.load8_u (i32.const 259)) (i32.const 90))
                (then (unreachable)))
            ;; next_state_name when idle -> -1
            (if (i32.ne (call $next_name (local.get $self) (i32.const 0) (i32.const 256) (i32.const 16)) (i32.const -1))
                (then (unreachable)))
            (if (i64.ne (call $next_hash (local.get $self) (i32.const 0)) (i64.const 0))
                (then (unreachable)))

            ;; Scalar layer telemetry -> Position for verification
            (call $set_pos
                (local.get $self)
                (f32.convert_i32_u (call $loop_count (local.get $self) (i32.const 0)))
                (f32.demote_f64 (call $total_norm (local.get $self) (i32.const 0)))
                (f32.add
                    (call $norm_time (local.get $self) (i32.const 0))
                    (call $trans_prog (local.get $self) (i32.const 0))))

            ;; Check hashes & bool flags & queue commands
            (if (i64.ne (call $state_hash (local.get $self) (i32.const 0)) (i64.const {atk_hash}))
                (then (unreachable)))
            (if (i32.ne (call $is_trans (local.get $self) (i32.const 0)) (i32.const 0))
                (then (unreachable)))
            (if (i32.ne (call $is_paused (local.get $self) (i32.const 0)) (i32.const 1))
                (then (unreachable)))
            (if (i32.ne (call $is_finished (local.get $self) (i32.const 0)) (i32.const 1))
                (then (unreachable)))
            (drop (call $play (local.get $self) (i32.const 0) (i32.const 32) (i32.const 3) (f32.const 0.5)))
            (drop (call $crossfade (local.get $self) (i32.const 0) (i32.const 0) (i32.const 6) (f32.const 0.2)))
        )
    )"#
    );
    let wasm = wat::parse_str(wat).expect("valid wat");
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/anim_4b.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let actor = world.spawn((stack, Position::zero()));

    let mut cache = AnimatorReadCache::default();
    {
        let entry = cache.entry_mut(actor.to_bits().get());
        entry.instance_speed = 1.0;
        entry.float_params = vec![("SpeedMul".to_string(), 1.0)];
        entry.state_timings = vec![AnimatorStateTimingSnapshot {
            layer_id: 0,
            state_hash: atk_hash,
            base_speed: 1.0,
            speed_param: "SpeedMul".to_string(),
            speed_param_hash: mul_hash,
            duration_source: AnimatorStateDurationSource::Fixed(2.0),
        }];
        entry.layers = vec![LayerAnimatorStateSnapshot {
            layer_id: 0,
            state_name: "Attack".to_string(),
            state_hash: atk_hash,
            next_state_name: String::new(),
            next_state_hash: 0,
            transition_progress: 0.25,
            normalized_time: 0.75,
            loop_count: 3,
            total_normalized_time: 3.75,
            is_transitioning: false,
            is_paused: false,
            is_finished: true,
        }];
    }
    manager.extensions_mut().insert(cache);

    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/anim_4b.wasm").then(|| wasm.clone())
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
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(logs.is_empty(), "logs={logs:?}");
    let pos = world.get_copied::<Position>(actor).expect("pos");
    assert!((pos.x - 3.0).abs() < 1e-5, "loop_count={}", pos.x);
    assert!((pos.y - 3.75).abs() < 1e-5, "total_norm={}", pos.y);
    assert!((pos.z - 1.0).abs() < 1e-5, "norm+trans={}", pos.z);

    let cmds = manager.drain_extension_commands::<AnimatorScriptCommand>();
    assert_eq!(cmds.len(), 4);
    assert_eq!(
        cmds[1].action,
        AnimatorScriptAction::SetSpeed { speed: 0.0 }
    );
    assert_eq!(
        cmds[2].action,
        AnimatorScriptAction::PlayState {
            layer_id: 0,
            state_hash: run_hash,
            state_name: Some("Run".to_string()),
            normalized_time: 0.5,
        }
    );
    assert_eq!(
        cmds[3].action,
        AnimatorScriptAction::CrossfadeState {
            layer_id: 0,
            state_hash: atk_hash,
            state_name: Some("Attack".to_string()),
            duration_secs: 0.2,
        }
    );
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_animator_snprintf_oob_and_hash_parity() {
    run_backend_animator_snprintf_oob_and_hash_parity(Box::new(crate::WasmiBackend::new()));
}

#[cfg(feature = "backend-wasmtime")]
#[test]
fn test_wasmtime_animator_snprintf_oob_and_hash_parity() {
    run_backend_animator_snprintf_oob_and_hash_parity(Box::new(crate::WasmtimeBackend::new()));
}
