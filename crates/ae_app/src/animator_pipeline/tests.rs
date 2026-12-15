// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end Phase 4 verification covering the strict 6-step pipeline:
//! Rhai & Wasmi script hooks/commands, `rayon` parallel evaluation merged in ascending
//! `Entity::to_bits()` order, `< 1 mm` FPS-independent `RootMotion` (`60` vs `240 FPS`),
//! `MotionWarping`, `alpha`-interpolated & budgeted/cached IK probes, and negative boundaries.

use super::RootMotionClipMotion;
use super::ik_cache::IkPassConfig;
use super::step::AnimatorPipeline;
#[cfg(feature = "2d")]
use ae_2d::animation::{CompiledSpriteClip2D, SpriteClip2D, SpriteClipLibrary, SpriteFrame2D};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimEventDef, AnimEventWindowDef, AnimationCodecId,
    AnimatorControllerAsset, BlendCurve, ClipSlotAsset, ConditionMode, DiagnosticSeverity,
    FloatCurveAsset, FloatCurveKey, InterruptionSource, LayerAsset, LayerBlendMode, MontageAsset,
    MontageSectionAsset, ParameterAsset, ParameterDefault, RootMotionMode, SlotOverlapPolicy,
    StableClipId, StableCurveId, StableEventId, StableLayerId, StableMachineId, StableMontageId,
    StableNodeId, StableParamId, StateAsset, StateMachineAsset, StateMotionAsset, TangentMode,
    TransitionAsset, TransitionBlendMode, TransitionConditionAsset, TransitionDestination,
    TransitionOrigin, WarpWindowAsset,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
#[cfg(feature = "2d")]
use ae_plugin_api::SpriteRenderer;
use ae_plugin_api::{
    Animator, AssetGuid, Collider, ColliderShape, Position, RigidBody, RigidBodyType, Rotation,
    Scale, ScriptAttachment, ScriptLanguageKind, ScriptStack,
};
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand, ScriptManager, ScriptTickInputs,
};

fn make_lunge_controller(
    ctrl_guid_raw: u64,
    clip_guid_raw: u64,
    warp_target: Option<&str>,
) -> AnimatorControllerAsset {
    let m_guid = StableMachineId(1);
    let s_lunge = StableNodeId(10);
    let c_slot = StableClipId(clip_guid_raw);

    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: ctrl_guid_raw,
        name: "LungeCtrl".to_owned(),
        clip_slots: vec![ClipSlotAsset {
            guid: c_slot,
            name: "Lunge".to_owned(),
            default_clip_asset_guid: clip_guid_raw,
            duration_secs: 1.0,
        }],
        parameters: vec![],
        curve_names: vec![],
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "BaseSM".to_owned(),
            entry_state_guid: Some(s_lunge),
            states: vec![StateAsset {
                guid: s_lunge,
                name: "Lunge".to_owned(),
                motion: StateMotionAsset::Clip(c_slot),
                speed: 1.0,
                speed_param_guid: None,
                motion_time_param_guid: None,
                cycle_offset: 0.0,
                cycle_offset_param_guid: None,
                mirror: false,
                mirror_param_guid: None,
                looping: true,
                sync_group: None,
                root_motion_mode: RootMotionMode::extract_all(),
                warp_target: warp_target.map(str::to_owned),
                events: vec![],
                event_windows: vec![],
                curves: vec![],
                warp_windows: warp_target
                    .map(|name| {
                        vec![WarpWindowAsset {
                            target_name: name.to_owned(),
                            start_norm: 0.0,
                            end_norm: 1.0,
                            warp_translation: true,
                            warp_rotation: false,
                        }]
                    })
                    .unwrap_or_default(),
                editor_pos: [0.0, 0.0],
            }],
            transitions: vec![],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_owned(),
            root_machine_guid: m_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: Some("DefaultSlot".to_owned()),
            sync_group: None,
        }],
    }
}

fn simulate_lunge_displacement(
    fps: u32,
    duration_secs: f32,
    fixed_dt: f32,
    warp_target_z: Option<f32>,
) -> f32 {
    let mut world = World::new();
    let mut physics = PhysicsWorld::new();
    let mut pipeline = AnimatorPipeline::new();
    let mut read_cache = AnimatorReadCache::new();

    let ctrl_guid = AssetGuid::from_raw(0x1111);
    let ctrl = make_lunge_controller(0x1111, 0x2222, warp_target_z.map(|_| "Enemy"));
    assert!(
        pipeline
            .assets
            .compile_and_register_controller(ctrl_guid, &ctrl)
            .iter()
            .all(|d| d.severity != DiagnosticSeverity::Error)
    );
    pipeline.assets.register_clip_root_motion(
        0x2222,
        RootMotionClipMotion {
            linear_velocity_mps: [0.0, 0.0, 4.5],
            yaw_rate_rps: 0.0,
        },
    );

    let mut anim = Animator::with_controller(ctrl_guid);
    anim.apply_root_motion = true;
    let runner = world.spawn((anim, Position::zero(), Rotation::identity()));
    if let Some(target_z) = warp_target_z {
        pipeline
            .root_motion
            .set_warp_target(runner, "Enemy", [0.0, 0.0, target_z], None);
    }

    let dt = 1.0 / fps as f32;
    let total_frames = (duration_secs * fps as f32).round() as u32;
    let mut acc = 0.0f32;

    for _ in 0..total_frames {
        // Step 2 & Step 3: evaluate controller + extract root motion delta in Step 3.
        pipeline.evaluate_and_merge(&mut world, &mut read_cache, dt);

        // Step 4: consume accumulated root motion on fixed physics boundaries.
        acc += dt;
        while acc + 1e-6 >= fixed_dt {
            acc -= fixed_dt;
            pipeline.record_pre_fixed_step(&world);
            pipeline.consume_fixed_root_motion(&mut world, &mut physics, fixed_dt);
            pipeline.record_post_fixed_step(&world);
        }
    }

    world.get_copied::<Position>(runner).expect("runner pos").z
}

#[test]
fn test_fps_independent_root_motion_under_1mm_60_vs_240_fps_and_warping() {
    let fixed_dt = 1.0 / 60.0;
    let z_60 = simulate_lunge_displacement(60, 1.0, fixed_dt, None);
    let z_240 = simulate_lunge_displacement(240, 1.0, fixed_dt, None);

    assert!(
        (z_60 - 4.5).abs() < 1e-3,
        "expected ~4.5 m total lunge at 60 FPS, got {z_60}"
    );
    assert!(
        (z_60 - z_240).abs() < 0.001,
        "60 FPS ({z_60} m) vs 240 FPS ({z_240} m) root motion diff exceeded 1 mm"
    );

    // MotionWarping steers root displacement toward a closer target (`2.2 m`) without overshooting.
    let z_warped = simulate_lunge_displacement(60, 1.0, fixed_dt, Some(2.2));
    assert!(
        (z_warped - 2.2).abs() < 0.25,
        "expected warped displacement near 2.2 m, got {z_warped}"
    );
}

#[test]
fn test_step5_interpolated_ik_pass_budget_ground_cache_and_lod_skip() {
    let mut world = World::new();
    let mut physics = PhysicsWorld::new();
    let mut event_bus = DynamicEventBus::new();

    // Ground collider slab centered at y = -0.5 with top surface at y = 0.0.
    world.spawn((
        Position::new(0.0, -0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody {
            body_type: RigidBodyType::Static,
            mass: 0.0,
            gravity_scale: 1.0,
        },
        Collider {
            shape: ColliderShape::Box {
                half_extents: [50.0, 0.5, 50.0],
            },
            friction: 0.5,
            restitution: 0.0,
            is_sensor: false,
        },
    ));

    let mut pipeline = AnimatorPipeline::new();
    pipeline.ik_cache.config = IkPassConfig {
        ik_raycast_budget: 2,
        move_threshold_m: 0.02,
        probe_origin_offset_y: 0.6,
        probe_max_distance_m: 2.0,
    };

    let mut actors = Vec::new();
    for idx in 0..4 {
        let mut anim = Animator::with_controller(AssetGuid::from_raw(0x99));
        if idx == 3 {
            anim.skip_ik_pass = true;
        }
        actors.push(world.spawn((
            anim,
            Position::new(idx as f32 * 2.0, 0.2, 0.0),
            Rotation::identity(),
        )));
    }

    physics.sync_ecs_to_physics(&mut world, |_| None);
    physics.step(&mut world, |_| None, 1.0 / 60.0, &mut event_bus);

    // Move actor[0] horizontally across a physics step so `alpha = 0.5` interpolation can be verified.
    pipeline.record_pre_fixed_step(&world);
    if let Ok(pos) = world.get_mut::<Position>(actors[0]) {
        pos.x = 1.0;
        pos.y = 0.4;
    }
    pipeline.record_post_fixed_step(&world);

    // Frame 1: 3 non-LOD actors need probes, budget caps raycasts to 2, deferring 1.
    let m1 = pipeline.run_step5_ik_pass(&world, &physics, 0.5);
    assert_eq!(m1.entities_processed, 3);
    assert_eq!(m1.entities_skipped_lod, 1);
    assert_eq!(m1.raycasts_executed, 2);
    assert_eq!(m1.budget_deferred, 1);
    assert_eq!(m1.cache_hits, 0);

    let st0 = pipeline
        .ik_cache
        .entity_state(actors[0])
        .expect("ik state 0");
    assert!((st0.last_interpolated_pos.x - 0.5).abs() < 1e-4);
    assert!((st0.last_interpolated_pos.y - 0.3).abs() < 1e-4);
    let hit0 = st0.last_ground_hit.expect("ground hit for actor 0");
    assert!(
        hit0.point[1].abs() < 1e-3,
        "expected ground y=0, got {}",
        hit0.point[1]
    );
    assert!((hit0.normal[1] - 1.0).abs() < 1e-3);

    // Frame 2 (same alpha, stationary): actor[0] & actor[1] hit cache cleanly; deferred actor[2] probes.
    let m2 = pipeline.run_step5_ik_pass(&world, &physics, 0.5);
    assert_eq!(m2.cache_hits, 2);
    assert_eq!(m2.raycasts_executed, 1);
    assert_eq!(m2.budget_deferred, 0);

    // Frame 3 (stationary): zero physics raycasts issued.
    let m3 = pipeline.run_step5_ik_pass(&world, &physics, 0.5);
    assert_eq!(m3.cache_hits, 3);
    assert_eq!(m3.raycasts_executed, 0);

    // Settle actor[0] cleanly at its post-physics pose (1.0, 0.4), then move only actor[1] by 5 cm (> 2 cm threshold).
    pipeline.record_pre_fixed_step(&world);
    pipeline.record_post_fixed_step(&world);
    let _ = pipeline.run_step5_ik_pass(&world, &physics, 1.0);

    pipeline.record_pre_fixed_step(&world);
    if let Ok(pos) = world.get_mut::<Position>(actors[1]) {
        pos.x += 0.05;
    }
    pipeline.record_post_fixed_step(&world);
    let m4 = pipeline.run_step5_ik_pass(&world, &physics, 0.5);
    assert_eq!(m4.raycasts_executed, 1);
    assert_eq!(m4.cache_hits, 2);
}

#[cfg(all(feature = "script-rhai", feature = "script-wasmi"))]
#[test]
fn test_pipeline_6step_rhai_and_wasmi_determinism_events_windows_and_2d_pose() {
    let ctrl_guid = AssetGuid::from_raw(0xCAFE);
    let p_attack = StableParamId(1);
    let c_idle = StableClipId(0xA1);
    let c_attack = StableClipId(0xA2);
    let curve_id = StableCurveId(7);
    let m_guid = StableMachineId(1);
    let s_idle = StableNodeId(1);
    let s_attack = StableNodeId(2);

    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0xCAFE,
        name: "Combat2D".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "IdleClip".to_owned(),
                default_clip_asset_guid: 0xA1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_attack,
                name: "AttackClip".to_owned(),
                default_clip_asset_guid: 0xA2,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![ParameterAsset {
            guid: p_attack,
            name: "Attack".to_owned(),
            default_value: ParameterDefault::Trigger,
        }],
        curve_names: vec![(curve_id, "ik_weight".to_owned())],
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "Root".to_owned(),
            entry_state_guid: Some(s_idle),
            states: vec![
                StateAsset {
                    guid: s_idle,
                    name: "Idle".to_owned(),
                    motion: StateMotionAsset::Clip(c_idle),
                    speed: 1.0,
                    speed_param_guid: None,
                    motion_time_param_guid: None,
                    cycle_offset: 0.0,
                    cycle_offset_param_guid: None,
                    mirror: false,
                    mirror_param_guid: None,
                    looping: true,
                    sync_group: None,
                    root_motion_mode: RootMotionMode::default(),
                    warp_target: None,
                    events: vec![],
                    event_windows: vec![],
                    curves: vec![],
                    warp_windows: vec![],
                    editor_pos: [0.0, 0.0],
                },
                StateAsset {
                    guid: s_attack,
                    name: "Attack".to_owned(),
                    motion: StateMotionAsset::Clip(c_attack),
                    speed: 1.0,
                    speed_param_guid: None,
                    motion_time_param_guid: None,
                    cycle_offset: 0.0,
                    cycle_offset_param_guid: None,
                    mirror: false,
                    mirror_param_guid: None,
                    looping: false,
                    sync_group: None,
                    root_motion_mode: RootMotionMode::default(),
                    warp_target: None,
                    events: vec![AnimEventDef {
                        guid: StableEventId(10),
                        name: "Swing".to_owned(),
                        normalized_time: 0.3,
                        float_val: 0.75,
                        int_val: 2,
                    }],
                    event_windows: vec![AnimEventWindowDef {
                        guid: StableEventId(11),
                        name: "Hitbox".to_owned(),
                        start_norm: 0.1,
                        end_norm: 0.8,
                        float_val: 1.5,
                        int_val: 5,
                    }],
                    curves: vec![FloatCurveAsset {
                        guid: curve_id,
                        name: "ik_weight".to_owned(),
                        keys: vec![
                            FloatCurveKey {
                                time_norm: 0.0,
                                value: 0.25,
                                tangent_mode: TangentMode::Linear,
                                in_tangent: 0.0,
                                out_tangent: 0.0,
                            },
                            FloatCurveKey {
                                time_norm: 1.0,
                                value: 0.75,
                                tangent_mode: TangentMode::Linear,
                                in_tangent: 0.0,
                                out_tangent: 0.0,
                            },
                        ],
                    }],
                    warp_windows: vec![],
                    editor_pos: [200.0, 0.0],
                },
            ],
            transitions: vec![TransitionAsset {
                origin: TransitionOrigin::State(s_idle),
                destination: TransitionDestination::State(s_attack),
                has_exit_time: false,
                exit_time: 0.0,
                duration: 0.0,
                can_transition_to_self: false,
                priority: 1,
                mute: false,
                solo: false,
                interruption_source: InterruptionSource::None,
                ordered_interruption: true,
                blend_mode: TransitionBlendMode::Crossfade,
                blend_curve: BlendCurve::Linear,
                blend_profile: None,
                conditions: vec![TransitionConditionAsset {
                    param_guid: p_attack,
                    mode: ConditionMode::Trigger,
                    threshold: 0.0,
                }],
            }],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_owned(),
            root_machine_guid: m_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: Some("DefaultSlot".to_owned()),
            sync_group: None,
        }],
    };

    let montage = MontageAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: StableMontageId(1),
        name: "SlashCombo".to_owned(),
        clip_slot_guid: c_attack,
        duration_secs: 1.0,
        slot_name: "DefaultSlot".to_owned(),
        slot_group: None,
        overlap_policy: SlotOverlapPolicy::ReplaceAndBlendOut,
        blend_in_duration: 0.0,
        blend_in_curve: BlendCurve::Linear,
        blend_out_duration: 0.0,
        blend_out_curve: BlendCurve::Linear,
        root_motion_mode: RootMotionMode::default(),
        sections: vec![
            MontageSectionAsset {
                name: "Sec1".to_owned(),
                start_norm: 0.0,
                end_norm: 0.5,
                next_section: None,
            },
            MontageSectionAsset {
                name: "Sec2".to_owned(),
                start_norm: 0.5,
                end_norm: 1.0,
                next_section: None,
            },
        ],
        events: vec![],
        event_windows: vec![AnimEventWindowDef {
            guid: StableEventId(12),
            name: "ComboWindow".to_owned(),
            start_norm: 0.05,
            end_norm: 0.45,
            float_val: 2.0,
            int_val: 7,
        }],
        curves: vec![],
        warp_windows: vec![],
    };

    let mut pipeline = AnimatorPipeline::new();
    let diags = pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != DiagnosticSeverity::Error),
        "diags={diags:?}"
    );
    let (m_id, m_diags) =
        pipeline
            .assets
            .compile_and_register_montage("SlashCombo", ctrl_guid, &montage);
    assert!(m_id.is_some());
    assert!(
        m_diags
            .iter()
            .all(|d| d.severity != DiagnosticSeverity::Error)
    );

    #[cfg(feature = "2d")]
    {
        let compiled_ctrl = &pipeline
            .assets
            .controller(ctrl_guid)
            .expect("ctrl")
            .compiled;
        let idle_clip = SpriteClip2D {
            guid: StableClipId(0xA1),
            name: "idle_2d".to_owned(),
            default_fps: 10.0,
            frames: vec![SpriteFrame2D::from_uv_rect([0.0, 0.0, 0.5, 1.0])],
            ..Default::default()
        };
        let mut atk_frame = SpriteFrame2D::from_uv_rect([0.5, 0.0, 1.0, 1.0]);
        atk_frame.flip_x = true;
        let attack_clip = SpriteClip2D {
            guid: StableClipId(0xA2),
            name: "attack_2d".to_owned(),
            default_fps: 10.0,
            frames: vec![atk_frame],
            ..Default::default()
        };

        let (c_idle_clip, _) = CompiledSpriteClip2D::compile(&idle_clip, compiled_ctrl);
        let (c_attack_clip, _) = CompiledSpriteClip2D::compile(&attack_clip, compiled_ctrl);
        let mut lib = SpriteClipLibrary::with_slot_count(compiled_ctrl.clip_guid_map.len());
        lib.insert_slot(compiled_ctrl.clip_guid_map[0].1, c_idle_clip);
        lib.insert_slot(compiled_ctrl.clip_guid_map[1].1, c_attack_clip);
        pipeline.assets.register_sprite_library(ctrl_guid, lib);
    }

    let rhai_src = br#"
let frame_idx = 0;
fn on_update(e, dt) {
    frame_idx += 1;
    if frame_idx == 1 {
        anim_set_trigger(e, "Attack");
    } else if frame_idx == 2 {
        let ok = anim_is_in_state(e, 0, "Attack");
        let w = anim_get_curve(e, "ik_weight");
        log_info("QUERY:" + ok + ":" + (w > 0.2));
        montage_play(e, "SlashCombo", "Sec1", 1.0);
    } else if frame_idx == 4 {
        montage_stop(e, "SlashCombo", 0.0);
    }
}
fn on_state_enter(e, layer, name) {
    log_info("ENTER:" + e.bits() + ":" + layer + ":" + name);
}
fn on_state_exit(e, layer, name) {
    log_info("EXIT:" + e.bits() + ":" + layer + ":" + name);
}
fn on_animation_event(e, name, fv, iv) {
    log_info("EV:" + e.bits() + ":" + name + ":" + fv + ":" + iv);
}
fn on_animation_event_window(e, name, phase, fv, iv) {
    log_info("WIN:" + e.bits() + ":" + name + ":" + phase + ":" + fv + ":" + iv);
}
"#;

    let wat_wasm = wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_anim_set_trigger" (func $set_trig (param i64 i32)))
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "Attack")
            (global $tick (mut i32) (i32.const 0))
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                (if (i32.eq (global.get $tick) (i32.const 1))
                    (then (call $set_trig (local.get $ent) (call $intern (i32.const 64) (i32.const 6))))
                )
            )
            (func (export "ae_on_state_enter") (param $ent i64) (param $layer i32) (param $state i32) (param $ptr i32) (param $len i32)
                (call $set_pos (local.get $ent) (f32.const 7.0) (f32.convert_i32_u (local.get $state)) (f32.const 1.0))
            )
        )
        "#,
    )
    .expect("valid WAT");

    let mut script_mgr = ScriptManager::new();
    script_mgr.register_backend(Box::new(ae_scripting_rhai::RhaiBackend::new()));
    script_mgr.register_backend(Box::new(ae_scripting_wasm::WasmiBackend::new()));

    let mut world = World::new();
    let mut stack_rhai = ScriptStack::new();
    stack_rhai.push(ScriptAttachment::new(
        1,
        "Scripts/combat.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let mut stack_wasm = ScriptStack::new();
    stack_wasm.push(ScriptAttachment::new(
        2,
        "Scripts/combat.wasm",
        ScriptLanguageKind::Wasm,
    ));

    let e_rhai = world.spawn((
        Animator::with_controller(ctrl_guid),
        Position::zero(),
        #[cfg(feature = "2d")]
        SpriteRenderer::default(),
        stack_rhai,
    ));
    let e_wasm = world.spawn((
        Animator::with_controller(ctrl_guid),
        Position::zero(),
        #[cfg(feature = "2d")]
        SpriteRenderer::default(),
        stack_wasm,
    ));
    // Verify `e_rhai` has lower entity bits than `e_wasm`, enforcing deterministic ascending order.
    assert!(e_rhai.to_bits().get() < e_wasm.to_bits().get());

    let mut event_bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/combat.rhai" => Some(rhai_src.to_vec()),
            "Scripts/combat.wasm" => Some(wat_wasm.clone()),
            _ => None,
        }
    };

    let mut all_logs = Vec::new();
    for _ in 0..4 {
        script_mgr.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut event_bus,
                platform: None,
            },
            &mut loader,
            0.25,
        );
        let cmds = script_mgr.drain_extension_commands::<ae_scripting::AnimatorScriptCommand>();
        pipeline.apply_script_commands(&mut world, &cmds);
        pipeline.evaluate_and_merge(
            &mut world,
            script_mgr
                .extensions_mut()
                .get_or_default_mut::<ae_scripting::AnimatorReadCache>(),
            0.25,
        );

        let step6 = pipeline.take_step6_events();
        // Verify strict ascending Entity::to_bits() ordering across Step-6 events!
        for pair in step6.windows(2) {
            assert!(pair[0].entity_bits() <= pair[1].entity_bits());
        }

        script_mgr.dispatch_extension_hooks(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut event_bus,
                platform: None,
            },
            &step6,
            ae_scripting::AnimatorScriptEvent::entity_bits,
            0.25,
        );
        for entry in script_mgr.drain_logs() {
            all_logs.push(entry.message);
        }
    }

    assert!(
        all_logs.iter().any(|l| l == "QUERY:true:true"),
        "expected Step-3 read cache curve + active state query, logs={all_logs:?}"
    );
    assert!(
        all_logs
            .iter()
            .any(|l| l == &format!("EXIT:{}:0:Idle", e_rhai.to_bits().get())),
        "logs={all_logs:?}"
    );
    assert!(
        all_logs
            .iter()
            .any(|l| l == &format!("ENTER:{}:0:Attack", e_rhai.to_bits().get())),
        "logs={all_logs:?}"
    );
    assert!(
        all_logs
            .iter()
            .any(|l| l.starts_with(&format!("EV:{}:Swing:", e_rhai.to_bits().get()))),
        "logs={all_logs:?}"
    );
    assert!(
        all_logs
            .iter()
            .any(|l| l.starts_with(&format!("WIN:{}:ComboWindow:end:", e_rhai.to_bits().get()))),
        "expected immediate WindowEnd when montage_stop interrupted active window, logs={all_logs:?}"
    );

    // Confirm WASM Step-6 `on_state_enter` updated `e_wasm`'s position.x == 7.0.
    let wasm_pos = world.get_copied::<Position>(e_wasm).expect("wasm pos");
    assert!((wasm_pos.x - 7.0).abs() < 1e-4, "wasm_pos={wasm_pos:?}");

    #[cfg(feature = "2d")]
    {
        let sprite = world
            .get_cloned::<SpriteRenderer>(e_rhai)
            .expect("2d sprite updated by Step-3 rayon eval");
        assert_eq!(sprite.uv_rect, [0.5, 0.0, 1.0, 1.0]);
        assert!(sprite.flip_x);
    }
}

#[test]
fn test_pipeline_negative_boundaries_nan_dt_missing_assets_and_mode_reset() {
    let mut world = World::new();
    let mut physics = PhysicsWorld::new();
    let mut pipeline = AnimatorPipeline::new();
    let mut cache = AnimatorReadCache::new();

    // Unregistered controller + NaN dt + invalid warp target must not panic or move entity.
    let missing_ent = world.spawn((
        Animator::with_controller(AssetGuid::from_raw(0xDEAD)),
        Position::new(3.0, 4.0, 5.0),
        Rotation::identity(),
    ));
    let dangling = Entity::from_bits(u64::MAX - 1).expect("synthetic bits");

    pipeline.apply_script_commands(
        &mut world,
        &[
            AnimatorScriptCommand {
                entity: dangling,
                action: AnimatorScriptAction::SetTrigger {
                    param: "X".to_owned(),
                },
            },
            AnimatorScriptCommand {
                entity: missing_ent,
                action: AnimatorScriptAction::SetWarpTarget {
                    target: "Enemy".to_owned(),
                    position: [f32::NAN, 0.0, 1.0],
                    rotation: None,
                },
            },
            AnimatorScriptCommand {
                entity: missing_ent,
                action: AnimatorScriptAction::MontagePlay {
                    montage: "MissingMontage".to_owned(),
                    section: Some("None".to_owned()),
                    play_rate: f32::NAN,
                },
            },
        ],
    );

    pipeline.evaluate_and_merge(&mut world, &mut cache, f32::NAN);
    pipeline.evaluate_and_merge(&mut world, &mut cache, -5.0);
    pipeline.consume_fixed_root_motion(&mut world, &mut physics, f32::NAN);
    let ik = pipeline.run_step5_ik_pass(&world, &physics, f32::NAN);
    assert_eq!(ik.raycasts_executed, 1);

    assert_eq!(
        world.get_copied::<Position>(missing_ent).expect("pos"),
        Position::new(3.0, 4.0, 5.0)
    );
    assert!(pipeline.take_step6_events().is_empty());

    pipeline.reset_for_mode_transition();
    assert_eq!(pipeline.last_metrics().entities_evaluated, 0);
    assert!(pipeline.ik_cache.entity_state(missing_ent).is_none());
}
