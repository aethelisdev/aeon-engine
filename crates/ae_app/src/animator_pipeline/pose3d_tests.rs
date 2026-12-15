// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end Phase 6 verification inside `ae_app::animator_pipeline`: Step-3 `rayon` 3D
//! `PoseEvaluator`, `SkinningPalette`, `Inertialization`, `MotionWarpSolver`, and unified
//! `AnimatorSnapshot` + `PoseRuntimeSnapshot` bit-identical capture/restore determinism.

use super::step::AnimatorPipeline;
use ae_animation::{
    AnimationClipAsset, Interpolation, Joint, JointMask, JointTransformTracks, Keyframe,
    MotionBoneFeature, MotionFeatureConfig, MotionQuery, PoseDatabase, PoseGraphAsset, PoseNodeId,
    PoseNodeKind, RootMotionTrack, RotationTrack, Skeleton, TrajectorySamplePoint, VectorTrack,
};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, BlendCurve, ClipSlotAsset,
    ConditionMode, InterruptionSource, LayerAsset, LayerBlendMode, ParameterAsset,
    ParameterDefault, RootMotionMode, StableClipId, StableLayerId, StableMachineId, StableNodeId,
    StableParamId, StateAsset, StateMachineAsset, StateMotionAsset, TransitionAsset,
    TransitionBlendMode, TransitionConditionAsset, TransitionDestination, TransitionOrigin,
    WarpWindowAsset,
};
use ae_ecs::World;
use ae_physics::PhysicsWorld;
use ae_plugin_api::{Animator, AssetGuid, Position, Rotation};
use ae_scripting::{AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand};
use ae_transform::glam::{Mat4, Quat, Vec3};

fn make_3d_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        Joint::new("Root", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "Spine",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "Arm",
            Some(1),
            Mat4::from_translation(Vec3::new(0.25, 0.35, 0.0)),
            Mat4::IDENTITY,
        ),
    ])
}

fn make_3d_clip(guid: u64, duration: f32, forward_z: f32, arm_pitch: f32) -> AnimationClipAsset {
    let mut clip = AnimationClipAsset::new(StableClipId(guid), format!("Clip_{guid}"), duration);
    clip.looping = guid == 1001;
    clip.root_motion.mode = RootMotionMode::extract_all();
    clip.root_motion.root_joint_index = 0;
    clip.root_motion_track = Some(ae_animation::RootMotionTrack {
        translation: VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: duration,
                    value: Vec3::new(0.0, 0.0, forward_z),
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
                    time: duration,
                    value: Quat::IDENTITY,
                },
            ],
            interpolation: Interpolation::Linear,
        },
    });
    clip.joint_tracks.push(JointTransformTracks {
        joint_index: 2,
        joint_name: "Arm".to_owned(),
        translation: None,
        rotation: Some(RotationTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Quat::IDENTITY,
                },
                Keyframe {
                    time: duration,
                    value: Quat::from_rotation_x(arm_pitch),
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        scale: None,
    });
    clip
}

fn build_lunge_inertial_controller(ctrl_guid: u64) -> AnimatorControllerAsset {
    let p_lunge = StableParamId(1);
    let m_guid = StableMachineId(1);
    let s_idle = StableNodeId(10);
    let s_lunge = StableNodeId(20);
    let c_idle = StableClipId(1001);
    let c_lunge = StableClipId(1002);

    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: ctrl_guid,
        name: "WarpedCombat3D".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "Idle".to_owned(),
                default_clip_asset_guid: 1001,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_lunge,
                name: "LungeStrike".to_owned(),
                default_clip_asset_guid: 1002,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![ParameterAsset {
            guid: p_lunge,
            name: "TriggerLunge".to_owned(),
            default_value: ParameterDefault::Trigger,
        }],
        curve_names: vec![],
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "BaseSM".to_owned(),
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
                    root_motion_mode: RootMotionMode::extract_all(),
                    warp_target: None,
                    events: vec![],
                    event_windows: vec![],
                    curves: vec![],
                    warp_windows: vec![],
                    editor_pos: [0.0, 0.0],
                },
                StateAsset {
                    guid: s_lunge,
                    name: "Lunge".to_owned(),
                    motion: StateMotionAsset::Clip(c_lunge),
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
                    warp_target: Some("Enemy".to_owned()),
                    events: vec![],
                    event_windows: vec![],
                    curves: vec![],
                    warp_windows: vec![WarpWindowAsset {
                        target_name: "Enemy".to_owned(),
                        start_norm: 0.0,
                        end_norm: 1.0,
                        warp_translation: true,
                        warp_rotation: false,
                    }],
                    editor_pos: [240.0, 0.0],
                },
            ],
            transitions: vec![TransitionAsset {
                origin: TransitionOrigin::State(s_idle),
                destination: TransitionDestination::State(s_lunge),
                has_exit_time: false,
                exit_time: 0.0,
                duration: 0.3,
                can_transition_to_self: false,
                priority: 1,
                mute: false,
                solo: false,
                interruption_source: InterruptionSource::None,
                ordered_interruption: true,
                blend_mode: TransitionBlendMode::Inertialization,
                blend_curve: BlendCurve::Linear,
                blend_profile: None,
                conditions: vec![TransitionConditionAsset {
                    param_guid: p_lunge,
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
            montage_slot: None,
            sync_group: None,
        }],
    }
}

#[test]
fn pipeline_3d_pose_motion_warp_and_unified_snapshot_restore() {
    let ctrl_guid = AssetGuid::from_raw(0xABCD_1234);
    let ctrl_asset = build_lunge_inertial_controller(ctrl_guid.as_u128() as u64);

    let mut pipeline = AnimatorPipeline::new();
    let diags = pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl_asset);
    assert!(diags.is_empty());
    pipeline
        .assets
        .register_clip_3d(make_3d_clip(1001, 1.0, 0.0, 0.1));
    pipeline
        .assets
        .register_clip_3d(make_3d_clip(1002, 1.0, 2.0, 1.2));

    let mut world = World::new();
    let mut anim = Animator::with_controller(ctrl_guid);
    anim.apply_root_motion = true;
    let entity = world.spawn((
        anim,
        make_3d_skeleton(),
        Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Rotation::default(),
    ));

    let mut physics = PhysicsWorld::new();
    let mut read_cache = AnimatorReadCache::default();
    let dt = 1.0 / 30.0;

    // Bind warp target 3.6m ahead (clip naturally covers 2.0m -> MotionWarpSolver scales it) and
    // trigger inertialized transition on frame 4.
    pipeline.apply_script_commands(
        &mut world,
        &[AnimatorScriptCommand {
            entity,
            action: AnimatorScriptAction::SetWarpTarget {
                target: "Enemy".to_owned(),
                position: [0.0, 0.0, 3.6],
                rotation: None,
            },
        }],
    );

    for f in 0..8 {
        if f == 4 {
            pipeline.apply_script_commands(
                &mut world,
                &[AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetTrigger {
                        param: "TriggerLunge".to_owned(),
                    },
                }],
            );
        }
        pipeline.evaluate_and_merge(&mut world, &mut read_cache, dt);
        pipeline.consume_fixed_root_motion(&mut world, &mut physics, dt);
    }

    assert!(pipeline.skinning_palette_for(entity).is_some());
    let snap = pipeline
        .capture_animator_snapshot(&world, entity)
        .expect("combined AnimatorSnapshot + PoseRuntimeSnapshot");
    assert!(snap.pose_runtime_bytes.is_some());

    // Clone world state at frame 8 into a second independent pipeline and restore unified snapshot.
    let mut world_restored = World::new();
    let mut anim_clone = Animator::with_controller(ctrl_guid);
    anim_clone.apply_root_motion = true;
    let pos_at_cap = world.get_copied::<Position>(entity).unwrap();
    let rot_at_cap = world.get_copied::<Rotation>(entity).unwrap();
    let ent_restored =
        world_restored.spawn((anim_clone, make_3d_skeleton(), pos_at_cap, rot_at_cap));

    let mut pipeline_restored = pipeline.clone();
    pipeline_restored.reset_for_mode_transition();
    pipeline_restored.apply_script_commands(
        &mut world_restored,
        &[AnimatorScriptCommand {
            entity: ent_restored,
            action: AnimatorScriptAction::SetWarpTarget {
                target: "Enemy".to_owned(),
                position: [0.0, 0.0, 3.6],
                rotation: None,
            },
        }],
    );
    assert!(pipeline_restored.restore_animator_snapshot(&mut world_restored, ent_restored, &snap));

    let mut read_restored = AnimatorReadCache::default();
    for _ in 0..28 {
        pipeline.evaluate_and_merge(&mut world, &mut read_cache, dt);
        pipeline.consume_fixed_root_motion(&mut world, &mut physics, dt);

        pipeline_restored.evaluate_and_merge(&mut world_restored, &mut read_restored, dt);
        pipeline_restored.consume_fixed_root_motion(&mut world_restored, &mut physics, dt);
    }

    // Both live and restored branches converge cleanly on warped target 3.6m and match bit-for-bit.
    let pos_live = world.get_copied::<Position>(entity).unwrap();
    let pos_rest = world_restored.get_copied::<Position>(ent_restored).unwrap();
    assert!(
        (pos_live.z - 3.6).abs() < 0.01,
        "warped z={} != 3.6",
        pos_live.z
    );
    assert_eq!(pos_live, pos_rest);
    assert_eq!(
        pipeline.skinning_palette_for(entity).unwrap().matrices,
        pipeline_restored
            .skinning_palette_for(ent_restored)
            .unwrap()
            .matrices
    );
}

#[test]
fn test_animator_pipeline_pose_graph_motion_matching_and_unregistered_fallback() {
    let skel = make_3d_skeleton();
    let walk_clip = AnimationClipAsset {
        guid: StableClipId(701),
        name: "WalkFwd".to_owned(),
        duration_secs: 1.0,
        looping: true,
        root_motion_track: Some(RootMotionTrack {
            translation: VectorTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::ZERO,
                    },
                    Keyframe {
                        time: 1.0,
                        value: Vec3::new(0.0, 0.0, 2.0),
                    },
                ],
                interpolation: Interpolation::Linear,
            },
            rotation: RotationTrack::default(),
        }),
        joint_tracks: vec![JointTransformTracks {
            joint_index: 1,
            joint_name: "Spine".to_owned(),
            translation: None,
            rotation: Some(RotationTrack {
                keyframes: vec![Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_y(0.2),
                }],
                interpolation: Interpolation::Linear,
            }),
            scale: None,
        }],
        ..Default::default()
    };
    let strafe_clip = AnimationClipAsset {
        guid: StableClipId(702),
        name: "StrafeRight".to_owned(),
        duration_secs: 1.0,
        looping: true,
        root_motion_track: Some(RootMotionTrack {
            translation: VectorTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::ZERO,
                    },
                    Keyframe {
                        time: 1.0,
                        value: Vec3::new(2.0, 0.0, 0.0),
                    },
                ],
                interpolation: Interpolation::Linear,
            },
            rotation: RotationTrack::default(),
        }),
        joint_tracks: vec![JointTransformTracks {
            joint_index: 1,
            joint_name: "Spine".to_owned(),
            translation: None,
            rotation: Some(RotationTrack {
                keyframes: vec![Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_y(0.9),
                }],
                interpolation: Interpolation::Linear,
            }),
            scale: None,
        }],
        ..Default::default()
    };
    let arm_clip = AnimationClipAsset {
        guid: StableClipId(703),
        name: "ArmAim".to_owned(),
        duration_secs: 1.0,
        looping: true,
        joint_tracks: vec![JointTransformTracks {
            joint_index: 2,
            joint_name: "Arm".to_owned(),
            translation: None,
            rotation: Some(RotationTrack {
                keyframes: vec![Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_x(0.75),
                }],
                interpolation: Interpolation::Linear,
            }),
            scale: None,
        }],
        ..Default::default()
    };

    let db = PoseDatabase::build(
        &skel,
        &[(701, &walk_clip, 1), (702, &strafe_clip, 1)],
        MotionFeatureConfig::default(),
    );

    let graph_guid = 0x99_1122_3344_u64;
    let ctrl_guid = AssetGuid::from_raw(0x99_AA11);
    let m_guid = StableMachineId(1);
    let s_pg = StableNodeId(1);
    let p_arm_w = StableParamId(1);
    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0x99_AA11,
        name: "PoseGraph3D".to_owned(),
        clip_slots: Vec::new(),
        parameters: vec![ParameterAsset {
            guid: p_arm_w,
            name: "ArmAimWeight".to_owned(),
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
                name: "GraphLocomotion".to_owned(),
                motion: StateMotionAsset::PoseGraph { graph_guid },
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

    let mut pipeline = AnimatorPipeline::new();
    let _ = pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl);
    pipeline.assets.register_clip_3d(walk_clip);
    pipeline.assets.register_clip_3d(strafe_clip);
    pipeline.assets.register_clip_3d(arm_clip);
    let db_idx = pipeline.assets.pose_graph_library_mut().add_database(db);
    let arm_mask = pipeline
        .assets
        .pose_graph_library_mut()
        .add_mask(JointMask::from_subtree(&skel, 2, 1.0));
    let pg_diags = pipeline
        .assets
        .pose_graph_library_mut()
        .register_graph(&PoseGraphAsset {
            guid: graph_guid,
            name: "RootMM".to_owned(),
            nodes: vec![
                PoseNodeKind::MotionMatch {
                    database_index: db_idx,
                    required_tags_mask: 1,
                    excluded_tags_mask: 0,
                    inertial_duration_secs: 0.1,
                },
                PoseNodeKind::SaveCachedPose {
                    input: PoseNodeId(0),
                    slot_index: 0,
                },
                PoseNodeKind::UseCachedPose { slot_index: 0 },
                PoseNodeKind::Clip {
                    clip_guid: 703,
                    speed: 1.0,
                    looping: true,
                },
                PoseNodeKind::LayeredBlendPerBone {
                    base: PoseNodeId(2),
                    overlay: PoseNodeId(3),
                    mask_index: arm_mask,
                    weight_param: Some(0),
                    default_weight: 0.0,
                    blend_mode: LayerBlendMode::Override,
                },
            ],
            output_node: PoseNodeId(4),
        });
    assert!(pg_diags.is_empty());

    let mut world = World::new();
    let mut cache = AnimatorReadCache::new();
    let ent = world.spawn((
        Animator::with_controller(ctrl_guid),
        skel,
        Position::default(),
        Rotation::identity(),
    ));

    // Forward trajectory picks WalkFwd (spine_rot ~ 0.2y) + masked ArmAim (arm_rot ~ 0.75x).
    pipeline.set_motion_query(
        ent,
        MotionQuery {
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
            required_tags_mask: 1,
            excluded_tags_mask: 0,
            active_clip_guid: None,
            active_time_secs: 0.0,
        },
    );
    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
    {
        let pe = pipeline.pose_evaluator_for(ent).expect("pose eval");
        assert!(
            pe.final_pose().joints[1]
                .rotation
                .angle_between(Quat::from_rotation_y(0.2))
                < 1e-3
        );
        assert!(
            pe.final_pose().joints[2]
                .rotation
                .angle_between(Quat::from_rotation_x(0.75))
                < 1e-3
        );
    }

    // Steering trajectory rightward (+X) after cooldown switches smoothly to StrafeRight (0.9y).
    pipeline.set_motion_query(
        ent,
        MotionQuery {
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
            bone_feature_weight_scale: 0.0,
            required_tags_mask: 1,
            ..Default::default()
        },
    );
    for _ in 0..10 {
        pipeline.evaluate_and_merge(&mut world, &mut cache, 0.033);
    }
    let spine_after = pipeline
        .pose_evaluator_for(ent)
        .expect("pose eval")
        .final_pose()
        .joints[1]
        .rotation;
    assert!(
        spine_after.angle_between(Quat::from_rotation_y(0.9)) < 0.05,
        "expected inertial convergence toward StrafeRight (0.9y)"
    );

    // Clearing assets mid-run safely degrades PoseGraph state back to bind pose without panicking.
    pipeline.assets.clear();
    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
}
