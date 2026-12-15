// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic and fault-injection tests for Motion Matching ([`PoseDatabase`]), free
//! [`PoseGraphAsset`] evaluation (`SaveCachedPose`, `UseCachedPose`, `LayeredBlendPerBone`,
//! `LinkedSubGraph`, `Inertialize`), and [`AnimatorControllerAsset`] `PoseGraph` states.

use crate::clip::{Interpolation, Keyframe, RotationTrack, VectorTrack};
use crate::clip_asset::{
    AnimationClipAsset, CLIP_ASSET_FORMAT_VERSION, JointTransformTracks, RootMotionTrack,
};
use crate::motion_matching::{
    MotionBoneFeature, MotionFeatureConfig, MotionQuery, PoseDatabase, TrajectorySamplePoint,
};
use crate::pose::JointMask;
use crate::pose_evaluator::{PoseEvalBindings, PoseEvalInputs, PoseEvaluator};
use crate::pose_graph::{
    CompiledPoseGraph, PoseGraphAsset, PoseGraphDiagnostic, PoseGraphEvaluator, PoseGraphLibrary,
    PoseGraphRuntimeContext, PoseNodeId, PoseNodeKind,
};
use crate::skeleton::{Joint, Skeleton};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, AnimatorEvalOutput,
    AnimatorInstance, LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode,
    StableLayerId, StableMachineId, StableNodeId, StableParamId, StateAsset, StateMachineAsset,
    StateMotionAsset, compile_controller,
};
use glam::{Mat4, Quat, Vec3};

fn make_3joint_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        Joint::new("Root", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "Spine",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0)),
        ),
        Joint::new(
            "Head",
            Some(1),
            Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            Mat4::from_translation(Vec3::new(0.0, -1.5, 0.0)),
        ),
    ])
}

fn make_locomotion_clip(name: &str, dur: f32, vel_xz: Vec3, spine_yaw: f32) -> AnimationClipAsset {
    AnimationClipAsset {
        format_version: CLIP_ASSET_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        name: name.to_owned(),
        duration_secs: dur,
        looping: true,
        sample_rate_hz: 30.0,
        root_motion_track: Some(RootMotionTrack {
            translation: VectorTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::ZERO,
                    },
                    Keyframe {
                        time: dur,
                        value: vel_xz * dur,
                    },
                ],
                interpolation: Interpolation::Linear,
            },
            rotation: RotationTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Quat::IDENTITY,
                    },
                    Keyframe {
                        time: dur,
                        value: Quat::IDENTITY,
                    },
                ],
                interpolation: Interpolation::Linear,
            },
        }),
        joint_tracks: vec![JointTransformTracks {
            joint_index: 1,
            joint_name: "Spine".to_owned(),
            translation: None,
            rotation: Some(RotationTrack {
                keyframes: vec![Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_y(spine_yaw),
                }],
                interpolation: Interpolation::Linear,
            }),
            scale: None,
        }],
        ..Default::default()
    }
}

#[test]
fn test_motion_matching_database_trajectory_and_tag_filtering() {
    let skel = make_3joint_skeleton();
    let clip_fwd = make_locomotion_clip("WalkFwd", 1.0, Vec3::new(0.0, 0.0, 2.0), 0.1);
    let clip_right = make_locomotion_clip("StrafeRight", 1.0, Vec3::new(2.0, 0.0, 0.0), 0.6);
    let clip_crouch = make_locomotion_clip("CrouchFwd", 1.0, Vec3::new(0.0, 0.0, 1.0), 1.0);

    const TAG_STAND: u64 = 1 << 0;
    const TAG_CROUCH: u64 = 1 << 1;

    let cfg = MotionFeatureConfig {
        feature_joints: [Some(0), Some(1), Some(2)],
        horizons_secs: [0.2, 0.4, 0.6],
        sample_stride_secs: 0.1,
        ..Default::default()
    };
    let db = PoseDatabase::build(
        &skel,
        &[
            (101, &clip_fwd, TAG_STAND),
            (202, &clip_right, TAG_STAND),
            (303, &clip_crouch, TAG_CROUCH),
        ],
        cfg,
    );
    assert!(db.entries().len() >= 25);

    let forward_query = MotionQuery {
        desired_trajectory: [
            TrajectorySamplePoint {
                offset_xz: [0.0, 0.4],
                facing_xz: [0.0, 1.0],
            },
            TrajectorySamplePoint {
                offset_xz: [0.0, 0.8],
                facing_xz: [0.0, 1.0],
            },
            TrajectorySamplePoint {
                offset_xz: [0.0, 1.2],
                facing_xz: [0.0, 1.0],
            },
        ],
        current_bones: [MotionBoneFeature::default(); 3],
        bone_feature_weight_scale: 0.0,
        required_tags_mask: TAG_STAND,
        excluded_tags_mask: TAG_CROUCH,
        active_clip_guid: None,
        active_time_secs: 0.0,
    };
    let m1 = db.search(&forward_query).expect("forward match");
    assert_eq!(m1.clip_guid, 101);

    // Steering trajectory rightward (+X) with active Stand cursor jumps smoothly to StrafeRight (202).
    let right_query = MotionQuery {
        desired_trajectory: [
            TrajectorySamplePoint {
                offset_xz: [0.4, 0.0],
                facing_xz: [0.0, 1.0],
            },
            TrajectorySamplePoint {
                offset_xz: [0.8, 0.0],
                facing_xz: [0.0, 1.0],
            },
            TrajectorySamplePoint {
                offset_xz: [1.2, 0.0],
                facing_xz: [0.0, 1.0],
            },
        ],
        active_clip_guid: Some(101),
        active_time_secs: m1.time_secs,
        ..forward_query
    };
    let m2 = db.search(&right_query).expect("strafe match");
    assert_eq!(m2.clip_guid, 202);
    assert!(m2.switched);
    assert!(m2.inertial_duration_secs > 0.0);

    // Excluding all active tags safely returns None without panic.
    let impossible = MotionQuery {
        required_tags_mask: 1 << 60,
        ..forward_query
    };
    assert!(db.search(&impossible).is_none());
}

#[test]
fn test_pose_graph_cached_pose_subgraph_layered_blend_and_animator_pipeline() {
    let skel = make_3joint_skeleton();
    let clip_fwd = make_locomotion_clip("WalkFwd", 1.0, Vec3::new(0.0, 0.0, 2.0), 0.25);
    let mut clip_head_nod = make_locomotion_clip("HeadNod", 1.0, Vec3::ZERO, 0.0);
    clip_head_nod.joint_tracks = vec![JointTransformTracks {
        joint_index: 2,
        joint_name: "Head".to_owned(),
        translation: None,
        rotation: Some(RotationTrack {
            keyframes: vec![Keyframe {
                time: 0.0,
                value: Quat::from_rotation_x(0.8),
            }],
            interpolation: Interpolation::Linear,
        }),
        scale: None,
    }];

    let clips: [(u64, AnimationClipAsset); 2] = [(101, clip_fwd.clone()), (505, clip_head_nod)];
    let db = PoseDatabase::build(
        &skel,
        &[(101, &clip_fwd, 1)],
        MotionFeatureConfig::default(),
    );

    let sub_guid = 0xAA_0001_u64;
    let main_guid = 0xAA_0002_u64;
    let mut lib = PoseGraphLibrary::new();
    let db_idx = lib.add_database(db);
    let head_only_mask = lib.add_mask(JointMask::from_subtree(&skel, 2, 1.0));

    // Sub-graph performs Motion Matching -> output.
    let sub_graph = PoseGraphAsset {
        guid: sub_guid,
        name: "LocomotionMM".to_owned(),
        nodes: vec![PoseNodeKind::MotionMatch {
            database_index: db_idx,
            required_tags_mask: 1,
            excluded_tags_mask: 0,
            inertial_duration_secs: 0.15,
        }],
        output_node: PoseNodeId(0),
    };
    assert!(lib.register_graph(&sub_graph).is_empty());

    // Parent graph evaluates sub-graph ONCE -> SaveCachedPose(0) -> UseCachedPose(0) as both
    // base of LayeredBlendPerBone(head_only_mask) AND BlendTwo partner, verifying fan-out + layering.
    let main_graph = PoseGraphAsset {
        guid: main_guid,
        name: "MainFullBody".to_owned(),
        nodes: vec![
            PoseNodeKind::LinkedSubGraph {
                sub_graph_guid: sub_guid,
            }, // 0
            PoseNodeKind::SaveCachedPose {
                input: PoseNodeId(0),
                slot_index: 0,
            }, // 1
            PoseNodeKind::Clip {
                clip_guid: 505,
                speed: 1.0,
                looping: true,
            }, // 2
            PoseNodeKind::UseCachedPose { slot_index: 0 }, // 3
            PoseNodeKind::LayeredBlendPerBone {
                base: PoseNodeId(3),
                overlay: PoseNodeId(2),
                mask_index: head_only_mask,
                weight_param: Some(0), // ParamId(0) drives head nod overlay weight!
                default_weight: 0.0,
                blend_mode: LayerBlendMode::Override,
            }, // 4
        ],
        output_node: PoseNodeId(4),
    };
    assert!(lib.register_graph(&main_graph).is_empty());

    // Drive via AnimatorControllerAsset PoseGraph state + PoseEvaluator!
    let p_head_w = StableParamId(1);
    let m_guid = StableMachineId(1);
    let s_pg = StableNodeId(1);
    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0xCC01,
        name: "PGController".to_owned(),
        clip_slots: Vec::new(),
        parameters: vec![ParameterAsset {
            guid: p_head_w,
            name: "HeadWeight".to_owned(),
            default_value: ParameterDefault::Float {
                default: 1.0,
                damp_time: 0.0,
            },
        }],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "Root".to_owned(),
            entry_state_guid: Some(s_pg),
            states: vec![StateAsset {
                guid: s_pg,
                name: "MotionMatchPG".to_owned(),
                motion: StateMotionAsset::PoseGraph {
                    graph_guid: main_guid,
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
            name: "Base".to_owned(),
            root_machine_guid: m_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };
    let (compiled, diags) = compile_controller(&ctrl);
    assert!(diags.is_empty());

    let mut anim_inst = AnimatorInstance::new(&compiled);
    let overrides = compiled.default_clip_table();
    let mut eval_out = AnimatorEvalOutput::default();
    let mut pose_eval = PoseEvaluator::new();

    anim_inst.evaluate(&compiled, &overrides, &[], 0.016, &mut eval_out);
    let rm = pose_eval.evaluate_into(&PoseEvalInputs {
        skeleton: &skel,
        morph_count: 0,
        eval_output: &eval_out,
        overrides: &overrides,
        clips: clips.as_slice(),
        bindings: PoseEvalBindings {
            pose_graphs: Some(&lib),
            motion_query: MotionQuery {
                required_tags_mask: 1,
                bone_feature_weight_scale: 0.0,
                ..Default::default()
            },
            ..Default::default()
        },
        entity_pos: Vec3::ZERO,
        entity_rot: Quat::IDENTITY,
        apply_root_motion: true,
        dt: 0.016,
    });

    // Spine rotation comes cleanly from MotionMatch subgraph (~0.25 yaw), Head rotation comes from
    // HeadNod clip (~0.8 pitch) via masked LayeredBlendPerBone, and SkinningPalette is finite!
    let spine_rot = pose_eval.final_pose().joints[1].rotation;
    let head_rot = pose_eval.final_pose().joints[2].rotation;
    assert!(spine_rot.angle_between(Quat::from_rotation_y(0.25)) < 1e-3);
    assert!(head_rot.angle_between(Quat::from_rotation_x(0.8)) < 1e-3);
    assert!(rm.translation.is_finite());
    assert_eq!(pose_eval.skinning_palette().matrices.len(), 3);
}

#[test]
fn test_pose_graph_negative_cycles_missing_cache_and_subgraph_depth_guard() {
    let skel = make_3joint_skeleton();

    // 1. Direct cycle (node 0 <-> node 1) detected by compiler and neutralized.
    let cyclic = PoseGraphAsset {
        guid: 1,
        name: "Cyclic".to_owned(),
        nodes: vec![
            PoseNodeKind::BlendTwo {
                input_a: PoseNodeId(1),
                input_b: PoseNodeId(1),
                alpha_param: None,
                default_alpha: 0.5,
            },
            PoseNodeKind::BlendTwo {
                input_a: PoseNodeId(0),
                input_b: PoseNodeId(0),
                alpha_param: None,
                default_alpha: 0.5,
            },
        ],
        output_node: PoseNodeId(0),
    };
    let compiled_cyc = CompiledPoseGraph::compile(&cyclic);
    assert!(!compiled_cyc.is_valid());
    assert!(
        compiled_cyc
            .diagnostics
            .contains(&PoseGraphDiagnostic::CycleDetected)
    );

    // 2. Cache cycle & missing producer detected cleanly.
    let missing_cache = PoseGraphAsset {
        guid: 2,
        name: "MissingCache".to_owned(),
        nodes: vec![PoseNodeKind::UseCachedPose { slot_index: 3 }],
        output_node: PoseNodeId(0),
    };
    let compiled_mc = CompiledPoseGraph::compile(&missing_cache);
    assert!(matches!(
        compiled_mc.diagnostics.as_slice(),
        [PoseGraphDiagnostic::MissingCacheProducer {
            node_index: 0,
            slot_index: 3
        }]
    ));

    // 3. Cross-graph self-recursion halts cleanly at MAX_SUBGRAPH_DEPTH under NaN dt.
    let mut lib = PoseGraphLibrary::new();
    let self_sub = PoseGraphAsset {
        guid: 99,
        name: "SelfSub".to_owned(),
        nodes: vec![PoseNodeKind::LinkedSubGraph { sub_graph_guid: 99 }],
        output_node: PoseNodeId(0),
    };
    assert!(lib.register_graph(&self_sub).is_empty());

    let mut evaluator = PoseGraphEvaluator::new();
    let mut out_pose = Default::default();
    let empty_clips: [(u64, AnimationClipAsset); 0] = [];
    let rm = evaluator.evaluate_into(
        &lib,
        99,
        &PoseGraphRuntimeContext {
            skeleton: &skel,
            morph_count: 0,
            clips: empty_clips.as_slice(),
            dt: f32::NAN,
            float_params: &[],
            motion_query: MotionQuery::default(),
            apply_root_motion: true,
        },
        &mut out_pose,
    );
    assert_eq!(rm.translation, Vec3::ZERO);
    assert_eq!(out_pose.joints.len(), 3);
}
