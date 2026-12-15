// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Behavioral tests for `AnimatorInstance`, SyncGroup phase matching, Montage combo sections and
//! overlap policies, Event Sweep under LOD, hot-reload reconciliation, snapshots, and runtime fuzz.

use crate::{
    ANIMATOR_FORMAT_VERSION, AdditiveSpace, AnimEventDef, AnimEventWindowDef, AnimationCodecId,
    AnimatorControllerAsset, AnimatorEvalOutput, AnimatorInstance, BlendCurve, ClipSlotAsset,
    ConditionMode, DiagnosticCode, EventPhase, FloatCurveAsset, FloatCurveKey, InterruptionSource,
    LayerAsset, LayerBlendMode, MontageAsset, MontageId, MontagePlayRequest, MontageSectionAsset,
    ParameterAsset, ParameterDefault, RootMotionMode, SlotOverlapPolicy, StableClipId,
    StableCurveId, StableEventId, StableLayerId, StableMachineId, StableMontageId, StableNodeId,
    StableParamId, StateAsset, StateMachineAsset, StateMotionAsset, StatePhase, TangentMode,
    TransitionAsset, TransitionBlendMode, TransitionConditionAsset, TransitionDestination,
    TransitionOrigin, WarpWindowAsset, compile_controller, stable_guid_from_bytes,
};

fn make_simple_state(
    guid: StableNodeId,
    name: &str,
    clip: StableClipId,
    sync_group: Option<&str>,
) -> StateAsset {
    StateAsset {
        guid,
        name: name.to_string(),
        motion: StateMotionAsset::Clip(clip),
        speed: 1.0,
        speed_param_guid: None,
        motion_time_param_guid: None,
        cycle_offset: 0.0,
        cycle_offset_param_guid: None,
        mirror: false,
        mirror_param_guid: None,
        looping: true,
        sync_group: sync_group.map(str::to_string),
        root_motion_mode: RootMotionMode::default(),
        warp_target: None,
        events: Vec::new(),
        event_windows: Vec::new(),
        curves: Vec::new(),
        warp_windows: Vec::new(),
        editor_pos: [0.0, 0.0],
    }
}

#[test]
fn test_conditional_trigger_anystate_guard_and_phase_matched_sync_group() {
    let p_jump = StableParamId(1);
    let p_grounded = StableParamId(2);
    let p_running = StableParamId(3);
    let c_walk = StableClipId(10);
    let c_run = StableClipId(11);
    let c_jump = StableClipId(12);
    let m_root = StableMachineId(1);
    let s_walk = StableNodeId(100);
    let s_run = StableNodeId(101);
    let s_jump = StableNodeId(102);

    let mut st_run = make_simple_state(s_run, "Run", c_run, Some("Locomotion"));
    st_run.event_windows.push(AnimEventWindowDef {
        guid: StableEventId(5),
        name: "StrideWindow".to_string(),
        start_norm: 0.2,
        end_norm: 0.9,
        float_val: 1.0,
        int_val: 0,
    });

    let asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: 0x101,
        name: "SyncAndTrigger".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_walk,
                name: "Walk".to_string(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_run,
                name: "Run".to_string(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_jump,
                name: "Jump".to_string(),
                default_clip_asset_guid: 3,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: p_jump,
                name: "Jump".to_string(),
                default_value: ParameterDefault::Trigger,
            },
            ParameterAsset {
                guid: p_grounded,
                name: "Grounded".to_string(),
                default_value: ParameterDefault::Bool(false),
            },
            ParameterAsset {
                guid: p_running,
                name: "Running".to_string(),
                default_value: ParameterDefault::Bool(false),
            },
        ],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: m_root,
            name: "Root".to_string(),
            entry_state_guid: Some(s_walk),
            states: vec![
                make_simple_state(s_walk, "Walk", c_walk, Some("Locomotion")),
                st_run,
                make_simple_state(s_jump, "Jump", c_jump, None),
            ],
            transitions: vec![
                TransitionAsset {
                    origin: TransitionOrigin::State(s_walk),
                    destination: TransitionDestination::State(s_run),
                    has_exit_time: false,
                    exit_time: 0.0,
                    duration: 0.2,
                    can_transition_to_self: false,
                    priority: 5,
                    mute: false,
                    solo: false,
                    interruption_source: InterruptionSource::None,
                    ordered_interruption: false,
                    blend_mode: TransitionBlendMode::Inertialization,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: vec![TransitionConditionAsset {
                        param_guid: p_running,
                        mode: ConditionMode::IfTrue,
                        threshold: 0.0,
                    }],
                },
                TransitionAsset {
                    origin: TransitionOrigin::AnyState,
                    destination: TransitionDestination::State(s_jump),
                    has_exit_time: false,
                    exit_time: 0.0,
                    duration: 0.0,
                    can_transition_to_self: false,
                    priority: 10,
                    mute: false,
                    solo: false,
                    interruption_source: InterruptionSource::None,
                    ordered_interruption: false,
                    blend_mode: TransitionBlendMode::Crossfade,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: vec![
                        TransitionConditionAsset {
                            param_guid: p_jump,
                            mode: ConditionMode::Trigger,
                            threshold: 0.0,
                        },
                        TransitionConditionAsset {
                            param_guid: p_grounded,
                            mode: ConditionMode::IfTrue,
                            threshold: 0.0,
                        },
                    ],
                },
            ],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_string(),
            root_machine_guid: m_root,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: Some("DefaultSlot".to_string()),
            sync_group: Some("Locomotion".to_string()),
        }],
    };

    let (compiled, diags) = compile_controller(&asset);
    assert!(diags.is_empty(), "{diags:?}");
    let overrides = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    let id_jump = compiled.find_param_by_guid(p_jump).expect("Jump id");
    let id_grounded = compiled
        .find_param_by_guid(p_grounded)
        .expect("Grounded id");
    let id_running = compiled.find_param_by_guid(p_running).expect("Running id");

    // 1. Arm Trigger("Jump") while Grounded == false -> Trigger MUST NOT be consumed!
    inst.set_trigger(id_jump);
    inst.evaluate(&compiled, &overrides, &[], 0.4, &mut out);
    assert!(
        inst.params.get_trigger(id_jump),
        "Trigger must stay armed when companion condition Grounded == false"
    );
    assert!((inst.layers[0].stack[0].normalized_time - 0.4).abs() < 1e-4);

    // 2. Now set Running == true at phase 0.4 -> Walk -> Run must phase-match near 0.4 AND emit InertializationRequest!
    inst.set_bool(id_running, true);
    inst.evaluate(&compiled, &overrides, &[], 0.05, &mut out);
    let run_sample = out.samples.last().expect("Run clip sample");
    assert!(
        (run_sample.normalized_time - 0.45).abs() < 1e-4,
        "Run in same SyncGroup must enter at Walk's phase (0.45), got {}",
        run_sample.normalized_time
    );
    assert!(out.layers[0].inertialization_request.is_some());

    // 3. Now set Grounded == true -> armed Trigger("Jump") fires immediately & consumes Trigger;
    // any further tick must NOT AnyState self-loop into Jump (`can_transition_to_self == false`).
    inst.set_bool(id_grounded, true);
    inst.evaluate(&compiled, &overrides, &[], 0.05, &mut out);
    assert!(!inst.params.get_trigger(id_jump));
    assert_eq!(inst.layers[0].stack[0].state_id.0, 2); // s_jump

    out.clear();
    inst.evaluate(&compiled, &overrides, &[], 0.05, &mut out);
    let reentered = out
        .transitions
        .iter()
        .any(|t| t.phase == StatePhase::Enter && t.state_id.0 == 2);
    assert!(
        !reentered,
        "AnyState must never re-enter self when disabled"
    );
}

#[test]
fn test_montage_sections_overlap_policies_and_combo_cut_window_end() {
    let c_base = StableClipId(10);
    let c_combo = StableClipId(20);
    let c_other = StableClipId(21);
    let m_root = StableMachineId(1);
    let s_idle = StableNodeId(1);

    let ctrl_asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: 0x202,
        name: "MontageTest".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_base,
                name: "Idle".to_string(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_combo,
                name: "Combo".to_string(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_other,
                name: "Roar".to_string(),
                default_clip_asset_guid: 3,
                duration_secs: 1.0,
            },
        ],
        parameters: Vec::new(),
        curve_names: vec![(StableCurveId(1), "WeaponTrail".to_string())],
        state_machines: vec![StateMachineAsset {
            guid: m_root,
            name: "Root".to_string(),
            entry_state_guid: Some(s_idle),
            states: vec![make_simple_state(s_idle, "Idle", c_base, None)],
            transitions: Vec::new(),
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Upper".to_string(),
            root_machine_guid: m_root,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Additive(AdditiveSpace::Local),
            mask_name: Some("UpperMask".to_string()),
            montage_slot: Some("UpperBodySlot".to_string()),
            sync_group: None,
        }],
    };

    let (compiled, _) = compile_controller(&ctrl_asset);
    let overrides = compiled.default_clip_table();

    let combo_asset = MontageAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: StableMontageId(500),
        name: "ComboMontage".to_string(),
        clip_slot_guid: c_combo,
        duration_secs: 1.0,
        slot_name: "UpperBodySlot".to_string(),
        slot_group: Some("Action".to_string()),
        overlap_policy: SlotOverlapPolicy::Queue,
        blend_in_duration: 0.0,
        blend_in_curve: BlendCurve::Linear,
        blend_out_duration: 0.1,
        blend_out_curve: BlendCurve::Linear,
        root_motion_mode: RootMotionMode::extract_all(),
        sections: vec![
            MontageSectionAsset {
                name: "Attack_1".to_string(),
                start_norm: 0.0,
                end_norm: 0.5,
                next_section: None,
            },
            MontageSectionAsset {
                name: "Attack_2".to_string(),
                start_norm: 0.5,
                end_norm: 1.0,
                next_section: None,
            },
        ],
        events: Vec::new(),
        event_windows: vec![AnimEventWindowDef {
            guid: StableEventId(99),
            name: "Hitbox".to_string(),
            start_norm: 0.1,
            end_norm: 0.45,
            float_val: 25.0,
            int_val: 7,
        }],
        curves: vec![FloatCurveAsset {
            guid: StableCurveId(1),
            name: "WeaponTrail".to_string(),
            keys: vec![
                FloatCurveKey {
                    time_norm: 0.0,
                    value: 0.0,
                    in_tangent: 0.0,
                    out_tangent: 0.0,
                    tangent_mode: TangentMode::Linear,
                },
                FloatCurveKey {
                    time_norm: 1.0,
                    value: 1.0,
                    in_tangent: 0.0,
                    out_tangent: 0.0,
                    tangent_mode: TangentMode::Linear,
                },
            ],
        }],
        warp_windows: vec![WarpWindowAsset {
            target_name: "Enemy".to_string(),
            start_norm: 0.05,
            end_norm: 0.4,
            warp_translation: true,
            warp_rotation: true,
        }],
    };
    let (combo_m, m_diags) = crate::CompiledMontage::compile(&combo_asset, &compiled);
    assert!(m_diags.is_empty());

    let sec1 = combo_m.find_section("Attack_1").expect("sec1");
    let sec2 = combo_m.find_section("Attack_2").expect("sec2");
    let hitbox_id = combo_m.event_windows[0].event_id;
    let montages = [combo_m];

    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    // Start Attack_1 and step into active Hitbox [0.1, 0.45].
    inst.play_montage(
        MontagePlayRequest {
            montage_id: MontageId(0),
            start_section: Some(sec1),
            play_rate: 1.0,
        },
        &montages,
    );
    // Test SlotOverlapPolicy::Queue: second play queues instead of dropping.
    inst.play_montage(
        MontagePlayRequest {
            montage_id: MontageId(0),
            start_section: Some(sec2),
            play_rate: 1.0,
        },
        &montages,
    );
    assert_eq!(inst.montages.queued.len(), 1);

    inst.evaluate(&compiled, &overrides, &montages, 0.2, &mut out);
    assert!(
        out.events
            .iter()
            .any(|e| e.event_id == hitbox_id && e.phase == EventPhase::WindowStart)
    );
    assert!(!out.warp_windows.is_empty());
    assert!(!out.curves.is_empty());
    assert!(
        out.samples
            .iter()
            .any(|s| s.slot_id.is_some() && s.layer_id.0 == 0),
        "Montage must inject sample inside matching layer slot so UpperMask applies"
    );

    // Interrupt Attack_1 mid-hitbox by jumping to Attack_2 -> MUST emit WindowEnd immediately!
    assert!(inst.jump_to_montage_section(MontageId(0), sec2, &montages));
    inst.evaluate(&compiled, &overrides, &montages, 0.05, &mut out);
    assert!(
        out.events
            .iter()
            .any(|e| e.event_id == hitbox_id && e.phase == EventPhase::WindowEnd),
        "Combo cut via jump_to_montage_section must close open hitbox with WindowEnd on same frame"
    );
}

#[test]
fn test_lod_event_sweep_and_snapshot_determinism_and_hot_reload() {
    let p_speed = StableParamId(stable_guid_from_bytes(b"Speed"));
    let c_walk = StableClipId(10);
    let m_root = StableMachineId(1);
    let s_walk = StableNodeId(100);
    let s_extra = StableNodeId(101);

    let mut st_walk = make_simple_state(s_walk, "Walk", c_walk, None);
    st_walk.events.push(AnimEventDef {
        guid: StableEventId(1),
        name: "StepL".to_string(),
        normalized_time: 0.25,
        float_val: 1.0,
        int_val: 1,
    });
    st_walk.events.push(AnimEventDef {
        guid: StableEventId(2),
        name: "StepR".to_string(),
        normalized_time: 0.75,
        float_val: 2.0,
        int_val: 2,
    });
    st_walk.event_windows.push(AnimEventWindowDef {
        guid: StableEventId(3),
        name: "ActiveBox".to_string(),
        start_norm: 0.15,
        end_norm: 0.9,
        float_val: 3.0,
        int_val: 3,
    });

    let asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: 0x303,
        name: "SweepAndSnapshot".to_string(),
        clip_slots: vec![ClipSlotAsset {
            guid: c_walk,
            name: "Walk".to_string(),
            default_clip_asset_guid: 1,
            duration_secs: 1.0,
        }],
        parameters: vec![ParameterAsset {
            guid: p_speed,
            name: "Speed".to_string(),
            default_value: ParameterDefault::Float {
                default: 0.0,
                damp_time: 0.2,
            },
        }],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: m_root,
            name: "Root".to_string(),
            entry_state_guid: Some(s_walk),
            states: vec![st_walk, make_simple_state(s_extra, "Extra", c_walk, None)],
            transitions: vec![TransitionAsset {
                origin: TransitionOrigin::State(s_walk),
                destination: TransitionDestination::State(s_extra),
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
                    param_guid: p_speed,
                    mode: ConditionMode::Greater,
                    threshold: 5.0,
                }],
            }],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_string(),
            root_machine_guid: m_root,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };

    let (compiled_v1, _) = compile_controller(&asset);
    let overrides = compiled_v1.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled_v1);
    inst.set_lod(4, true);
    let mut out = AnimatorEvalOutput::default();

    // Tick 1 of 4 executes evaluation at dt = 0.2s (sweeps ActiveBox Start/Tick), Ticks 2..4 accumulate & replay cache.
    inst.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out);
    assert!(
        out.events
            .iter()
            .any(|e| e.phase == EventPhase::WindowStart)
    );
    inst.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out);
    assert!(out.events.is_empty());
    inst.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out);
    inst.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out);

    // Tick 5 executes accumulated dt = 0.6s -> must chronologically sweep both StepL(0.25) AND StepR(0.75) without skipping!
    inst.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out);
    let points: Vec<i32> = out
        .events
        .iter()
        .filter(|e| e.phase == EventPhase::Point)
        .map(|e| e.int_val)
        .collect();
    assert_eq!(points, vec![1, 2]);

    // Test 6: Bit-identical AnimatorSnapshot capture -> advance -> restore -> advance comparison.
    let speed_id = compiled_v1.find_param_by_guid(p_speed).expect("Speed");
    inst.set_float(speed_id, 10.0);
    let snap = inst.capture_snapshot();
    let mut out_ref = AnimatorEvalOutput::default();
    for _ in 0..5 {
        inst.evaluate(&compiled_v1, &overrides, &[], 0.05, &mut out_ref);
    }
    assert!(inst.restore_snapshot(&snap));
    let mut out_restored = AnimatorEvalOutput::default();
    for _ in 0..5 {
        inst.evaluate(&compiled_v1, &overrides, &[], 0.05, &mut out_restored);
    }
    assert_eq!(
        out_ref, out_restored,
        "Snapshot restore must produce bit-identical AnimatorEvalOutput"
    );

    // Test 5 (Deleted state on hot-reload): active state removed -> entry fallback + WindowEnd + diagnostic.
    let mut inst_hr = AnimatorInstance::new(&compiled_v1);
    inst_hr.set_lod(1, false);
    inst_hr.evaluate(&compiled_v1, &overrides, &[], 0.2, &mut out); // enters s_walk and opens ActiveBox window!

    let mut asset_v2 = asset;
    asset_v2.state_machines[0].states.remove(0); // delete s_walk!
    asset_v2.state_machines[0].entry_state_guid = Some(s_extra);
    let (compiled_v2, _) = compile_controller(&asset_v2);
    let mut reload_diags = Vec::new();
    inst_hr.reconcile_hot_reload(&compiled_v1, &compiled_v2, &mut reload_diags);
    assert!(!reload_diags.is_empty());
    inst_hr.evaluate(
        &compiled_v2,
        &compiled_v2.default_clip_table(),
        &[],
        0.016,
        &mut out,
    );
    assert!(
        out.events.iter().any(|e| e.phase == EventPhase::WindowEnd),
        "Deleted active state on hot-reload must emit WindowEnd for open windows"
    );
    assert!(
        out.transitions.iter().any(|t| t.phase == StatePhase::Exit)
            && out.transitions.iter().any(|t| t.phase == StatePhase::Enter)
    );
}

#[test]
fn test_runtime_fuzz_evil_deltas_and_parameters_never_panic() {
    let mut asset = crate::tests::build_golden_controller_for_fuzz();
    let (compiled, _) = compile_controller(&asset);
    let overrides = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    for &dt in &[
        0.0f32,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1e6,
        0.016,
    ] {
        for p_idx in 0..compiled.parameters.len() {
            let pid = crate::ParamId(p_idx as u32);
            inst.set_float(pid, dt);
            inst.set_bool(pid, p_idx % 2 == 0);
            inst.set_trigger(pid);
        }
        inst.evaluate(&compiled, &overrides, &[], dt, &mut out);
        assert!(
            out.samples
                .iter()
                .all(|s| s.normalized_time.is_finite() && s.weight.is_finite())
        );
    }

    // Also test unknown future format_version compilation + evaluation parity.
    asset.format_version = ANIMATOR_FORMAT_VERSION + 1;
    let (future_c, future_d) = compile_controller(&asset);
    assert!(
        future_d
            .iter()
            .any(|d| d.code == DiagnosticCode::UnsupportedFormatVersion)
    );
    let mut future_inst = AnimatorInstance::new(&future_c);
    future_inst.evaluate(
        &future_c,
        &future_c.default_clip_table(),
        &[],
        0.016,
        &mut out,
    );
    assert!(out.layers.is_empty());
}

#[test]
fn test_pose_graph_state_emits_full_64bit_guid_param_scalars_and_lod_replay() {
    let high_guid = 0xDEAD_BEEF_CAFE_BABE_u64;
    let m_root = StableMachineId(1);
    let s_pg = StableNodeId(10);
    let p_blend = StableParamId(20);
    let p_int = StableParamId(21);
    let asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0xAA11,
        name: "PoseGraphCtrl".to_string(),
        clip_slots: Vec::new(),
        parameters: vec![
            ParameterAsset {
                guid: p_blend,
                name: "UpperBlend".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.75,
                    damp_time: 0.0,
                },
            },
            ParameterAsset {
                guid: p_int,
                name: "Stance".to_string(),
                default_value: ParameterDefault::Int(2),
            },
        ],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: m_root,
            name: "Root".to_string(),
            entry_state_guid: Some(s_pg),
            states: vec![StateAsset {
                guid: s_pg,
                name: "LocomotionPG".to_string(),
                motion: StateMotionAsset::PoseGraph {
                    graph_guid: high_guid,
                },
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
                warp_target: None,
                events: Vec::new(),
                event_windows: Vec::new(),
                curves: Vec::new(),
                warp_windows: Vec::new(),
                editor_pos: [0.0, 0.0],
            }],
            transitions: Vec::new(),
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_string(),
            root_machine_guid: m_root,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };

    let (compiled, diags) = compile_controller(&asset);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert_eq!(
        compiled.find_pose_graph_guid(crate::PoseGraphId(0)),
        Some(high_guid)
    );
    assert_eq!(compiled.find_pose_graph_guid(crate::PoseGraphId(99)), None);

    let mut inst = AnimatorInstance::new(&compiled);
    inst.update_interval = 2;
    let overrides = compiled.default_clip_table();
    let mut out = AnimatorEvalOutput::default();

    // Frame 0 steps live; Frame 1 replays cached pose_graphs and param_scalars.
    inst.evaluate(&compiled, &overrides, &[], 0.016, &mut out);
    assert_eq!(out.pose_graphs.len(), 1);
    assert_eq!(out.pose_graphs[0].graph_guid, high_guid);
    assert_eq!(out.param_scalars, vec![0.75, 2.0]);

    inst.evaluate(&compiled, &overrides, &[], 0.016, &mut out);
    assert_eq!(out.pose_graphs.len(), 1);
    assert_eq!(out.pose_graphs[0].graph_guid, high_guid);
    assert_eq!(out.param_scalars, vec![0.75, 2.0]);
}
