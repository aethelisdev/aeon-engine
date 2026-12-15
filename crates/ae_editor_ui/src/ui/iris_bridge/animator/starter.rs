// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Starter Skeleton & Default Locomotion State-Machine Fixtures (`PanelId::Animator`)
//!
//! Supplies initial 6-joint skeleton topology, humanoid `RigBoneMapping` presets, and default
//! locomotion `AnimatorControllerAsset` templates cleanly free of production `let` statements.

use ae_animation::{HumanoidBoneRole, RigBoneMapping, Skeleton};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, BlendCurve,
    BlendPoint2DAsset, ClipSlotAsset, ConditionMode, LayerAsset, LayerBlendMode, ParameterAsset,
    ParameterDefault, RootMotionMode, StableClipId, StableLayerId, StableMachineId, StableNodeId,
    StableParamId, StateAsset, StateMachineAsset, StateMotionAsset, TransitionAsset,
    TransitionBlendMode, TransitionConditionAsset, TransitionDestination, TransitionOrigin,
    stable_guid_from_bytes,
};

pub(super) fn starter_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        ae_animation::Joint::new(
            "Hips",
            None,
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 1.0, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.0, 0.0)),
        ),
        ae_animation::Joint::new(
            "Spine",
            Some(0),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.25, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.25, 0.0)),
        ),
        ae_animation::Joint::new(
            "Chest",
            Some(1),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.30, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.55, 0.0)),
        ),
        ae_animation::Joint::new(
            "Head",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.28, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.83, 0.0)),
        ),
        ae_animation::Joint::new(
            "UpperArm_L",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(-0.22, 0.22, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.22, -1.77, 0.0)),
        ),
        ae_animation::Joint::new(
            "UpperArm_R",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(0.22, 0.22, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(-0.22, -1.77, 0.0)),
        ),
    ])
}

pub(super) fn default_rig_mappings(skeleton: &Skeleton) -> Vec<RigBoneMapping> {
    if skeleton.len() < 4 {
        Vec::new()
    } else {
        vec![
            RigBoneMapping::new(HumanoidBoneRole::Hips, 0),
            RigBoneMapping::new(HumanoidBoneRole::Spine, 1),
            RigBoneMapping::new(HumanoidBoneRole::Chest, 2),
            RigBoneMapping::new(HumanoidBoneRole::Head, 3),
        ]
    }
}

fn starter_state_template(
    guid: StableNodeId,
    name: &str,
    motion: StateMotionAsset,
    editor_pos: [f32; 2],
) -> StateAsset {
    StateAsset {
        guid,
        name: name.to_string(),
        motion,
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
        editor_pos,
    }
}

pub(super) fn starter_controller_asset() -> AnimatorControllerAsset {
    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: stable_guid_from_bytes(b"aeon.starter.animator"),
        name: "DefaultLocomotion".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: StableClipId(1),
                name: "Idle".to_string(),
                default_clip_asset_guid: 1001,
                duration_secs: 1.6,
            },
            ClipSlotAsset {
                guid: StableClipId(2),
                name: "Walk".to_string(),
                default_clip_asset_guid: 1002,
                duration_secs: 0.9,
            },
            ClipSlotAsset {
                guid: StableClipId(3),
                name: "Run".to_string(),
                default_clip_asset_guid: 1003,
                duration_secs: 0.65,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: StableParamId(1),
                name: "MoveX".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.08,
                },
            },
            ParameterAsset {
                guid: StableParamId(2),
                name: "MoveY".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.35,
                    damp_time: 0.08,
                },
            },
            ParameterAsset {
                guid: StableParamId(3),
                name: "IsMoving".to_string(),
                default_value: ParameterDefault::Bool(false),
            },
            ParameterAsset {
                guid: StableParamId(4),
                name: "Action".to_string(),
                default_value: ParameterDefault::Trigger,
            },
        ],
        curve_names: Vec::new(),
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "BaseMachine".to_string(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![
                    starter_state_template(
                        StableNodeId(1),
                        "Idle",
                        StateMotionAsset::Clip(StableClipId(1)),
                        [240.0, 210.0],
                    ),
                    starter_state_template(
                        StableNodeId(2),
                        "Locomotion2D",
                        StateMotionAsset::BlendTree2D {
                            param_x_guid: StableParamId(1),
                            param_y_guid: StableParamId(2),
                            sync_group: None,
                            points: vec![
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(1),
                                    position: [0.0, 0.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [0.0, 0.5],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(3),
                                    position: [0.0, 1.0],
                                    speed: 1.2,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [-0.7, 0.25],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [0.7, 0.25],
                                    speed: 1.0,
                                },
                            ],
                        },
                        [520.0, 210.0],
                    ),
                    starter_state_template(
                        StableNodeId(3),
                        "CombatSubFSM",
                        StateMotionAsset::SubStateMachine(StableMachineId(2)),
                        [380.0, 390.0],
                    ),
                ],
                transitions: vec![
                    TransitionAsset {
                        origin: TransitionOrigin::State(StableNodeId(1)),
                        destination: TransitionDestination::State(StableNodeId(2)),
                        has_exit_time: false,
                        exit_time: 0.9,
                        duration: 0.2,
                        can_transition_to_self: false,
                        priority: 1,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::CurrentThenNext,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Crossfade,
                        blend_curve: BlendCurve::EaseInOut,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(3),
                            mode: ConditionMode::IfTrue,
                            threshold: 1.0,
                        }],
                    },
                    TransitionAsset {
                        origin: TransitionOrigin::State(StableNodeId(2)),
                        destination: TransitionDestination::State(StableNodeId(1)),
                        has_exit_time: false,
                        exit_time: 0.9,
                        duration: 0.25,
                        can_transition_to_self: false,
                        priority: 0,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::None,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Inertialization,
                        blend_curve: BlendCurve::Linear,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(3),
                            mode: ConditionMode::IfFalse,
                            threshold: 0.0,
                        }],
                    },
                    TransitionAsset {
                        origin: TransitionOrigin::AnyState,
                        destination: TransitionDestination::State(StableNodeId(3)),
                        has_exit_time: false,
                        exit_time: 0.0,
                        duration: 0.12,
                        can_transition_to_self: false,
                        priority: 2,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::NextState,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Crossfade,
                        blend_curve: BlendCurve::Linear,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(4),
                            mode: ConditionMode::Trigger,
                            threshold: 1.0,
                        }],
                    },
                ],
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "CombatSubFSM".to_string(),
                entry_state_guid: Some(StableNodeId(10)),
                states: vec![starter_state_template(
                    StableNodeId(10),
                    "Slash",
                    StateMotionAsset::Clip(StableClipId(3)),
                    [300.0, 220.0],
                )],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(StableNodeId(10)),
                    destination: TransitionDestination::Exit,
                    has_exit_time: true,
                    exit_time: 0.92,
                    duration: 0.15,
                    can_transition_to_self: false,
                    priority: 0,
                    mute: false,
                    solo: false,
                    interruption_source: ae_animator::InterruptionSource::None,
                    ordered_interruption: true,
                    blend_mode: TransitionBlendMode::Crossfade,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: Vec::new(),
                }],
            },
        ],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base Layer".to_string(),
            root_machine_guid: StableMachineId(1),
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    }
}
