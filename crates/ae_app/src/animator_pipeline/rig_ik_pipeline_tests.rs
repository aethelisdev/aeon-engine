// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end Phase 7 verification inside `ae_app::animator_pipeline`:
//! - Acceptance Test 3: Staircase `Pelvis Offset + TwoBoneIK` over real Rapier colliders (`< 5 mm`)
//! - Acceptance Test 7: 500 characters × 100 bones LOD + 2 layers + ~3 clips + cached Step-5 IK profile

use super::step::AnimatorPipeline;
use ae_animation::{
    AnimationClipAsset, BipedPelvisIkParams, Interpolation, Joint, JointMask, JointTransformTracks,
    Keyframe, PoseBuffer, RotationTrack, Skeleton, VectorTrack,
};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, BlendPoint2DAsset,
    ClipSlotAsset, LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode,
    StableClipId, StableLayerId, StableMachineId, StableNodeId, StableParamId, StateAsset,
    StateMachineAsset, StateMotionAsset,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_physics::PhysicsWorld;
use ae_plugin_api::{
    Animator, AssetGuid, Collider, ColliderShape, Position, RigidBody, RigidBodyType, Rotation,
    Scale,
};
use ae_scripting::AnimatorReadCache;
use ae_transform::glam::{Mat4, Quat, Vec3};

fn make_staircase_biped_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        Joint::new(
            "Hips",
            None,
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_UpperLeg",
            Some(0),
            Mat4::from_translation(Vec3::new(-0.25, 0.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_LowerLeg",
            Some(1),
            Mat4::from_translation(Vec3::new(0.0, -0.5, 0.02)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_Foot",
            Some(2),
            Mat4::from_translation(Vec3::new(0.0, -0.5, -0.02)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_UpperLeg",
            Some(0),
            Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_LowerLeg",
            Some(4),
            Mat4::from_translation(Vec3::new(0.0, -0.5, 0.02)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_Foot",
            Some(5),
            Mat4::from_translation(Vec3::new(0.0, -0.5, -0.02)),
            Mat4::IDENTITY,
        ),
    ])
}

#[test]
fn staircase_pelvis_offset_two_bone_ik_rapier_test3() {
    let ctrl_guid = AssetGuid::from_raw(0x7003);
    let c_idle = StableClipId(7003);
    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: ctrl_guid.as_u128() as u64,
        name: "IdleBiped".to_owned(),
        clip_slots: vec![ClipSlotAsset {
            guid: c_idle,
            name: "Idle".to_owned(),
            default_clip_asset_guid: 7003,
            duration_secs: 1.0,
        }],
        parameters: vec![],
        curve_names: vec![],
        state_machines: vec![StateMachineAsset {
            guid: StableMachineId(1),
            name: "Base".to_owned(),
            entry_state_guid: Some(StableNodeId(1)),
            states: vec![StateAsset {
                guid: StableNodeId(1),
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

    let skel = make_staircase_biped_skeleton();
    let mut pipeline = AnimatorPipeline::new();
    pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl);
    pipeline
        .assets
        .register_clip_3d(AnimationClipAsset::new(c_idle, "Idle", 1.0));

    let mut world = World::new();
    let mut physics = PhysicsWorld::new();
    // Spawn two real physics stair surfaces: left step top = -0.15m, right step top = +0.20m.
    world.spawn((
        Position {
            x: -0.25,
            y: -0.65,
            z: 0.0,
        },
        Rotation::identity(),
        Scale::one(),
        RigidBody {
            body_type: RigidBodyType::Static,
            ..Default::default()
        },
        Collider {
            shape: ColliderShape::Box {
                half_extents: [0.20, 0.50, 0.50],
            },
            ..Default::default()
        },
    ));
    world.spawn((
        Position {
            x: 0.25,
            y: -0.30,
            z: 0.0,
        },
        Rotation::identity(),
        Scale::one(),
        RigidBody {
            body_type: RigidBodyType::Static,
            ..Default::default()
        },
        Collider {
            shape: ColliderShape::Box {
                half_extents: [0.20, 0.50, 0.50],
            },
            ..Default::default()
        },
    ));

    let character = world.spawn((
        Animator::with_controller(ctrl_guid),
        skel.clone(),
        Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Rotation::identity(),
    ));
    pipeline.ik_cache.register_biped_ik(
        character,
        BipedPelvisIkParams {
            hips_joint: 0,
            left_upper_leg: 1,
            left_lower_leg: 2,
            left_foot: 3,
            right_upper_leg: 4,
            right_lower_leg: 5,
            right_foot: 6,
            left_ground_y: None,
            right_ground_y: None,
            ankle_height: 0.0,
            max_pelvis_drop: 0.65,
            max_pelvis_lift: 0.25,
            knee_pole_dir: Vec3::Z,
            weight: 1.0,
        },
    );

    let mut event_bus = DynamicEventBus::new();
    physics.sync_ecs_to_physics(&mut world, |_| None);
    physics.step(&mut world, |_| None, 1.0 / 60.0, &mut event_bus);
    let mut read_cache = AnimatorReadCache::default();
    pipeline.evaluate_and_merge(&mut world, &mut read_cache, 1.0 / 60.0);
    pipeline.record_pre_fixed_step(&world);
    pipeline.record_post_fixed_step(&world);
    let ik_metrics = pipeline.run_step5_ik_pass(&world, &physics, 1.0);
    assert_eq!(ik_metrics.raycasts_executed, 2);

    let pe = pipeline
        .pose_evaluator_for(character)
        .expect("3D pose evaluator");
    let local_mats: Vec<Mat4> = pe.final_pose().joints.iter().map(|j| j.to_mat4()).collect();
    let globals = skel.evaluate_global_transforms(&local_mats);
    let l_foot_y = globals[3].w_axis.y;
    let r_foot_y = globals[6].w_axis.y;

    assert!(
        (l_foot_y - (-0.15)).abs() < 0.005,
        "left foot y={l_foot_y} missed -0.15m step >= 5mm"
    );
    assert!(
        (r_foot_y - 0.20).abs() < 0.005,
        "right foot y={r_foot_y} missed +0.20m step >= 5mm"
    );
}

#[test]
fn crowd_500_characters_100_bones_lod_and_budget_profile_test7() {
    // Profile matching implementation_plan.md §5 Test 7:
    // 500 × 100-bone characters (`100` interval=1, `200` interval=2, `200` interval=4 + skip_ik),
    // 2 layers (Base Blend2D 2-point + UpperBody masked additive), average ~3 active clips/entity.
    let mut joints = Vec::with_capacity(100);
    joints.push(Joint::new("Root", None, Mat4::IDENTITY, Mat4::IDENTITY));
    for i in 1..100 {
        joints.push(Joint::new(
            format!("J{i}"),
            Some(i - 1),
            Mat4::from_translation(Vec3::new(0.0, 0.02, 0.0)),
            Mat4::IDENTITY,
        ));
    }
    let skel = Skeleton::from_joints(joints);

    let make_clip = |id: u64| {
        let mut clip = AnimationClipAsset::new(StableClipId(id), format!("Clip_{id}"), 1.0);
        clip.looping = true;
        for j in 0..10 {
            clip.joint_tracks.push(JointTransformTracks {
                joint_index: j,
                joint_name: format!("J{j}"),
                translation: None,
                rotation: Some(RotationTrack {
                    keyframes: vec![
                        Keyframe {
                            time: 0.0,
                            value: Quat::IDENTITY,
                        },
                        Keyframe {
                            time: 1.0,
                            value: Quat::from_rotation_y(0.25),
                        },
                    ],
                    interpolation: Interpolation::Linear,
                }),
                scale: None,
            });
        }
        clip
    };

    let ctrl_guid = AssetGuid::from_raw(0x7007);
    let c0 = StableClipId(1);
    let c1 = StableClipId(2);
    let c2 = StableClipId(3);
    let px = StableParamId(1);
    let py = StableParamId(2);

    let ctrl = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: ctrl_guid.as_u128() as u64,
        name: "Crowd100Bones".to_owned(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c0,
                name: "C0".to_owned(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c1,
                name: "C1".to_owned(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c2,
                name: "C2".to_owned(),
                default_clip_asset_guid: 3,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: px,
                name: "X".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.4,
                    damp_time: 0.0,
                },
            },
            ParameterAsset {
                guid: py,
                name: "Y".to_owned(),
                default_value: ParameterDefault::Float {
                    default: 0.4,
                    damp_time: 0.0,
                },
            },
        ],
        curve_names: vec![],
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "BaseSM".to_owned(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![StateAsset {
                    guid: StableNodeId(1),
                    name: "Loco2D".to_owned(),
                    motion: StateMotionAsset::BlendTree2D {
                        param_x_guid: px,
                        param_y_guid: py,
                        sync_group: Some("Loco".to_owned()),
                        points: vec![
                            BlendPoint2DAsset {
                                clip_guid: c0,
                                position: [0.0, 0.0],
                                speed: 1.0,
                            },
                            BlendPoint2DAsset {
                                clip_guid: c1,
                                position: [1.0, 0.0],
                                speed: 1.0,
                            },
                            BlendPoint2DAsset {
                                clip_guid: c0,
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
                guid: StableMachineId(2),
                name: "UpperSM".to_owned(),
                entry_state_guid: Some(StableNodeId(2)),
                states: vec![StateAsset {
                    guid: StableNodeId(2),
                    name: "Aim".to_owned(),
                    motion: StateMotionAsset::Clip(c2),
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
                root_machine_guid: StableMachineId(1),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "Upper".to_owned(),
                root_machine_guid: StableMachineId(2),
                default_weight: 0.7,
                blend_mode: LayerBlendMode::Override,
                mask_name: Some("UpperMask".to_owned()),
                montage_slot: None,
                sync_group: None,
            },
        ],
    };

    let mut pipeline = AnimatorPipeline::new();
    pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl);
    pipeline.assets.register_clip_3d(make_clip(1));
    pipeline.assets.register_clip_3d(make_clip(2));
    pipeline.assets.register_clip_3d(make_clip(3));
    pipeline
        .assets
        .register_controller_masks(ctrl_guid, vec![JointMask::from_subtree(&skel, 50, 1.0)]);

    let mut world = World::new();
    let mut physics = PhysicsWorld::new();
    let mut read_cache = AnimatorReadCache::default();
    let mut entities = Vec::with_capacity(500);

    for idx in 0..500 {
        let mut anim = Animator::with_controller(ctrl_guid);
        if idx < 100 {
            anim.update_interval = 1;
            anim.skip_ik_pass = false;
        } else if idx < 300 {
            anim.update_interval = 2;
            anim.skip_ik_pass = false;
        } else {
            anim.update_interval = 4;
            anim.skip_ik_pass = true;
        }
        let ent = world.spawn((
            anim,
            skel.clone(),
            Position {
                x: (idx % 25) as f32 * 2.0,
                y: 0.0,
                z: (idx / 25) as f32 * 2.0,
            },
            Rotation::default(),
        ));
        entities.push(ent);
    }

    // Warm up caches on frame 0 so steady-frame timing measures runtime buffer reuse.
    pipeline.evaluate_and_merge(&mut world, &mut read_cache, 1.0 / 60.0);
    pipeline.record_pre_fixed_step(&world);
    pipeline.record_post_fixed_step(&world);
    let _ = pipeline.run_step5_ik_pass(&world, &physics, 1.0);

    let t0 = std::time::Instant::now();
    let mut ik_total_us = 0u128;
    for _ in 0..4 {
        pipeline.evaluate_and_merge(&mut world, &mut read_cache, 1.0 / 60.0);
        let ik_t0 = std::time::Instant::now();
        let ik = pipeline.run_step5_ik_pass(&world, &physics, 1.0);
        ik_total_us += ik_t0.elapsed().as_micros();
        assert_eq!(ik.entities_skipped_lod, 200);
        assert!(ik.raycasts_executed <= pipeline.ik_cache.config.ik_raycast_budget);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 4.0;
    let avg_ik_us = ik_total_us as f64 / 4.0;
    #[cfg(not(debug_assertions))]
    assert!(
        avg_ms <= 2.5,
        "500x100 crowd avg frame wall-time {avg_ms:.3} ms exceeded 2.5 ms release budget"
    );
    let _ = (avg_ms, avg_ik_us);

    assert_eq!(pipeline.last_metrics().entities_evaluated, 500);
    let pal = pipeline
        .skinning_palette_for(entities[0])
        .expect("100-bone skinning palette");
    assert_eq!(pal.len(), 100);
    let _ = (PoseBuffer::default(), &mut physics, VectorTrack::default());
}
