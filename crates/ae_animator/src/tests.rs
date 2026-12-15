// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive compilation, Delaunay blend space, diagnostic, and fuzz tests for `ae_animator`.

use crate::{
    ANIMATOR_FORMAT_VERSION, AdditiveSpace, AnimEventDef, AnimEventWindowDef, AnimationCodecId,
    AnimatorControllerAsset, AnimatorEvalOutput, AnimatorOverrideAsset, BlendCurve,
    BlendPoint1DAsset, BlendPoint2DAsset, ClipOverrideEntry, ClipSlotAsset, CompiledBlendPoint2D,
    CompiledStateMotion, ConditionMode, DiagnosticCode, DirectBlendEntryAsset, InterruptionSource,
    LayerAsset, LayerBlendMode, ParamId, ParameterAsset, ParameterDefault, RootMotionMode,
    StableClipId, StableEventId, StableLayerId, StableMachineId, StableNodeId, StableParamId,
    StateAsset, StateMachineAsset, StateMotionAsset, SyncGroupId, TransitionAsset,
    TransitionBlendMode, TransitionConditionAsset, TransitionDestination, TransitionOrigin,
    compile_controller, compile_override, stable_guid_from_bytes, triangulate_blend_space_2d,
};

pub(super) fn build_golden_controller_for_fuzz() -> AnimatorControllerAsset {
    build_golden_controller()
}

fn build_golden_controller() -> AnimatorControllerAsset {
    let p_speed = StableParamId(stable_guid_from_bytes(b"Speed"));
    let p_dir_x = StableParamId(stable_guid_from_bytes(b"DirX"));
    let p_dir_y = StableParamId(stable_guid_from_bytes(b"DirY"));
    let p_grounded = StableParamId(stable_guid_from_bytes(b"Grounded"));
    let p_attack = StableParamId(stable_guid_from_bytes(b"Attack"));
    let p_smile = StableParamId(stable_guid_from_bytes(b"Smile"));

    let c_idle = StableClipId(10);
    let c_walk = StableClipId(11);
    let c_run = StableClipId(12);
    let c_strafe_l = StableClipId(13);
    let c_strafe_r = StableClipId(14);
    let c_smile = StableClipId(15);

    let m_root = StableMachineId(100);
    let m_locomotion = StableMachineId(101);
    let s_loco_sub = StableNodeId(1000);
    let s_idle = StableNodeId(1001);
    let s_blend2d = StableNodeId(1002);
    let s_direct = StableNodeId(1003);
    let s_pose_graph = StableNodeId(1004);

    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: 0xAE01_0001,
        name: "HeroController".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "Idle".to_string(),
                default_clip_asset_guid: 5000,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_walk,
                name: "Walk".to_string(),
                default_clip_asset_guid: 5001,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_run,
                name: "Run".to_string(),
                default_clip_asset_guid: 5002,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_strafe_l,
                name: "StrafeL".to_string(),
                default_clip_asset_guid: 5003,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_strafe_r,
                name: "StrafeR".to_string(),
                default_clip_asset_guid: 5004,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_smile,
                name: "Smile".to_string(),
                default_clip_asset_guid: 5005,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: p_speed,
                name: "Speed".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.1,
                },
            },
            ParameterAsset {
                guid: p_dir_x,
                name: "DirX".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.05,
                },
            },
            ParameterAsset {
                guid: p_dir_y,
                name: "DirY".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.05,
                },
            },
            ParameterAsset {
                guid: p_grounded,
                name: "Grounded".to_string(),
                default_value: ParameterDefault::Bool(true),
            },
            ParameterAsset {
                guid: p_attack,
                name: "Attack".to_string(),
                default_value: ParameterDefault::Trigger,
            },
            ParameterAsset {
                guid: p_smile,
                name: "Smile".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.0,
                },
            },
        ],
        curve_names: vec![(crate::StableCurveId(1), "DisableLegIK".to_string())],
        state_machines: vec![
            StateMachineAsset {
                guid: m_root,
                name: "Root".to_string(),
                entry_state_guid: Some(s_loco_sub),
                states: vec![
                    StateAsset {
                        guid: s_loco_sub,
                        name: "Locomotion".to_string(),
                        motion: StateMotionAsset::SubStateMachine(m_locomotion),
                        speed: 1.0,
                        speed_param_guid: None,
                        motion_time_param_guid: None,
                        cycle_offset: 0.0,
                        cycle_offset_param_guid: None,
                        mirror: false,
                        mirror_param_guid: None,
                        looping: true,
                        sync_group: Some("Locomotion".to_string()),
                        root_motion_mode: RootMotionMode::default(),
                        warp_target: None,
                        events: Vec::new(),
                        event_windows: Vec::new(),
                        curves: Vec::new(),
                        warp_windows: Vec::new(),
                        editor_pos: [0.0, 0.0],
                    },
                    StateAsset {
                        guid: s_direct,
                        name: "FaceDirect".to_string(),
                        motion: StateMotionAsset::BlendTreeDirect {
                            entries: vec![DirectBlendEntryAsset {
                                clip_guid: c_smile,
                                weight_param_guid: p_smile,
                            }],
                        },
                        speed: 1.0,
                        speed_param_guid: None,
                        motion_time_param_guid: None,
                        cycle_offset: 0.0,
                        cycle_offset_param_guid: None,
                        mirror: false,
                        mirror_param_guid: None,
                        looping: false,
                        sync_group: None,
                        root_motion_mode: RootMotionMode::extract_all(),
                        warp_target: Some("AttackTarget".to_string()),
                        events: vec![AnimEventDef {
                            guid: StableEventId(1),
                            name: "Footstep".to_string(),
                            normalized_time: 0.5,
                            float_val: 1.0,
                            int_val: 2,
                        }],
                        event_windows: vec![AnimEventWindowDef {
                            guid: StableEventId(2),
                            name: "Hitbox".to_string(),
                            start_norm: 0.25,
                            end_norm: 0.65,
                            float_val: 15.0,
                            int_val: 1,
                        }],
                        curves: Vec::new(),
                        warp_windows: Vec::new(),
                        editor_pos: [240.0, 0.0],
                    },
                    StateAsset {
                        guid: s_pose_graph,
                        name: "FuturePoseGraph".to_string(),
                        motion: StateMotionAsset::PoseGraph { graph_guid: 99 },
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
                        events: Vec::new(),
                        event_windows: Vec::new(),
                        curves: Vec::new(),
                        warp_windows: Vec::new(),
                        editor_pos: [480.0, 0.0],
                    },
                ],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(s_loco_sub),
                    destination: TransitionDestination::State(s_direct),
                    has_exit_time: false,
                    exit_time: 0.0,
                    duration: 0.12,
                    can_transition_to_self: false,
                    priority: 10,
                    mute: false,
                    solo: false,
                    interruption_source: InterruptionSource::CurrentThenNext,
                    ordered_interruption: true,
                    blend_mode: TransitionBlendMode::Inertialization,
                    blend_curve: BlendCurve::EaseInOut,
                    blend_profile: Some("UpperBodyFast".to_string()),
                    conditions: vec![
                        TransitionConditionAsset {
                            param_guid: p_attack,
                            mode: ConditionMode::Trigger,
                            threshold: 0.0,
                        },
                        TransitionConditionAsset {
                            param_guid: p_grounded,
                            mode: ConditionMode::IfTrue,
                            threshold: 0.0,
                        },
                    ],
                }],
            },
            StateMachineAsset {
                guid: m_locomotion,
                name: "LocomotionSub".to_string(),
                entry_state_guid: Some(s_idle),
                states: vec![
                    StateAsset {
                        guid: s_idle,
                        name: "Idle".to_string(),
                        motion: StateMotionAsset::BlendTree1D {
                            param_guid: p_speed,
                            sync_group: Some("Locomotion".to_string()),
                            points: vec![
                                BlendPoint1DAsset {
                                    clip_guid: c_idle,
                                    threshold: 0.0,
                                    speed: 1.0,
                                },
                                BlendPoint1DAsset {
                                    clip_guid: c_walk,
                                    threshold: 2.0,
                                    speed: 1.0,
                                },
                            ],
                        },
                        speed: 1.0,
                        speed_param_guid: Some(p_speed),
                        motion_time_param_guid: None,
                        cycle_offset: 0.0,
                        cycle_offset_param_guid: None,
                        mirror: false,
                        mirror_param_guid: None,
                        looping: true,
                        sync_group: Some("Locomotion".to_string()),
                        root_motion_mode: RootMotionMode::default(),
                        warp_target: None,
                        events: Vec::new(),
                        event_windows: Vec::new(),
                        curves: Vec::new(),
                        warp_windows: Vec::new(),
                        editor_pos: [0.0, 0.0],
                    },
                    StateAsset {
                        guid: s_blend2d,
                        name: "Move2D".to_string(),
                        motion: StateMotionAsset::BlendTree2D {
                            param_x_guid: p_dir_x,
                            param_y_guid: p_dir_y,
                            sync_group: Some("Locomotion".to_string()),
                            points: vec![
                                BlendPoint2DAsset {
                                    clip_guid: c_idle,
                                    position: [0.0, 0.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: c_run,
                                    position: [0.0, 1.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: c_strafe_l,
                                    position: [-1.0, 0.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: c_strafe_r,
                                    position: [1.0, 0.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: c_walk,
                                    position: [0.0, -1.0],
                                    speed: 1.0,
                                },
                            ],
                        },
                        speed: 1.0,
                        speed_param_guid: None,
                        motion_time_param_guid: None,
                        cycle_offset: 0.0,
                        cycle_offset_param_guid: None,
                        mirror: false,
                        mirror_param_guid: None,
                        looping: true,
                        sync_group: Some("Locomotion".to_string()),
                        root_motion_mode: RootMotionMode::default(),
                        warp_target: None,
                        events: Vec::new(),
                        event_windows: Vec::new(),
                        curves: Vec::new(),
                        warp_windows: Vec::new(),
                        editor_pos: [200.0, 0.0],
                    },
                ],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(s_idle),
                    destination: TransitionDestination::State(s_blend2d),
                    has_exit_time: false,
                    exit_time: 0.0,
                    duration: 0.2,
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
                        threshold: 0.1,
                    }],
                }],
            },
        ],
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
    }
}

#[test]
fn test_compile_golden_controller_roundtrip_and_override_table() {
    let asset = build_golden_controller();
    let json = serde_json::to_string(&asset).expect("serialize controller asset");
    let decoded: AnimatorControllerAsset =
        serde_json::from_str(&json).expect("deserialize controller asset");
    assert_eq!(decoded, asset);

    let (compiled, diags) = compile_controller(&decoded);
    assert!(
        diags.is_empty(),
        "Golden controller must compile cleanly without diagnostics: {diags:?}"
    );
    assert_eq!(compiled.format_version, ANIMATOR_FORMAT_VERSION);
    assert_eq!(compiled.codec_id, AnimationCodecId::ConstantStripped);
    assert_eq!(compiled.layers.len(), 1);
    assert_eq!(compiled.state_machines.len(), 2);
    assert!(compiled.find_param_by_name("Speed").is_some());
    assert!(
        compiled
            .find_param_by_guid(StableParamId(stable_guid_from_bytes(b"Attack")))
            .is_some()
    );

    // Verify BlendTree2D inside sub-state machine compiled non-degenerate Delaunay triangles.
    let loco = &compiled.state_machines[1];
    match &loco.states[1].motion {
        CompiledStateMotion::BlendTree2D(bs) => {
            assert_eq!(bs.points.len(), 5);
            assert!(
                !bs.triangles.is_empty(),
                "Diamond 2D blend space must triangulate"
            );
            assert!(!bs.hull_edges.is_empty());
        }
        other => panic!("Expected BlendTree2D, got {other:?}"),
    }

    // Verify ClipOverrideTable swaps only the targeted variant clip.
    let override_asset = AnimatorOverrideAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        base_controller_guid: compiled.guid,
        overrides: vec![ClipOverrideEntry {
            clip_slot_guid: StableClipId(12),
            override_clip_asset_guid: 9999,
        }],
    };
    let (override_table, ov_diags) = compile_override(&override_asset, &compiled);
    assert!(ov_diags.is_empty());
    assert_eq!(override_table.slot_to_asset_guid[0], 5000);
    assert_eq!(override_table.slot_to_asset_guid[2], 9999);

    let mut out = AnimatorEvalOutput::default();
    out.clear();
    assert!(out.samples.is_empty());
}

#[test]
fn test_blend_space_2d_delaunay_barycentric_and_hull_clamping() {
    let pts = vec![
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(0),
            position: [0.0, 0.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(1),
            position: [1.0, 0.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(2),
            position: [0.0, 1.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(3),
            position: [-1.0, 0.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(4),
            position: [0.0, -1.0],
            speed: 1.0,
        },
    ];
    let (tris, hull, degenerate) = triangulate_blend_space_2d(&pts);
    assert!(!degenerate);
    assert_eq!(tris.len(), 4);
    assert_eq!(hull.len(), 4);

    let bs = crate::CompiledBlendSpace2D {
        param_x: ParamId(0),
        param_y: ParamId(1),
        sync_group: Some(SyncGroupId(0)),
        points: pts,
        triangles: tris,
        hull_edges: hull,
    };

    let mut hint = 0u32;
    let mut weights = Vec::new();

    // Diagonal interior point (0.25, 0.25) -> 0.5*Center + 0.25*Right + 0.25*Up.
    bs.sample_weights([0.25, 0.25], &mut hint, &mut weights);
    let sum: f32 = weights.iter().map(|(_, w, _)| *w).sum();
    assert!((sum - 1.0).abs() < 1e-4);
    assert!(weights.iter().all(|(_, w, _)| *w >= 0.0));
    let w_center = weights
        .iter()
        .find(|(id, _, _)| id.0 == 0)
        .map(|(_, w, _)| *w)
        .unwrap_or(0.0);
    assert!((w_center - 0.5).abs() < 1e-4);

    // Far out-of-hull query (5.0, 5.0) must clamp orthogonally to the (1,0)-(0,1) edge (0.5, 0.5).
    bs.sample_weights([5.0, 5.0], &mut hint, &mut weights);
    let out_sum: f32 = weights.iter().map(|(_, w, _)| *w).sum();
    assert!((out_sum - 1.0).abs() < 1e-4);
    assert!(weights.iter().all(|(_, w, _)| *w >= 0.0 && *w <= 1.0));
    assert_eq!(weights.len(), 2);

    // Collinear & NaN boundary check: zero panics, finite clamped weights.
    let collinear = vec![
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(0),
            position: [-1.0, 0.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(1),
            position: [0.0, 0.0],
            speed: 1.0,
        },
        CompiledBlendPoint2D {
            clip_slot: crate::ClipSlotId(2),
            position: [1.0, 0.0],
            speed: 1.0,
        },
    ];
    let (c_tris, c_hull, c_deg) = triangulate_blend_space_2d(&collinear);
    assert!(c_tris.is_empty());
    assert_eq!(c_hull.len(), 2);
    assert!(c_deg);

    let bs_col = crate::CompiledBlendSpace2D {
        param_x: ParamId(0),
        param_y: ParamId(1),
        sync_group: None,
        points: collinear,
        triangles: c_tris,
        hull_edges: c_hull,
    };
    bs_col.sample_weights([f32::NAN, f32::INFINITY], &mut hint, &mut weights);
    assert_eq!(weights.len(), 1);
    assert!((weights[0].1 - 1.0).abs() < 1e-5);
}

#[test]
fn test_compile_diagnostics_catch_cycles_mismatches_and_newer_format_version() {
    let mut asset = build_golden_controller();
    // Introduce a cycle M1 -> M0, missing clip, parameter type mismatch, and NaN duration.
    let m0_guid = asset.state_machines[0].guid;
    asset.state_machines[1].states[0].motion = StateMotionAsset::SubStateMachine(m0_guid);
    asset.state_machines[1].states[0].speed = f32::NAN;
    asset.state_machines[0].transitions[0]
        .conditions
        .push(TransitionConditionAsset {
            param_guid: StableParamId(stable_guid_from_bytes(b"Speed")),
            mode: ConditionMode::Trigger,
            threshold: 0.0,
        });
    asset.state_machines[0].states[1].motion = StateMotionAsset::Clip(StableClipId(999_999));

    let (compiled, diags) = compile_controller(&asset);
    assert!(
        diags
            .iter()
            .any(|d| d.code == DiagnosticCode::InvalidSubStateMachine)
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == DiagnosticCode::NonFiniteNumericValue)
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == DiagnosticCode::ParameterTypeMismatch)
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == DiagnosticCode::MissingClipSlot)
    );
    assert!(compiled.state_machines[0].per_state_transitions[0][0].has_broken_condition);
    assert!(matches!(
        compiled.state_machines[0].states[1].motion,
        CompiledStateMotion::MissingFallback
    ));

    // Newer unknown format_version must never panic and must report UnsupportedFormatVersion.
    asset.format_version = ANIMATOR_FORMAT_VERSION + 42;
    let (future_compiled, future_diags) = compile_controller(&asset);
    assert!(future_compiled.layers.is_empty());
    assert!(
        future_diags
            .iter()
            .any(|d| d.code == DiagnosticCode::UnsupportedFormatVersion)
    );
}

#[test]
fn test_corrupt_and_randomized_assets_never_panic_on_compile() {
    let mut rng: u64 = 0xDEAD_BEEF_CAFE_BABEu64;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    for case_idx in 0..64 {
        let evil_f32 = match case_idx % 4 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            _ => (next_u64() % 100) as f32 * 0.25,
        };
        let asset = AnimatorControllerAsset {
            format_version: if case_idx % 16 == 0 {
                ANIMATOR_FORMAT_VERSION + 5
            } else {
                ANIMATOR_FORMAT_VERSION
            },
            codec_id: AnimationCodecId::Quantized48Bit,
            guid: next_u64(),
            name: String::new(),
            clip_slots: vec![ClipSlotAsset {
                guid: StableClipId(case_idx % 3), // intentionally includes invalid 0 and duplicates
                name: String::new(),
                default_clip_asset_guid: next_u64(),
                duration_secs: evil_f32,
            }],
            parameters: vec![ParameterAsset {
                guid: StableParamId(case_idx % 2),
                name: "P".to_string(),
                default_value: ParameterDefault::Float {
                    default: evil_f32,
                    damp_time: evil_f32,
                },
            }],
            curve_names: vec![(crate::StableCurveId(0), String::new())],
            state_machines: vec![StateMachineAsset {
                guid: StableMachineId((case_idx % 3) + 1),
                name: "M".to_string(),
                entry_state_guid: Some(StableNodeId(next_u64())),
                states: vec![StateAsset {
                    guid: StableNodeId(case_idx % 2),
                    name: "S".to_string(),
                    motion: StateMotionAsset::BlendTree2D {
                        param_x_guid: StableParamId(1),
                        param_y_guid: StableParamId(99),
                        sync_group: None,
                        points: vec![BlendPoint2DAsset {
                            clip_guid: StableClipId(1),
                            position: [evil_f32, evil_f32],
                            speed: evil_f32,
                        }],
                    },
                    speed: evil_f32,
                    speed_param_guid: Some(StableParamId(next_u64())),
                    motion_time_param_guid: None,
                    cycle_offset: evil_f32,
                    cycle_offset_param_guid: None,
                    mirror: true,
                    mirror_param_guid: Some(StableParamId(1)),
                    looping: true,
                    sync_group: None,
                    root_motion_mode: RootMotionMode::default(),
                    warp_target: None,
                    events: vec![AnimEventDef {
                        guid: StableEventId(0),
                        name: String::new(),
                        normalized_time: evil_f32,
                        float_val: evil_f32,
                        int_val: -1,
                    }],
                    event_windows: vec![AnimEventWindowDef {
                        guid: StableEventId(0),
                        name: String::new(),
                        start_norm: evil_f32,
                        end_norm: evil_f32,
                        float_val: evil_f32,
                        int_val: 0,
                    }],
                    curves: Vec::new(),
                    warp_windows: Vec::new(),
                    editor_pos: [evil_f32, 0.0],
                }],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(StableNodeId(next_u64())),
                    destination: TransitionDestination::State(StableNodeId(next_u64())),
                    has_exit_time: true,
                    exit_time: evil_f32,
                    duration: evil_f32,
                    can_transition_to_self: false,
                    priority: 0,
                    mute: false,
                    solo: false,
                    interruption_source: InterruptionSource::None,
                    ordered_interruption: false,
                    blend_mode: TransitionBlendMode::Crossfade,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: vec![TransitionConditionAsset {
                        param_guid: StableParamId(next_u64()),
                        mode: ConditionMode::GreaterOrEqual,
                        threshold: evil_f32,
                    }],
                }],
            }],
            layers: vec![LayerAsset {
                guid: StableLayerId(case_idx % 2),
                name: "L".to_string(),
                root_machine_guid: StableMachineId(1),
                default_weight: evil_f32,
                blend_mode: LayerBlendMode::Additive(AdditiveSpace::Mesh),
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            }],
        };
        let (compiled, _diags) = compile_controller(&asset);
        assert!(compiled.layers.len() <= 1);
    }
}
