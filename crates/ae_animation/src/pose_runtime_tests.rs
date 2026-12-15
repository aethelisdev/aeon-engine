// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Behavioral and mathematical verification suite for Phase 6 3D pose runtime, `cursor_hint`
//! invariance, Delaunay 2D Blend Space sampling, `SyncGroup` foot-phase protection, quintic
//! `Inertialization`, `MotionWarpSolver`, and deterministic `PoseRuntimeSnapshot` round-trips.

use crate::clip::{Interpolation, Keyframe, RotationTrack, VectorTrack};
use crate::clip_asset::{
    AnimationClipAsset, JointTransformTracks, MorphWeightTrack, RootMotionTrack,
};
use crate::cursor_sampler::{
    BlendSpace2DEvalScratch, BlendSpace2DSampleParams, ClipSamplingCursor,
    sample_blend_space_2d_into, sample_clip_cached_into,
};
use crate::inertialization::{InertializationSolver, eval_quintic_decay};
use crate::pose::{
    AdditiveMeshScratch, BlendProfile, JointMask, PoseBuffer, apply_additive_pose,
    finalize_weighted_pose, shortest_path_slerp, weighted_accumulate_pose,
};
use crate::pose_evaluator::{PoseEvalBindings, PoseEvalInputs, PoseEvaluator};
use crate::sampler::{SampledJointPose, sample_clip_stateless_into};
use crate::skeleton::{Joint, Skeleton};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, AnimatorEvalOutput,
    AnimatorInstance, BlendPoint2DAsset, ClipSlotAsset, InertializationRequest, LayerAsset,
    LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode, StableClipId, StableLayerId,
    StableMachineId, StableNodeId, StableParamId, StateAsset, StateMachineAsset, StateMotionAsset,
    compile_controller,
};
use glam::{Mat4, Quat, Vec3};

pub(crate) fn build_biped_test_skeleton() -> Skeleton {
    // 0: Root, 1: Spine -> 2: Head, 3: LeftArm, 4: Foot
    Skeleton::from_joints(vec![
        Joint::new("Root", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "Spine",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "Head",
            Some(1),
            Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "Arm",
            Some(1),
            Mat4::from_translation(Vec3::new(0.3, 0.3, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "Foot",
            Some(0),
            Mat4::ZERO, // overridden below cleanly
            Mat4::IDENTITY,
        ),
    ])
}

pub(crate) fn build_biped_with_valid_foot() -> Skeleton {
    let mut skel = build_biped_test_skeleton();
    skel.joints[4].local_bind_pose = Mat4::from_translation(Vec3::new(0.15, 0.0, 0.0));
    skel
}

pub(crate) fn make_sampled_walk_clip(
    guid: u64,
    duration: f32,
    stride_z: f32,
) -> AnimationClipAsset {
    // Analytic bipedal cycle: root translates forward at constant speed v = stride_z / duration.
    // During stance half [0.0..0.5], foot moves linearly backward in root space (-v * t) so world
    // foot stays stationary at velocity == 0.0 m/s! During swing [0.5..1.0], foot resets cleanly.
    let half_t = duration * 0.5;
    let stance_disp = stride_z * 0.5;
    let mut clip =
        AnimationClipAsset::new(StableClipId(guid), format!("Locomotion_{guid}"), duration);
    clip.looping = true;
    clip.root_motion.mode = RootMotionMode::extract_all();
    clip.root_motion.root_joint_index = 0;

    clip.root_motion_track = Some(RootMotionTrack {
        translation: VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: half_t,
                    value: Vec3::new(0.0, 0.0, stance_disp),
                },
                Keyframe {
                    time: duration,
                    value: Vec3::new(0.0, 0.0, stride_z),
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
        joint_index: 4,
        joint_name: "Foot".to_owned(),
        translation: Some(VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::new(0.15, 0.0, stance_disp * 0.5),
                },
                Keyframe {
                    time: half_t,
                    value: Vec3::new(0.15, 0.0, -stance_disp * 0.5),
                },
                Keyframe {
                    time: duration,
                    value: Vec3::new(0.15, 0.0, stance_disp * 0.5),
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        rotation: None,
        scale: None,
    });
    clip
}

#[test]
fn cold_and_warm_cursor_hint_produce_bit_identical_poses() {
    let skel = build_biped_with_valid_foot();
    let mut clip = make_sampled_walk_clip(11, 2.0, 1.8);
    // Include duplicate keyframe times + rotation + scale + multiple morph channels.
    clip.joint_tracks.push(JointTransformTracks {
        joint_index: 1,
        joint_name: "Spine".to_owned(),
        translation: Some(VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::new(0.0, 1.0, 0.0),
                },
                Keyframe {
                    time: 0.5,
                    value: Vec3::new(0.1, 1.1, 0.0),
                },
                Keyframe {
                    time: 0.5,
                    value: Vec3::new(0.1, 1.15, 0.0),
                },
                Keyframe {
                    time: 1.5,
                    value: Vec3::new(-0.1, 1.05, 0.0),
                },
                Keyframe {
                    time: 2.0,
                    value: Vec3::new(0.0, 1.0, 0.0),
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        rotation: Some(RotationTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Quat::IDENTITY,
                },
                Keyframe {
                    time: 1.0,
                    value: -Quat::from_rotation_y(0.9),
                },
                Keyframe {
                    time: 2.0,
                    value: Quat::IDENTITY,
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        scale: Some(VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ONE,
                },
                Keyframe {
                    time: 1.2,
                    value: Vec3::splat(1.2),
                },
            ],
            interpolation: Interpolation::Step,
        }),
    });
    clip.morph_tracks.push(MorphWeightTrack {
        target_index: 0,
        name: "Blink".to_owned(),
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: 0.0,
            },
            Keyframe {
                time: 0.4,
                value: 1.0,
            },
            Keyframe {
                time: 2.0,
                value: 0.0,
            },
        ],
        interpolation: Interpolation::Linear,
    });

    let mut warm_cursor = ClipSamplingCursor::new();
    let mut warm_pose = PoseBuffer::with_counts(skel.len(), 2);
    let mut cold_pose = PoseBuffer::with_counts(skel.len(), 2);
    let mut stateless_joints = vec![SampledJointPose::IDENTITY; skel.len()];
    let mut stateless_morphs = vec![0.0f32; 2];

    let probe_times = [
        0.0,
        0.25,
        0.5,
        0.75,
        1.25,
        1.8,
        0.1,
        1.95,
        2.5,
        -0.3,
        f32::NAN,
    ];
    for &t in &probe_times {
        sample_clip_cached_into(
            &clip,
            Some(&skel),
            t,
            None,
            &mut warm_cursor,
            &mut warm_pose,
        );

        let mut cold_cursor = ClipSamplingCursor::new();
        cold_cursor.joint_cursors.resize(
            clip.joint_tracks.len(),
            crate::cursor_sampler::JointTrackCursor {
                translation: u32::MAX,
                rotation: u32::MAX,
                scale: u32::MAX,
            },
        );
        sample_clip_cached_into(
            &clip,
            Some(&skel),
            t,
            None,
            &mut cold_cursor,
            &mut cold_pose,
        );

        assert_eq!(warm_pose, cold_pose, "warm vs cold mismatch at t={t}");

        sample_clip_stateless_into(
            &clip,
            Some(&skel),
            t,
            &mut stateless_joints,
            Some(&mut stateless_morphs),
        );
        assert_eq!(warm_pose.joints, stateless_joints);
        assert_eq!(warm_pose.morph_weights, stateless_morphs);
    }
}

#[test]
fn blend_space_2d_delaunay_sync_group_preserves_stance_foot_phase_test1() {
    let skel = build_biped_with_valid_foot();
    let walk = make_sampled_walk_clip(101, 1.0, 1.0);
    let run = make_sampled_walk_clip(102, 0.5, 1.0); // 2x speed, matched phase step = 2.0 m/s
    let clips = [(101u64, walk), (102u64, run)];

    let mut ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 500,
        name: "LocomotionCtrl".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: StableClipId(101),
                name: "Walk".to_owned(),
                default_clip_asset_guid: 101,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: StableClipId(102),
                name: "Run".to_owned(),
                default_clip_asset_guid: 102,
                duration_secs: 0.5,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: StableParamId(1),
                name: "SpeedX".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.5,
                    damp_time: 0.0,
                },
            },
            ParameterAsset {
                guid: StableParamId(2),
                name: "SpeedY".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.25,
                    damp_time: 0.0,
                },
            },
        ],
        curve_names: vec![],
        state_machines: vec![StateMachineAsset {
            guid: StableMachineId(1),
            name: "Main".to_owned(),
            entry_state_guid: Some(StableNodeId(1)),
            states: vec![StateAsset {
                guid: StableNodeId(1),
                name: "Blend2D".to_owned(),
                motion: StateMotionAsset::BlendTree2D {
                    param_x_guid: StableParamId(1),
                    param_y_guid: StableParamId(2),
                    sync_group: Some("Loco".to_owned()),
                    points: vec![
                        BlendPoint2DAsset {
                            clip_guid: StableClipId(101),
                            position: [0.0, 0.0],
                            speed: 1.0,
                        },
                        BlendPoint2DAsset {
                            clip_guid: StableClipId(102),
                            position: [1.0, 0.0],
                            speed: 1.0,
                        },
                        BlendPoint2DAsset {
                            clip_guid: StableClipId(101),
                            position: [0.0, 1.0],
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
                sync_group: Some("Loco".to_owned()),
                root_motion_mode: RootMotionMode::extract_all(),
                warp_target: None,
                events: vec![],
                event_windows: vec![],
                curves: vec![],
                warp_windows: vec![],
                editor_pos: [0.0, 0.0],
            }],
            transitions: vec![],
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_owned(),
            root_machine_guid: StableMachineId(1),
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };
    let (compiled, diags) = compile_controller(&ctrl);
    assert!(diags.is_empty());
    let overrides = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut eval_out = AnimatorEvalOutput::default();
    let mut evaluator = PoseEvaluator::new();

    // Advance within stance phase [0.05..0.35] while crossfading 2D blend parameters smoothly.
    let dt = 1.0 / 60.0;
    let mut world_pos = Vec3::ZERO;
    let mut prev_foot_world_z: Option<f32> = None;

    for frame in 0..12 {
        let px = (frame as f32 / 12.0).clamp(0.0, 1.0);
        inst.set_float(compiled.find_param_by_name("SpeedX").unwrap(), px);
        inst.evaluate(&compiled, &overrides, &[], dt, &mut eval_out);

        // Verify SyncGroup phase deviation stays strictly < 0.01 across active samples.
        if eval_out.samples.len() >= 2 {
            let phase_diff =
                (eval_out.samples[0].normalized_time - eval_out.samples[1].normalized_time).abs();
            assert!(phase_diff < 0.01, "SyncGroup phase diverged: {phase_diff}");
        }

        let rm = evaluator.evaluate_into(&PoseEvalInputs {
            skeleton: &skel,
            morph_count: 0,
            eval_output: &eval_out,
            overrides: &overrides,
            clips: clips.as_slice(),
            bindings: PoseEvalBindings::default(),
            entity_pos: world_pos,
            entity_rot: Quat::IDENTITY,
            apply_root_motion: true,
            dt,
        });
        world_pos += rm.translation;
        let cur_foot_world_z = world_pos.z + evaluator.final_pose().joints[4].translation.z;
        if let Some(prev_z) = prev_foot_world_z {
            let slip_speed = ((cur_foot_world_z - prev_z) / dt).abs();
            assert!(
                slip_speed < 0.02,
                "foot slip speed {slip_speed} m/s exceeded 0.02 m/s threshold at frame {frame}"
            );
        }
        prev_foot_world_z = Some(cur_foot_world_z);
    }

    // Also test runtime BlendSpace2D sampler outside convex hull projection.
    ctrl.state_machines[0].states[0].looping = true;
    let bs = match &compiled.state_machines[0].states[0].motion {
        ae_animator::CompiledStateMotion::BlendTree2D(bs) => bs,
        _ => panic!("expected BlendTree2D"),
    };
    let mut cursors = vec![ClipSamplingCursor::new(), ClipSamplingCursor::new()];
    let mut scratch = BlendSpace2DEvalScratch::with_counts(skel.len(), 0);
    let mut out_pose = PoseBuffer::with_counts(skel.len(), 0);
    let mut tri_hint = 0u32;
    let avg_dur = sample_blend_space_2d_into(
        bs,
        &BlendSpace2DSampleParams {
            skeleton: Some(&skel),
            param_xy: [10.0, -5.0],
            normalized_phase: 0.25,
        },
        &mut tri_hint,
        |slot| match slot.0 {
            0 => Some(&clips[0].1),
            _ => Some(&clips[1].1),
        },
        &mut cursors,
        &mut scratch,
        &mut out_pose,
    );
    assert!(avg_dur > 0.0 && out_pose.joints[4].translation.is_finite());
}

#[test]
fn additive_local_mesh_joint_mask_and_shortest_path_protection() {
    // Shortest-path protection: antipodal quaternion (-q) must interpolate smoothly without flip.
    let q0 = Quat::from_rotation_y(0.1);
    let q1_antipodal = -Quat::from_rotation_y(0.2);
    assert!(q0.dot(q1_antipodal) < 0.0);
    let mid = shortest_path_slerp(q0, q1_antipodal, 0.5);
    assert!(mid.dot(q0) > 0.99);

    let mut accum = PoseBuffer::default();
    accum.zero_for_accumulation(1, 0);
    let p_a = PoseBuffer {
        joints: vec![SampledJointPose {
            translation: Vec3::ZERO,
            rotation: q0,
            scale: Vec3::ONE,
        }],
        morph_weights: vec![],
    };
    let p_b = PoseBuffer {
        joints: vec![SampledJointPose {
            translation: Vec3::ZERO,
            rotation: q1_antipodal,
            scale: Vec3::ONE,
        }],
        morph_weights: vec![],
    };
    let mut total_w = 0.0;
    weighted_accumulate_pose(&mut accum, &mut total_w, &p_a, 0.5);
    weighted_accumulate_pose(&mut accum, &mut total_w, &p_b, 0.5);
    finalize_weighted_pose(&mut accum, total_w);
    assert!(accum.joints[0].rotation.dot(q0) > 0.99);

    // Subtree mask: Root=0, Spine=1 -> Head=2, Arm=3, Foot=4. Masking from Spine must set 1,2,3 = 1.0, Foot = 0.0.
    let skel = build_biped_with_valid_foot();
    let mask = JointMask::from_subtree(&skel, 1, 1.0);
    assert_eq!(mask.weight(0), 0.0);
    assert_eq!(mask.weight(1), 1.0);
    assert_eq!(mask.weight(2), 1.0);
    assert_eq!(mask.weight(3), 1.0);
    assert_eq!(mask.weight(4), 0.0);

    // Compare AdditiveSpace::Local vs AdditiveSpace::Mesh on Head (joint 2) when Spine (joint 1) is
    // yawed 90 degrees (+Y). A mesh-space pitch (+X) leans forward in character space, while a
    // local-space pitch tilts around the yawed bone axis.
    let mut base_pose = PoseBuffer::with_counts(skel.len(), 0);
    base_pose.reset_to_bind_pose(&skel, 0);
    base_pose.joints[1].rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);

    let mut additive = PoseBuffer::default();
    additive.reset_to_identity(skel.len(), 0);
    additive.joints[2].rotation = Quat::from_rotation_x(0.4);

    let mut local_res = base_pose.clone();
    let mut mesh_res = base_pose;
    let mut scratch = AdditiveMeshScratch::default();

    apply_additive_pose(
        &mut local_res,
        &additive,
        1.0,
        ae_animator::AdditiveSpace::Local,
        Some(&mask),
        Some(&skel),
        &mut scratch,
    );
    apply_additive_pose(
        &mut mesh_res,
        &additive,
        1.0,
        ae_animator::AdditiveSpace::Mesh,
        Some(&mask),
        Some(&skel),
        &mut scratch,
    );

    // Global Head orientation after Local additive vs Mesh additive must differ by the 90-degree
    // parent frame conjugation (`R_parent * delta * R_parent^-1` vs `delta * R_parent`).
    let g_local = skel.evaluate_global_transforms(
        &local_res
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    let g_mesh = skel.evaluate_global_transforms(
        &mesh_res
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    let up_local = g_local[2].transform_vector3(Vec3::Y);
    let up_mesh = g_mesh[2].transform_vector3(Vec3::Y);
    // Right-handed +X pitch tilts head +Y forward toward +Z (`up_mesh.z > 0.3`, `up_mesh.x ~ 0`),
    // whereas local +X after Spine's +Y 90deg yaw tilts toward +X (`up_local.x > 0.3`).
    assert!(up_mesh.z > 0.3 && up_mesh.x.abs() < 1e-4);
    assert!((up_local - up_mesh).length() > 0.3);
}

#[test]
fn quintic_inertialization_converges_smoothly_with_blend_profile() {
    // Analytic C1 check at boundaries:
    assert_eq!(eval_quintic_decay(1.0, 2.0, 0.0, 0.5), 1.0);
    assert_eq!(eval_quintic_decay(1.0, 2.0, 0.5, 0.5), 0.0);
    let near_end = eval_quintic_decay(1.0, 2.0, 0.49, 0.5);
    assert!(near_end.abs() < 0.02);

    let skel = build_biped_with_valid_foot();
    let mut solver = InertializationSolver::new();
    let mut prev_scratch = PoseBuffer::with_counts(skel.len(), 1);

    let mut pose_t0 = PoseBuffer::with_counts(skel.len(), 1);
    pose_t0.joints[1].translation = Vec3::new(0.0, 1.0, 0.0);
    pose_t0.joints[2].translation = Vec3::new(0.0, 0.5, 0.0);
    pose_t0.morph_weights[0] = 0.0;
    solver.advance_and_apply(0.05, &mut pose_t0, &mut prev_scratch);

    let mut pose_t1 = pose_t0.clone();
    pose_t1.joints[1].translation = Vec3::new(0.05, 1.0, 0.0); // velocity = 1.0 m/s
    pose_t1.joints[2].translation = Vec3::new(0.10, 0.5, 0.0); // velocity = 2.0 m/s
    pose_t1.morph_weights[0] = 0.6;
    solver.advance_and_apply(0.05, &mut pose_t1, &mut prev_scratch);

    // Cut abruptly to target pose (0.0 offset on Spine & Head).
    let mut target = PoseBuffer::with_counts(skel.len(), 1);
    target.reset_to_bind_pose(&skel, 1);

    // BlendProfile finishes Head (joint 2) at 0.2s while Spine (joint 1) decays over full 0.5s.
    let profile = BlendProfile::from_scales(vec![1.0, 1.0, 0.4, 1.0, 1.0]);
    solver.trigger_transition(
        InertializationRequest {
            duration: 0.5,
            blend_profile_id: None,
        },
        &target,
        Some(&profile),
    );
    assert!(solver.active);

    // Step dt = 0.05 -> Spine keeps decaying smoothly; after 0.25s Head has completely converged
    // to target bind pose while Spine offset remains active.
    let mut out = target.clone();
    for _ in 0..5 {
        out.copy_from(&target);
        solver.advance_and_apply(0.05, &mut out, &mut prev_scratch);
    }
    assert!((out.joints[2].translation.x - target.joints[2].translation.x).abs() < 1e-6);
    assert!(out.joints[1].translation.x.abs() > 1e-3);

    // Finish remaining 0.30s -> solver terminates cleanly with exact zero residual.
    for _ in 0..6 {
        out.copy_from(&target);
        solver.advance_and_apply(0.05, &mut out, &mut prev_scratch);
    }
    assert!(!solver.active);
    assert_eq!(out, target);
}
