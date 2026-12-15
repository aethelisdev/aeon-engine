// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end Sprite2D + Animator gameplay integration gate running full [`SimulationHost`]
//! ticks with `RhaiBackend`, `WasmiBackend`, [`SpriteScriptBridge`], and [`AnimatorPipeline`].

use super::harness::ParityHarness;
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimEventDef, AnimationCodecId, AnimatorControllerAsset, BlendCurve,
    ClipSlotAsset, ConditionMode, InterruptionSource, LayerAsset, LayerBlendMode, ParameterAsset,
    ParameterDefault, RootMotionMode, StableClipId, StableEventId, StableLayerId, StableMachineId,
    StableNodeId, StableParamId, StateAsset, StateMachineAsset, StateMotionAsset, TransitionAsset,
    TransitionBlendMode, TransitionConditionAsset, TransitionDestination, TransitionOrigin,
};
use ae_plugin_api::{
    Animator, AssetGuid, Position, Rotation, Scale, ScriptLanguageKind, SpriteDrawMode,
    SpriteRenderer,
};
use ae_scripting::animator_name_hash;

fn make_state(
    guid: StableNodeId,
    name: &str,
    clip: StableClipId,
    speed_param_guid: Option<StableParamId>,
    looping: bool,
    events: Vec<AnimEventDef>,
) -> StateAsset {
    StateAsset {
        guid,
        name: name.into(),
        motion: StateMotionAsset::Clip(clip),
        speed: 1.0,
        speed_param_guid,
        motion_time_param_guid: None,
        cycle_offset: 0.0,
        cycle_offset_param_guid: None,
        mirror: false,
        mirror_param_guid: None,
        looping,
        sync_group: None,
        root_motion_mode: RootMotionMode::default(),
        warp_target: None,
        events,
        event_windows: Vec::new(),
        curves: Vec::new(),
        warp_windows: Vec::new(),
        editor_pos: [0.0, 0.0],
    }
}

pub(crate) fn build_combat_controller() -> AnimatorControllerAsset {
    let p_mul = StableParamId(1);
    let p_atk = StableParamId(2);
    let c_idle = StableClipId(10);
    let c_run = StableClipId(11);
    let c_atk = StableClipId(12);
    let n_idle = StableNodeId(100);
    let n_run = StableNodeId(101);
    let n_atk = StableNodeId(102);

    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0xA04C_1001,
        name: "CombatParityCtrl".into(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "Idle".into(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_run,
                name: "Run".into(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_atk,
                name: "Attack".into(),
                default_clip_asset_guid: 3,
                duration_secs: 2.0,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: p_mul,
                name: "speedMul".into(),
                default_value: ParameterDefault::Float {
                    default: 1.0,
                    damp_time: 0.0,
                },
            },
            ParameterAsset {
                guid: p_atk,
                name: "Attack".into(),
                default_value: ParameterDefault::Trigger,
            },
        ],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: StableMachineId(1),
            name: "Base".into(),
            entry_state_guid: Some(n_idle),
            states: vec![
                make_state(n_idle, "Idle", c_idle, None, true, Vec::new()),
                make_state(n_run, "Run", c_run, None, true, Vec::new()),
                make_state(
                    n_atk,
                    "Attack",
                    c_atk,
                    Some(p_mul),
                    false,
                    vec![AnimEventDef {
                        guid: StableEventId(501),
                        name: "Hit".into(),
                        normalized_time: 0.5,
                        float_val: 42.0,
                        int_val: 7,
                    }],
                ),
            ],
            transitions: vec![TransitionAsset {
                origin: TransitionOrigin::State(n_idle),
                destination: TransitionDestination::State(n_atk),
                has_exit_time: false,
                exit_time: 0.0,
                duration: 0.0,
                can_transition_to_self: false,
                priority: 1,
                mute: false,
                solo: false,
                interruption_source: InterruptionSource::None,
                ordered_interruption: false,
                blend_mode: TransitionBlendMode::Crossfade,
                blend_curve: BlendCurve::Linear,
                blend_profile: None,
                conditions: vec![TransitionConditionAsset {
                    param_guid: p_atk,
                    mode: ConditionMode::Trigger,
                    threshold: 0.0,
                }],
            }],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "BaseLayer".into(),
            root_machine_guid: StableMachineId(1),
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    }
}

#[test]
fn rhai_sprite_and_animator_end_to_end_integration() {
    let mut h = ParityHarness::new([0.0, 0.0], 60.0);
    let hero_id = h.register_texture("textures/hero.png");
    let ctrl = build_combat_controller();
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl.guid));
    h.register_controller(ctrl_guid, &ctrl);

    let rhai_src = format!(
        r#"
let tick = 0;

fn on_state_enter(e, layer, state) {{
    log_info("ENTER:" + layer + ":" + state);
}}

fn on_animation_event(e, name, fv, iv) {{
    log_info("AEV:" + name + ":" + fv + ":" + iv);
}}

fn on_update(e, dt) {{
    tick += 1;

    if tick == 2 {{
        let hit_tex = sprite_set_texture(e, "textures/hero.png");
        let tex_id_now = sprite_get_texture_id(e);
        let miss_tex = sprite_set_texture(e, "textures/missing_404.png");
        let tex_after_miss = sprite_get_texture_id(e);
        sprite_set_flip_x(e, true);
        let flip_now = sprite_get_flip_x(e);
        sprite_set_draw_mode(e, "Sliced", [0.1, 0.2, 0.3, 0.4]);
        sprite_set_size(e, 3.0, 2.0);
        sprite_set_tint(e, 140.0, -4.0, 2.5, 3.0);

        anim_set_float(e, "speedMul", 2.0);
        anim_set_trigger(e, "Attack");
        let eff = anim_state_effective_duration(e, 0, "Attack");
        let base = anim_clip_duration(e, 0, "Attack");

        log_info("T2_SPRITE:" + hit_tex + ":" + (tex_id_now == {hero_id}) + ":" + miss_tex + ":" + (tex_after_miss == {hero_id}) + ":" + flip_now);
        log_info("T2_ANIM:" + eff + ":" + base);
    }} else if tick == 9 {{
        sprite_set_draw_mode(e, "Tiled");
        anim_play(e, 0, "Run", 0.0);
        anim_set_speed(e, 1.0);
    }} else if tick == 21 {{
        let lc = anim_loop_count(e, 0);
        let tnt = anim_total_normalized_time(e, 0);
        log_info("T6_LOOP:" + lc + ":" + (tnt >= 1.0));
        anim_crossfade(e, 0, "Idle", 0.4);
    }} else if tick == 22 {{
        let trans = anim_is_transitioning(e, 0);
        let next_n = anim_next_state_name(e, 0);
        log_info("T7_CF1:" + trans + ":" + next_n);
        anim_crossfade(e, 0, "Run", 0.4);
        anim_crossfade(e, 0, "DoesNotExist", 0.2);
    }} else if tick == 23 {{
        let next_takeover = anim_next_state_name(e, 0);
        log_info("T8_TAKEOVER:" + next_takeover);
        anim_set_speed(e, -1.0);
        anim_play(e, 0, "Attack", 0.8);
    }} else if tick == 33 {{
        let fin = anim_is_finished(e, 0);
        let st = anim_state_name(e, 0);
        log_info("T10_REV:" + st + ":" + fin);
    }}
}}
"#
    );

    h.register_script("Scripts/combat_player.rhai", rhai_src.into_bytes());
    let player = h.core.world.spawn((
        Position::zero(),
        Rotation::identity(),
        Scale::one(),
        SpriteRenderer::default(),
        Animator {
            controller_guid: ctrl_guid,
            ..Animator::default()
        },
    ));
    h.attach_script(
        player,
        1,
        "Scripts/combat_player.rhai",
        ScriptLanguageKind::Rhai,
    );

    // Each step_frame respects ae_time's 0.1s spiral-of-death delta clamp.
    for _ in 0..33 {
        h.step_frame(0.10);
    }

    let sr = h
        .core
        .world
        .get_cloned::<SpriteRenderer>(player)
        .expect("SpriteRenderer on player");
    assert!(sr.flip_x);
    assert_eq!(sr.draw_mode, SpriteDrawMode::Tiled);
    assert_eq!(sr.size, [3.0, 2.0]);
    assert_eq!(sr.tint, [100.0, 0.0, 2.5, 1.0]);
    assert_eq!(
        sr.texture
            .map(|t| ae_scripting::encode_asset_handle_u64(Some(t))),
        Some(hero_id)
    );

    let logs = h.drain_log_messages();
    assert!(
        logs.iter()
            .any(|m| m == "T2_SPRITE:true:true:false:true:true"),
        "logs={logs:?}"
    );
    assert!(logs.iter().any(|m| m == "T2_ANIM:1.0:2.0"), "logs={logs:?}");
    assert!(logs.iter().any(|m| m == "ENTER:0:Attack"), "logs={logs:?}");
    assert!(logs.iter().any(|m| m == "AEV:Hit:42.0:7"), "logs={logs:?}");
    assert!(
        logs.iter().any(|m| m.starts_with("T6_LOOP:")
            && m.ends_with(":true")
            && !m.starts_with("T6_LOOP:0:")),
        "logs={logs:?}"
    );
    assert!(
        logs.iter().any(|m| m == "T7_CF1:true:Idle"),
        "logs={logs:?}"
    );
    assert!(logs.iter().any(|m| m == "T8_TAKEOVER:Run"), "logs={logs:?}");
    assert!(
        logs.iter().any(|m| m == "T10_REV:Attack:true"),
        "logs={logs:?}"
    );
}

#[test]
fn wasm_sprite_and_animator_end_to_end_integration() {
    let mut h = ParityHarness::new([0.0, 0.0], 60.0);
    let hero_id = h.register_texture("textures/hero.png");
    let ctrl = build_combat_controller();
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl.guid));
    h.register_controller(ctrl_guid, &ctrl);

    let atk_hash = animator_name_hash("Attack");
    let wat = format!(
        r#"
    (module
        (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
        (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
        (import "aeon" "ae_sprite_get_texture_id" (func $get_tex (param i64) (result i64)))
        (import "aeon" "ae_sprite_set_flip_x" (func $set_flip_x (param i64 i32)))
        (import "aeon" "ae_sprite_set_draw_mode" (func $set_mode (param i64 i32 f32 f32 f32 f32)))
        (import "aeon" "ae_anim_set_float" (func $set_float (param i64 i32 f32)))
        (import "aeon" "ae_anim_set_trigger" (func $set_trig (param i64 i32)))
        (import "aeon" "ae_anim_set_speed" (func $set_speed (param i64 f32)))
        (import "aeon" "ae_anim_play" (func $play (param i64 i32 i32 i32 f32) (result i32)))
        (import "aeon" "ae_anim_crossfade" (func $crossfade (param i64 i32 i32 i32 f32) (result i32)))
        (import "aeon" "ae_anim_state_effective_duration_by_hash" (func $eff_hash (param i64 i32 i64) (result f32)))
        (import "aeon" "ae_anim_is_finished" (func $is_finished (param i64 i32) (result i32)))
        (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))

        (memory (export "memory") 1)
        (global $tick (mut i32) (i32.const 0))
        (global $entered (mut i32) (i32.const 0))
        (global $hit_ev (mut i32) (i32.const 0))
        (data (i32.const 0) "textures/hero.png")
        (data (i32.const 32) "textures/missing.png")
        (data (i32.const 64) "speedMul")
        (data (i32.const 80) "Attack")
        (data (i32.const 96) "Run")

        (func (export "ae_on_state_enter") (param $e i64) (param $layer i32) (param $sid i32) (param $np i32) (param $nl i32)
            (global.set $entered (i32.add (global.get $entered) (i32.const 1)))
        )

        (func (export "ae_on_animation_event") (param $e i64) (param $eid i32) (param $np i32) (param $nl i32) (param $fv f32) (param $iv i32)
            (if (i32.eq (local.get $iv) (i32.const 7))
                (then (global.set $hit_ev (i32.const 1))))
        )

        (func (export "ae_on_update") (param $e i64) (param $dt f32)
            (local $s_sym i32)
            (local $t_sym i32)
            (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
            (if (i32.eq (global.get $tick) (i32.const 2))
                (then
                    (if (i32.ne (call $set_tex (local.get $e) (i32.const 0) (i32.const 17)) (i32.const 1)) (then (unreachable)))
                    (if (i64.ne (call $get_tex (local.get $e)) (i64.const {hero_id})) (then (unreachable)))
                    (if (i32.ne (call $set_tex (local.get $e) (i32.const 32) (i32.const 20)) (i32.const 0)) (then (unreachable)))
                    (call $set_flip_x (local.get $e) (i32.const 1))
                    (call $set_mode (local.get $e) (i32.const 1) (f32.const 0.1) (f32.const 0.1) (f32.const 0.1) (f32.const 0.1))

                    (local.set $s_sym (call $intern (i32.const 64) (i32.const 8)))
                    (local.set $t_sym (call $intern (i32.const 80) (i32.const 6)))
                    (call $set_float (local.get $e) (local.get $s_sym) (f32.const 2.0))
                    (call $set_trig (local.get $e) (local.get $t_sym))
                    (if (f32.ne (call $eff_hash (local.get $e) (i32.const 0) (i64.const {atk_hash})) (f32.const 1.0))
                        (then (unreachable)))
                ))
            (if (i32.eq (global.get $tick) (i32.const 9))
                (then
                    (call $set_speed (local.get $e) (f32.const -1.0))
                    (drop (call $play (local.get $e) (i32.const 0) (i32.const 80) (i32.const 6) (f32.const 0.8)))
                ))
            (if (i32.eq (global.get $tick) (i32.const 19))
                (then
                    (call $set_pos
                        (local.get $e)
                        (f32.convert_i32_s (global.get $entered))
                        (f32.convert_i32_s (global.get $hit_ev))
                        (f32.convert_i32_s (call $is_finished (local.get $e) (i32.const 0))))
                ))
        )
    )"#
    );
    let wasm = wat::parse_str(wat).expect("valid wasm parity wat");
    h.register_script("Scripts/combat_player.wasm", wasm);

    let player = h.core.world.spawn((
        Position::zero(),
        Rotation::identity(),
        Scale::one(),
        SpriteRenderer::default(),
        Animator {
            controller_guid: ctrl_guid,
            ..Animator::default()
        },
    ));
    h.attach_script(
        player,
        1,
        "Scripts/combat_player.wasm",
        ScriptLanguageKind::Wasm,
    );

    for _ in 0..19 {
        h.step_frame(0.10);
    }

    assert!(h.drain_log_messages().is_empty());
    let sr = h
        .core
        .world
        .get_cloned::<SpriteRenderer>(player)
        .expect("SpriteRenderer");
    assert!(sr.flip_x);
    assert_eq!(
        sr.draw_mode,
        SpriteDrawMode::Sliced {
            borders: [0.1, 0.1, 0.1, 0.1]
        }
    );
    let pos = h.core.world.get_copied::<Position>(player).expect("pos");
    assert!(
        pos.x >= 2.0,
        "expected Idle+Attack state enter count={}, pos={pos:?}",
        pos.x
    );
    assert_eq!(pos.y, 1.0, "expected Hit animation event to fire");
    assert_eq!(pos.z, 1.0, "expected reverse non-looping finish latch");
}
