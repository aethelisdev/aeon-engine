// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Phase 6 verification suite covering FPS-independent root motion (`60` vs `240 FPS`),
//! `MotionWarpSolver` convergence, end-to-end `AnimatorSnapshot + PoseRuntimeSnapshot` determinism,
//! and malformed/corrupt payload rejection.

use crate::clip::{Interpolation, Keyframe, RotationTrack, VectorTrack};
use crate::clip_asset::{
    AdditiveReference, AnimationClipAsset, JointTransformTracks, MorphWeightTrack,
};
use crate::inertialization::{
    POSE_RUNTIME_SNAPSHOT_VERSION, PoseRuntimeSnapshot, PoseSnapshotError,
};
use crate::motion_warp::{
    MotionWarpSolver, MotionWarpTarget, RootMotionDelta, extract_root_motion_interval,
};
use crate::pose::{JointMask, MirrorJointMap};
use crate::pose_evaluator::{PoseEvalBindings, PoseEvalInputs, PoseEvaluator, WarpTargetLookup};
use crate::pose_runtime_tests::{build_biped_with_valid_foot, make_sampled_walk_clip};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, ActiveWarpWindow, AdditiveSpace, AnimationCodecId,
    AnimatorControllerAsset, AnimatorEvalOutput, AnimatorInstance, BlendCurve, ClipSlotAsset,
    CompiledClipOverrideTable, CompiledMontage, ConditionMode, DirectBlendEntryAsset,
    InterruptionSource, LayerAsset, LayerBlendMode, MontageAsset, MontagePlayRequest,
    MontageSectionAsset, ParameterAsset, ParameterDefault, RootMotionMode, SlotOverlapPolicy,
    StableClipId, StableLayerId, StableMachineId, StableMontageId, StableNodeId, StableParamId,
    StateAsset, StateMachineAsset, StateMotionAsset, TransitionAsset, TransitionBlendMode,
    TransitionConditionAsset, TransitionDestination, TransitionOrigin, WarpTargetId,
    capture_snapshot, compile_controller, restore_snapshot,
};
use glam::{Quat, Vec3};

#[test]
fn fps_independent_root_motion_and_motion_warp_solver_test2() {
    let skel = build_biped_with_valid_foot();
    let lunge = make_sampled_walk_clip(301, 1.0, 2.5);

    let simulate_at_fps = |fps: u32| -> Vec3 {
        let rm = lunge.root_motion_track.as_ref().unwrap();
        let steps = fps;
        let mut total = Vec3::ZERO;
        for i in 0..steps {
            let p0 = i as f32 / steps as f32;
            let p1 = (i + 1) as f32 / steps as f32;
            let delta = extract_root_motion_interval(
                rm,
                lunge.duration_secs,
                false,
                p0,
                p1,
                RootMotionMode::extract_all(),
                false,
            );
            total += delta.translation;
        }
        total
    };

    let disp_60 = simulate_at_fps(60);
    let disp_240 = simulate_at_fps(240);
    let diff = (disp_60 - disp_240).length();
    assert!(
        diff < 0.001,
        "60 FPS ({disp_60:?}) vs 240 FPS ({disp_240:?}) root motion delta diff={diff}m >= 1mm"
    );

    // Loop wrap delta check: 0.9 -> 0.1 over 2.5m stride == 0.2 * 2.5m = 0.5m.
    let rm_track = lunge.root_motion_track.as_ref().unwrap();
    let wrap_delta = extract_root_motion_interval(
        rm_track,
        1.0,
        true,
        0.9,
        0.1,
        RootMotionMode::extract_all(),
        false,
    );
    assert!((wrap_delta.translation.z - 0.5).abs() < 1e-4);

    // Mirror flag check on lateral X displacement.
    let mut lateral_track = rm_track.clone();
    lateral_track
        .translation
        .keyframes
        .iter_mut()
        .for_each(|k| k.value.x = k.value.z);
    let unmirrored = extract_root_motion_interval(
        &lateral_track,
        1.0,
        false,
        0.0,
        0.5,
        RootMotionMode::extract_all(),
        false,
    );
    let mirrored = extract_root_motion_interval(
        &lateral_track,
        1.0,
        false,
        0.0,
        0.5,
        RootMotionMode::extract_all(),
        true,
    );
    assert!((unmirrored.translation.x + mirrored.translation.x).abs() < 1e-5);

    // MotionWarpSolver: authored lunge moves 2.5m in [0..1], warp window [0.0..1.0] steers to
    // target at (1.5, 0.0, 4.0) rotated 90 degrees. Verify final position & orientation convergence!
    let target = MotionWarpTarget {
        position: Vec3::new(1.5, 0.0, 4.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        has_rotation: true,
    };
    let mut pos = Vec3::ZERO;
    let mut rot = Quat::IDENTITY;
    for step in 0..30 {
        let p0 = step as f32 / 30.0;
        let p1 = (step + 1) as f32 / 30.0;
        let local_d = extract_root_motion_interval(
            rm_track,
            1.0,
            false,
            p0,
            p1,
            RootMotionMode::extract_all(),
            false,
        );
        let world_d = RootMotionDelta {
            translation: rot * local_d.translation,
            rotation: local_d.rotation,
        };
        let warped = MotionWarpSolver::solve_step(
            pos,
            rot,
            world_d,
            ActiveWarpWindow {
                target_id: WarpTargetId(0),
                start_norm: 0.0,
                end_norm: 1.0,
                cur_norm: p1,
                warp_translation: true,
                warp_rotation: true,
            },
            target,
            Some(p0),
            Some((rm_track, 1.0)),
        );
        pos += warped.translation;
        rot = (warped.rotation * rot).normalize();
    }
    assert!(
        (pos - target.position).length() < 0.002,
        "warped landing pos {pos:?} missed target {:?}",
        target.position
    );
    let fwd_err = ((rot * Vec3::Z) - (target.rotation * Vec3::Z)).length();
    assert!(fwd_err < 0.02, "warped rotation error {fwd_err}");
    assert_eq!(skel.len(), 5);
}

struct SliceWarpLookup(Option<(WarpTargetId, MotionWarpTarget)>);

impl WarpTargetLookup for SliceWarpLookup {
    fn resolve_warp_target(&self, target_id: WarpTargetId) -> Option<MotionWarpTarget> {
        self.0
            .filter(|(id, _)| *id == target_id)
            .map(|(_, tgt)| tgt)
    }
}

#[test]
fn animator_plus_pose_runtime_snapshot_determinism_and_fault_rejection_test6() {
    let skel = build_biped_with_valid_foot();
    let walk = make_sampled_walk_clip(401, 1.0, 1.2);
    let mut attack = make_sampled_walk_clip(402, 0.8, 2.0);
    attack.joint_tracks.push(JointTransformTracks {
        joint_index: 3,
        joint_name: "Arm".to_owned(),
        translation: Some(VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::new(0.3, 0.5, 0.4),
                },
                Keyframe {
                    time: 0.8,
                    value: Vec3::new(0.3, 0.1, 0.9),
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        rotation: Some(RotationTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_x(-1.1),
                },
                Keyframe {
                    time: 0.8,
                    value: Quat::from_rotation_x(0.7),
                },
            ],
            interpolation: Interpolation::Linear,
        }),
        scale: None,
    });
    let montage_clip = make_sampled_walk_clip(403, 0.6, 0.5);
    let clips = [(401u64, walk), (402u64, attack), (403u64, montage_clip)];

    let p_trigger = StableParamId(10);
    let p_speed = StableParamId(11);
    let m_guid = StableMachineId(1);
    let s_walk = StableNodeId(1);
    let s_attack = StableNodeId(2);
    let c_walk = StableClipId(401);
    let c_attack = StableClipId(402);
    let c_combo = StableClipId(403);

    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 9001,
        name: "CombatSnapshotCtrl".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_walk,
                name: "Walk".to_owned(),
                default_clip_asset_guid: 401,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_attack,
                name: "Attack".to_owned(),
                default_clip_asset_guid: 402,
                duration_secs: 0.8,
            },
            ClipSlotAsset {
                guid: c_combo,
                name: "ComboOverlay".to_owned(),
                default_clip_asset_guid: 403,
                duration_secs: 0.6,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: p_trigger,
                name: "Strike".to_owned(),
                default_value: ParameterDefault::Trigger,
            },
            ParameterAsset {
                guid: p_speed,
                name: "MoveSpeed".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.25,
                },
            },
        ],
        curve_names: vec![],
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "BaseSM".to_owned(),
            entry_state_guid: Some(s_walk),
            states: vec![
                StateAsset {
                    guid: s_walk,
                    name: "Walk".to_owned(),
                    motion: StateMotionAsset::Clip(c_walk),
                    speed: 1.0,
                    speed_param_guid: None,
                    motion_time_param_guid: None,
                    cycle_offset: 0.0,
                    cycle_offset_param_guid: None,
                    mirror: false,
                    mirror_param_guid: None,
                    looping: true,
                    sync_group: Some("WalkSync".to_owned()),
                    root_motion_mode: RootMotionMode::extract_all(),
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
                    root_motion_mode: RootMotionMode::extract_all(),
                    warp_target: None,
                    events: vec![],
                    event_windows: vec![],
                    curves: vec![],
                    warp_windows: vec![],
                    editor_pos: [200.0, 0.0],
                },
            ],
            transitions: vec![TransitionAsset {
                origin: TransitionOrigin::State(s_walk),
                destination: TransitionDestination::State(s_attack),
                has_exit_time: false,
                exit_time: 0.0,
                duration: 0.35,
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
                    param_guid: p_trigger,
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
            montage_slot: Some("UpperSlot".to_owned()),
            sync_group: None,
        }],
    };
    let (compiled, _) = compile_controller(&ctrl);
    let overrides: CompiledClipOverrideTable = compiled.default_clip_table();
    let montage_asset = MontageAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: StableMontageId(77),
        name: "UpperCombo".to_owned(),
        clip_slot_guid: c_combo,
        duration_secs: 0.6,
        slot_name: "UpperSlot".to_owned(),
        slot_group: Some("Action".to_owned()),
        blend_in_duration: 0.05,
        blend_in_curve: BlendCurve::Linear,
        blend_out_duration: 0.05,
        blend_out_curve: BlendCurve::Linear,
        overlap_policy: SlotOverlapPolicy::Queue,
        root_motion_mode: RootMotionMode {
            bake_rotation_y: true,
            bake_position_xz: true,
            bake_position_y: true,
        },
        sections: vec![MontageSectionAsset {
            name: "Start".to_owned(),
            start_norm: 0.0,
            end_norm: 1.0,
            next_section: None,
        }],
        events: vec![],
        event_windows: vec![],
        curves: vec![],
        warp_windows: vec![],
    };
    let (compiled_montage, _) = CompiledMontage::compile(&montage_asset, &compiled);
    let montages = [compiled_montage];

    let mut live_inst = AnimatorInstance::new(&compiled);
    let mut live_eval = AnimatorEvalOutput::default();
    let mut live_pose = PoseEvaluator::new();
    let mirror_map = MirrorJointMap::identity(skel.len());
    let warp_lookup = SliceWarpLookup(None);
    let dt = 1.0 / 60.0;

    // Warm up damped floats, trigger inertialized transition, and queue montage mid-playback.
    live_inst.set_float(compiled.find_param_by_name("MoveSpeed").unwrap(), 1.0);
    for f in 0..8 {
        if f == 4 {
            live_inst.set_trigger(compiled.find_param_by_name("Strike").unwrap());
            live_inst.play_montage(
                MontagePlayRequest {
                    montage_id: ae_animator::MontageId(0),
                    start_section: None,
                    play_rate: 1.0,
                },
                &montages,
            );
        }
        live_inst.evaluate(&compiled, &overrides, &montages, dt, &mut live_eval);
        let _ = live_pose.evaluate_into(&PoseEvalInputs {
            skeleton: &skel,
            morph_count: 1,
            eval_output: &live_eval,
            overrides: &overrides,
            clips: clips.as_slice(),
            bindings: PoseEvalBindings {
                mirror_map: Some(&mirror_map),
                warp_targets: Some(&warp_lookup),
                ..PoseEvalBindings::default()
            },
            entity_pos: Vec3::ZERO,
            entity_rot: Quat::IDENTITY,
            apply_root_motion: true,
            dt,
        });
    }

    // Capture BOTH AnimatorSnapshot + PoseRuntimeSnapshot cleanly.
    let anim_snap = capture_snapshot(&live_inst);
    let pose_snap_bytes = live_pose
        .capture_snapshot()
        .to_bytes()
        .expect("encode snap");

    // Continue advancing live branch for 10 frames.
    for _ in 0..10 {
        live_inst.evaluate(&compiled, &overrides, &montages, dt, &mut live_eval);
        let _ = live_pose.evaluate_into(&PoseEvalInputs {
            skeleton: &skel,
            morph_count: 1,
            eval_output: &live_eval,
            overrides: &overrides,
            clips: clips.as_slice(),
            bindings: PoseEvalBindings::default(),
            entity_pos: Vec3::ZERO,
            entity_rot: Quat::IDENTITY,
            apply_root_motion: true,
            dt,
        });
    }

    // Restore into cold instances (note restore resets cursor_hint caches to 0) and advance 10 frames.
    let mut rest_inst = AnimatorInstance::new(&compiled);
    assert!(restore_snapshot(&mut rest_inst, &anim_snap));
    let decoded_pose_snap = PoseRuntimeSnapshot::from_bytes(&pose_snap_bytes).expect("decode snap");
    let mut rest_pose = PoseEvaluator::new();
    assert!(rest_pose.restore_snapshot(&decoded_pose_snap));

    let mut rest_eval = AnimatorEvalOutput::default();
    for _ in 0..10 {
        rest_inst.evaluate(&compiled, &overrides, &montages, dt, &mut rest_eval);
        let _ = rest_pose.evaluate_into(&PoseEvalInputs {
            skeleton: &skel,
            morph_count: 1,
            eval_output: &rest_eval,
            overrides: &overrides,
            clips: clips.as_slice(),
            bindings: PoseEvalBindings::default(),
            entity_pos: Vec3::ZERO,
            entity_rot: Quat::IDENTITY,
            apply_root_motion: true,
            dt,
        });
    }

    // Bit-identical outputs despite cold cursor_hints on the restored evaluator!
    assert_eq!(rest_eval, live_eval);
    assert_eq!(rest_pose.final_pose(), live_pose.final_pose());
    assert_eq!(rest_pose.last_root_delta(), live_pose.last_root_delta());
    assert_eq!(
        rest_pose.skinning_palette().matrices,
        live_pose.skinning_palette().matrices
    );

    // Negative / corruption fault-injection coverage (Rule 6.6):
    assert_eq!(
        PoseRuntimeSnapshot::from_bytes(&[1, 2, 3]),
        Err(PoseSnapshotError::TruncatedHeader)
    );
    let mut bad_magic = pose_snap_bytes.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        PoseRuntimeSnapshot::from_bytes(&bad_magic),
        Err(PoseSnapshotError::InvalidMagic)
    );
    let mut bad_ver = pose_snap_bytes.clone();
    bad_ver[4..8].copy_from_slice(&(POSE_RUNTIME_SNAPSHOT_VERSION + 99).to_le_bytes());
    assert!(matches!(
        PoseRuntimeSnapshot::from_bytes(&bad_ver),
        Err(PoseSnapshotError::UnsupportedVersion { .. })
    ));
    let mut bad_crc = pose_snap_bytes;
    let last_idx = bad_crc.len() - 1;
    bad_crc[last_idx] ^= 0x55;
    assert!(matches!(
        PoseRuntimeSnapshot::from_bytes(&bad_crc),
        Err(PoseSnapshotError::ChecksumMismatch { .. })
    ));

    // Malformed runtime dt / NaN values must not panic or pollute PoseBuffer with NaNs.
    let nan_rm = rest_pose.evaluate_into(&PoseEvalInputs {
        skeleton: &skel,
        morph_count: 1,
        eval_output: &rest_eval,
        overrides: &overrides,
        clips: clips.as_slice(),
        bindings: PoseEvalBindings::default(),
        entity_pos: Vec3::splat(f32::NAN),
        entity_rot: Quat::IDENTITY,
        apply_root_motion: true,
        dt: f32::NAN,
    });
    assert!(nan_rm.translation.is_finite());
    assert!(
        rest_pose
            .final_pose()
            .joints
            .iter()
            .all(|j| j.translation.is_finite() && j.rotation.is_finite() && j.scale.is_finite())
    );
}

#[test]
fn blend_tree_direct_and_additive_mesh_layer_mask() {
    let skel = build_biped_with_valid_foot();

    let mut smile_clip = AnimationClipAsset::new(StableClipId(601), "Smile", 1.0);
    smile_clip.morph_tracks.push(MorphWeightTrack {
        target_index: 0,
        name: "Smile".to_owned(),
        keyframes: vec![Keyframe {
            time: 0.0,
            value: 1.0,
        }],
        interpolation: Interpolation::Step,
    });
    let mut brow_clip = AnimationClipAsset::new(StableClipId(602), "Brow", 1.0);
    brow_clip.morph_tracks.push(MorphWeightTrack {
        target_index: 1,
        name: "Brow".to_owned(),
        keyframes: vec![Keyframe {
            time: 0.0,
            value: 1.0,
        }],
        interpolation: Interpolation::Step,
    });
    let mut lean_add = AnimationClipAsset::new(StableClipId(603), "MeshLean", 1.0);
    lean_add.additive_reference = AdditiveReference::BindPose;
    lean_add.joint_tracks.push(JointTransformTracks {
        joint_index: 2,
        joint_name: "Head".to_owned(),
        translation: None,
        rotation: Some(RotationTrack {
            keyframes: vec![Keyframe {
                time: 0.0,
                value: Quat::from_rotation_x(0.5),
            }],
            interpolation: Interpolation::Step,
        }),
        scale: None,
    });
    lean_add.joint_tracks.push(JointTransformTracks {
        joint_index: 4,
        joint_name: "Foot".to_owned(),
        translation: Some(VectorTrack {
            keyframes: vec![Keyframe {
                time: 0.0,
                value: Vec3::new(0.0, 2.0, 0.0),
            }],
            interpolation: Interpolation::Step,
        }),
        rotation: None,
        scale: None,
    });

    let clips = [
        (601u64, smile_clip),
        (602u64, brow_clip),
        (603u64, lean_add),
    ];
    let p_a = StableParamId(1);
    let p_b = StableParamId(2);
    let c_smile = StableClipId(601);
    let c_brow = StableClipId(602);
    let c_lean = StableClipId(603);
    let m_base = StableMachineId(1);
    let m_add = StableMachineId(2);

    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 7777,
        name: "DirectPlusAdditiveMesh".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_smile,
                name: "Smile".to_owned(),
                default_clip_asset_guid: 601,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_brow,
                name: "Brow".to_owned(),
                default_clip_asset_guid: 602,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_lean,
                name: "Lean".to_owned(),
                default_clip_asset_guid: 603,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: p_a,
                name: "WeightSmile".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.75,
                    damp_time: 0.0,
                },
            },
            ParameterAsset {
                guid: p_b,
                name: "WeightBrow".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.25,
                    damp_time: 0.0,
                },
            },
        ],
        curve_names: vec![],
        state_machines: vec![
            StateMachineAsset {
                guid: m_base,
                name: "DirectSM".to_owned(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![StateAsset {
                    guid: StableNodeId(1),
                    name: "FaceDirect".to_owned(),
                    motion: StateMotionAsset::BlendTreeDirect {
                        entries: vec![
                            DirectBlendEntryAsset {
                                clip_guid: c_smile,
                                weight_param_guid: p_a,
                            },
                            DirectBlendEntryAsset {
                                clip_guid: c_brow,
                                weight_param_guid: p_b,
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
                    sync_group: None,
                    root_motion_mode: RootMotionMode::default(),
                    warp_target: None,
                    events: vec![],
                    event_windows: vec![],
                    curves: vec![],
                    warp_windows: vec![],
                    editor_pos: [0.0, 0.0],
                }],
                transitions: vec![],
            },
            StateMachineAsset {
                guid: m_add,
                name: "AddSM".to_owned(),
                entry_state_guid: Some(StableNodeId(2)),
                states: vec![StateAsset {
                    guid: StableNodeId(2),
                    name: "LeanState".to_owned(),
                    motion: StateMotionAsset::Clip(c_lean),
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
                }],
                transitions: vec![],
            },
        ],
        layers: vec![
            LayerAsset {
                guid: StableLayerId(1),
                name: "Base".to_owned(),
                root_machine_guid: m_base,
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "UpperAdd".to_owned(),
                root_machine_guid: m_add,
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Additive(AdditiveSpace::Mesh),
                mask_name: Some("Upper".to_owned()),
                montage_slot: None,
                sync_group: None,
            },
        ],
    };

    let (compiled, diags) = compile_controller(&ctrl);
    assert!(diags.is_empty());
    let overrides = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut eval_out = AnimatorEvalOutput::default();
    inst.evaluate(&compiled, &overrides, &[], 0.016, &mut eval_out);

    let masks = [JointMask::from_subtree(&skel, 1, 1.0)];
    let mut pose_eval = PoseEvaluator::new();
    let _ = pose_eval.evaluate_into(&PoseEvalInputs {
        skeleton: &skel,
        morph_count: 2,
        eval_output: &eval_out,
        overrides: &overrides,
        clips: clips.as_slice(),
        bindings: PoseEvalBindings {
            masks: &masks,
            ..PoseEvalBindings::default()
        },
        entity_pos: Vec3::ZERO,
        entity_rot: Quat::IDENTITY,
        apply_root_motion: false,
        dt: 0.016,
    });

    // Direct blend ratio (0.75 vs 0.25) flows cleanly into parallel morph channels, Head receives
    // additive rotation, and Foot remains strictly untouched due to Upper subtree mask.
    assert!((pose_eval.final_pose().morph_weights[0] - 0.75).abs() < 1e-4);
    assert!((pose_eval.final_pose().morph_weights[1] - 0.25).abs() < 1e-4);
    assert!(
        pose_eval.final_pose().joints[2]
            .rotation
            .angle_between(Quat::IDENTITY)
            > 0.4
    );
    assert_eq!(pose_eval.final_pose().joints[4].translation.y, 0.0);
}
