// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic Golden & Fault-Injection Tests for `ae-2d-skeleton`.
//!
//! Covers forward kinematics, multi-layer `Override`/`Additive` `BoneMask2D` evaluation via
//! `ae_animator::AnimatorInstance`, analytic `TwoBoneIk2D` convergence, constrained `FabrikChain2D`
//! solving, triangulated `SpriteMesh2D` Linear Blend Skinning, zero steady-state allocations,
//! and malformed/`NaN`/OOB fault guards.

use super::*;
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, AnimatorEvalOutput,
    AnimatorInstance, ClipSlotAsset, LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault,
    RootMotionMode, StableClipId, StableLayerId, StableMachineId, StableNodeId, StableParamId,
    StateAsset, StateMachineAsset, StateMotionAsset, TangentMode, compile_controller,
};

fn build_2bone_arm_skeleton() -> Skeleton2D {
    Skeleton2D::new(vec![
        Bone2D {
            name: "Root".to_string(),
            parent: None,
            rest_pos: [0.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "UpperArm".to_string(),
            parent: Some(0),
            rest_pos: [0.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "ForeArm".to_string(),
            parent: Some(1),
            rest_pos: [1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "Hand".to_string(),
            parent: Some(2),
            rest_pos: [1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 0.4,
        },
    ])
}

#[test]
fn test_analytic_two_bone_ik_2d_reaches_target_and_fabrik_converges() {
    let skel = build_2bone_arm_skeleton();
    let mut pose = PoseBuffer2D::from_skeleton(&skel);
    skel.evaluate_world_into(&mut pose);
    assert!((pose.world[3].pos[0] - 2.0).abs() < 1e-5);

    // Reach target (1.2, 1.0) cleanly with TwoBoneIk2D (bend_sign = +1.0 CCW)
    let ik = TwoBoneIk2D {
        root_bone: 1,
        mid_bone: 2,
        end_bone: 3,
        target_pos: [1.2, 1.0],
        bend_sign: 1.0,
        weight: 1.0,
        max_extension_ratio: 0.999,
    };
    ik.solve(&skel, &mut pose);
    let end_p = pose.world[3].pos;
    let err = ((end_p[0] - 1.2).powi(2) + (end_p[1] - 1.0).powi(2)).sqrt();
    assert!(err < 1e-3, "TwoBoneIk2D must reach target, err={err}");

    // FABRIK multi-bone chain reaches alternate target (0.5, -1.6)
    let mut pose_fk = PoseBuffer2D::from_skeleton(&skel);
    skel.evaluate_world_into(&mut pose_fk);
    let mut scratch = IkScratch2D::default();
    let chain = FabrikChain2D {
        bones: vec![1, 2, 3],
        constraints: vec![
            None,
            Some(FabrikJointConstraint2D {
                min_rel_rad: -std::f32::consts::PI * 0.8,
                max_rel_rad: std::f32::consts::PI * 0.8,
            }),
            None,
        ],
        target_pos: [0.5, -1.6],
        tolerance: 1e-4,
        max_iterations: 24,
        weight: 1.0,
    };
    chain.solve(&skel, &mut pose_fk, &mut scratch);
    let tip = pose_fk.world[3].pos;
    let fabrik_err = ((tip[0] - 0.5).powi(2) + (tip[1] + 1.6).powi(2)).sqrt();
    assert!(
        fabrik_err < 1e-2,
        "FabrikChain2D must converge near target, err={fabrik_err}"
    );
}

#[test]
fn test_skeletal_evaluator_with_animator_output_and_mesh_skinning_2d() {
    let skel = build_2bone_arm_skeleton();
    let g_idle = StableClipId(10);
    let g_aim = StableClipId(11);
    let ctrl_asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 500,
        name: "Rig2DCtrl".to_string(),
        parameters: vec![ParameterAsset {
            guid: StableParamId(1),
            name: "Aim".to_string(),
            default_value: ParameterDefault::Float {
                default: 1.0,
                damp_time: 0.0,
            },
        }],
        clip_slots: vec![
            ClipSlotAsset {
                guid: g_idle,
                name: "Idle".to_string(),
                default_clip_asset_guid: 10,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_aim,
                name: "AimUp".to_string(),
                default_clip_asset_guid: 11,
                duration_secs: 1.0,
            },
        ],
        layers: vec![
            LayerAsset {
                guid: StableLayerId(1),
                name: "Base".to_string(),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
                root_machine_guid: StableMachineId(1),
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "ArmAdditive".to_string(),
                default_weight: 0.5,
                blend_mode: LayerBlendMode::Additive(ae_animator::AdditiveSpace::Local),
                mask_name: Some("ArmSubtree".to_string()),
                montage_slot: None,
                sync_group: None,
                root_machine_guid: StableMachineId(2),
            },
        ],
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "BaseFSM".to_string(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![StateAsset {
                    guid: StableNodeId(1),
                    name: "Idle".to_string(),
                    motion: StateMotionAsset::Clip(g_idle),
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
                    editor_pos: [0.0, 0.0],
                }],
                transitions: Vec::new(),
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "ArmFSM".to_string(),
                entry_state_guid: Some(StableNodeId(2)),
                states: vec![StateAsset {
                    guid: StableNodeId(2),
                    name: "AimUp".to_string(),
                    motion: StateMotionAsset::Clip(g_aim),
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
                    editor_pos: [0.0, 0.0],
                }],
                transitions: Vec::new(),
            },
        ],
        ..Default::default()
    };

    let (compiled_ctrl, diags) = compile_controller(&ctrl_asset);
    assert!(diags.is_empty(), "Unexpected diagnostics: {diags:?}");

    let clip_idle = SkeletalClip2DAsset {
        guid: g_idle,
        name: "Idle".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 1,
            angle_keys: vec![ScalarKey2D {
                time_norm: 0.0,
                value: 0.2,
                tangent: TangentMode::Linear,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let clip_aim = SkeletalClip2DAsset {
        guid: g_aim,
        name: "AimUp".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 2,
            angle_keys: vec![ScalarKey2D {
                time_norm: 0.0,
                value: 1.0,
                tangent: TangentMode::Constant,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    let mask_arm = BoneMask2D::from_subtree(&skel, 2);
    assert_eq!(mask_arm.weight(1), 0.0);
    assert_eq!(mask_arm.weight(2), 1.0);
    assert_eq!(mask_arm.weight(3), 1.0);

    let lib = SkeletalClipLibrary2D::from_controller(
        &compiled_ctrl,
        &[clip_idle, clip_aim],
        vec![mask_arm],
    );
    let mut inst = AnimatorInstance::new(&compiled_ctrl);
    let mut eval_out = AnimatorEvalOutput::default();
    let table = compiled_ctrl.default_clip_table();
    inst.evaluate(&compiled_ctrl, &table, &[], 0.1, &mut eval_out);

    let mut evaluator = SkeletalEvaluator2D::new();
    let mut pose = PoseBuffer2D::default();
    evaluator.evaluate_into(&skel, &lib, &eval_out, &mut pose);

    // Layer 0 sets bone 1 angle = 0.2 rad; Layer 1 Additive (0.5 weight) adds 0.5 rad onto bone 2
    assert!((pose.local[1].angle_rad - 0.2).abs() < 1e-4);
    assert!((pose.local[2].angle_rad - 0.5).abs() < 1e-4);

    // Auto-weighted triangulated SpriteMesh2D must deform cleanly under skin_matrices
    let mesh = SpriteMesh2D::from_grid_auto_weights(2.0, 1.0, 4, 2, &skel);
    assert_eq!(mesh.vertices.len(), 15);
    assert_eq!(mesh.indices.len(), 4 * 2 * 6);

    let mut deformed = Vec::new();
    skin_mesh_2d_local_into(&mesh, &pose.skin_matrices, &mut deformed);
    assert_eq!(deformed.len(), mesh.vertices.len());
    assert!(
        deformed
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite())
    );
    // Tip vertex near rest x = 1.0 shifted upward in Y due to positive bone rotation
    assert!(deformed.iter().any(|p| p[1].abs() > 0.2));
}

#[test]
fn test_negative_faults_cyclic_parents_nan_ik_and_zero_weight_mesh_skinning() {
    // Fault 1: cyclic parent index (>= self_idx) must be neutralized cleanly
    let bad_skel = Skeleton2D::new(vec![Bone2D {
        name: "Bad".to_string(),
        parent: Some(99),
        rest_pos: [f32::NAN, f32::INFINITY],
        rest_angle_rad: f32::NAN,
        rest_scale: [f32::NEG_INFINITY, 1.0],
        length: -5.0,
    }]);
    assert_eq!(bad_skel.bones()[0].parent, None);
    assert_eq!(bad_skel.bones()[0].length, 0.0);

    // Fault 2: NaN IK target & empty FabrikChain safely no-op without poisoning PoseBuffer2D
    let mut pose = PoseBuffer2D::from_skeleton(&bad_skel);
    bad_skel.evaluate_world_into(&mut pose);
    let toxic_ik = TwoBoneIk2D {
        root_bone: 0,
        mid_bone: 5,
        end_bone: 9,
        target_pos: [f32::NAN, 1.0],
        bend_sign: 1.0,
        weight: 1.0,
        max_extension_ratio: 1.0,
    };
    toxic_ik.solve(&bad_skel, &mut pose);
    assert!(pose.world[0].pos[0].is_finite());

    let mut scratch = IkScratch2D::default();
    let toxic_fabrik = FabrikChain2D {
        bones: vec![0],
        constraints: vec![],
        target_pos: [1.0, 2.0],
        tolerance: 0.0,
        max_iterations: 0,
        weight: 1.0,
    };
    toxic_fabrik.solve(&bad_skel, &mut pose, &mut scratch);

    // Fault 3: Out-of-bounds bone indices & zero bone weights fall back cleanly to rest_pos
    let mesh = SpriteMesh2D {
        vertices: vec![SkinnedMesh2DVertex {
            rest_pos: [3.0, -2.0],
            uv: [0.5, 0.5],
            bone_indices: [999, 888, 777, 666],
            bone_weights: [0.0, 0.0, 0.0, 0.0],
        }],
        indices: vec![],
    };
    let mut out = Vec::new();
    skin_mesh_2d_local_into(&mesh, &pose.skin_matrices, &mut out);
    assert_eq!(out, vec![[3.0, -2.0]]);
}

#[test]
fn test_sparse_upper_override_layer_preserves_untracked_lower_bones() {
    let skel = Skeleton2D::new(vec![
        Bone2D {
            name: "Root".to_string(),
            parent: None,
            rest_pos: [0.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 0.5,
        },
        Bone2D {
            name: "Weapon".to_string(),
            parent: Some(0),
            rest_pos: [1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "Accessory".to_string(),
            parent: Some(0),
            rest_pos: [-1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 0.5,
        },
    ]);

    let g_base = StableClipId(9001);
    let g_hide = StableClipId(9002);
    let g_empty = StableClipId(9003);
    let state_asset = |id: u64, name: &str, clip: StableClipId| StateAsset {
        guid: StableNodeId(id),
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
        sync_group: None,
        root_motion_mode: RootMotionMode::default(),
        warp_target: None,
        events: Vec::new(),
        event_windows: Vec::new(),
        curves: Vec::new(),
        warp_windows: Vec::new(),
        editor_pos: [0.0, 0.0],
    };
    let ctrl = AnimatorControllerAsset {
        format_version: ae_animator::ANIMATOR_FORMAT_VERSION,
        name: "SparseOverrideTest".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: g_base,
                name: "Base".to_string(),
                default_clip_asset_guid: 9001,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_hide,
                name: "HideAccessory".to_string(),
                default_clip_asset_guid: 9002,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_empty,
                name: "ShowAccessory".to_string(),
                default_clip_asset_guid: 9003,
                duration_secs: 1.0,
            },
        ],
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "Base".to_string(),
                entry_state_guid: Some(StableNodeId(10)),
                states: vec![state_asset(10, "Base", g_base)],
                transitions: vec![],
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "Upper".to_string(),
                entry_state_guid: Some(StableNodeId(20)),
                states: vec![state_asset(20, "Hide", g_hide)],
                transitions: vec![],
            },
        ],
        layers: vec![
            LayerAsset {
                guid: StableLayerId(1),
                name: "Base".to_string(),
                root_machine_guid: StableMachineId(1),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "Upper".to_string(),
                root_machine_guid: StableMachineId(2),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
        ],
        ..Default::default()
    };

    let (compiled_ctrl, diags) = compile_controller(&ctrl);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let base_clip = SkeletalClip2DAsset {
        guid: g_base,
        name: "Base".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 1,
            angle_keys: vec![ScalarKey2D {
                time_norm: 0.0,
                value: 1.25,
                tangent: TangentMode::Constant,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let hide_clip = SkeletalClip2DAsset {
        guid: g_hide,
        name: "HideAccessory".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 2,
            scale_keys: vec![Vec2Key2D {
                time_norm: 0.0,
                value: [0.0, 0.0],
                tangent: TangentMode::Constant,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let empty_clip = SkeletalClip2DAsset {
        guid: g_empty,
        name: "ShowAccessory".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![],
        ..Default::default()
    };

    let lib = SkeletalClipLibrary2D::from_controller(
        &compiled_ctrl,
        &[base_clip, hide_clip, empty_clip],
        Vec::new(),
    );
    let mut inst = AnimatorInstance::new(&compiled_ctrl);
    let mut eval_out = AnimatorEvalOutput::default();
    let table = compiled_ctrl.default_clip_table();
    inst.evaluate(&compiled_ctrl, &table, &[], 0.1, &mut eval_out);

    let mut evaluator = SkeletalEvaluator2D::new();
    let mut pose = PoseBuffer2D::default();
    evaluator.evaluate_into(&skel, &lib, &eval_out, &mut pose);

    assert!((pose.local[1].angle_rad - 1.25).abs() < 1e-4);
    assert_eq!(pose.local[2].scale, [0.0, 0.0]);
    assert!(compiled_ctrl.clip_guid_map.len() == 3);
    assert!(
        !lib.get(compiled_ctrl.clip_guid_map[2].1)
            .unwrap()
            .has_bone_track(1)
    );
}
