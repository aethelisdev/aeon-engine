// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Starter 3D `.aeanim` & 2D `SpriteClip2D` Samples for Animation Timeline Studio
//!
//! Supplies ready-to-edit starter float curves (`Auto`/`Linear`/`Constant`/`Free`), event
//! windows, locomotion sync markers, motion-warping targets, extracted root-motion trajectories,
//! and 2D sprite frame strips without adding bulk to `timeline/types.rs`.

use ae_2d_animation::{SpriteClip2D, SyncMarker2D};
use ae_animation::{
    AnimationClipAsset, Keyframe, RootMotionClipConfig, RootMotionTrack, RotationTrack,
    SyncMarker3D, VectorTrack,
};
use ae_animator::{
    AnimEventWindowDef, FloatCurveAsset, FloatCurveKey, RootMotionMode, StableClipId,
    StableCurveId, StableEventId, TangentMode, WarpWindowAsset,
};
use glam::{Quat, Vec3};

/// Builds the default editable 3D clip showcasing curves, windows, warps, and root trajectory.
pub(super) fn build_starter_clip_asset() -> AnimationClipAsset {
    AnimationClipAsset {
        guid: StableClipId(0xAE00_C110_0000_0001),
        name: "Locomotion_RootLunge".to_string(),
        duration_secs: 1.5,
        sample_rate_hz: 30.0,
        looping: true,
        root_motion: RootMotionClipConfig {
            mode: RootMotionMode::extract_all(),
            root_joint_index: 0,
        },
        root_motion_track: Some(RootMotionTrack {
            translation: VectorTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::ZERO,
                    },
                    Keyframe {
                        time: 0.75,
                        value: Vec3::new(0.25, 0.08, 1.45),
                    },
                    Keyframe {
                        time: 1.5,
                        value: Vec3::new(0.45, 0.0, 2.80),
                    },
                ],
                interpolation: ae_animation::Interpolation::Linear,
            },
            rotation: RotationTrack {
                keyframes: vec![
                    Keyframe {
                        time: 0.0,
                        value: Quat::IDENTITY,
                    },
                    Keyframe {
                        time: 1.5,
                        value: Quat::from_rotation_y(0.35),
                    },
                ],
                interpolation: ae_animation::Interpolation::Linear,
            },
        }),
        float_curves: vec![
            FloatCurveAsset {
                guid: StableCurveId(0xC001),
                name: "IKWeight_LeftFoot".to_string(),
                keys: vec![
                    FloatCurveKey {
                        time_norm: 0.0,
                        value: 1.0,
                        in_tangent: 0.0,
                        out_tangent: -0.6,
                        tangent_mode: TangentMode::Auto,
                    },
                    FloatCurveKey {
                        time_norm: 0.35,
                        value: 0.0,
                        in_tangent: -2.0,
                        out_tangent: 0.0,
                        tangent_mode: TangentMode::Constant,
                    },
                    FloatCurveKey {
                        time_norm: 0.65,
                        value: 0.0,
                        in_tangent: 0.0,
                        out_tangent: 2.4,
                        tangent_mode: TangentMode::Free,
                    },
                    FloatCurveKey {
                        time_norm: 1.0,
                        value: 1.0,
                        in_tangent: 1.8,
                        out_tangent: 0.0,
                        tangent_mode: TangentMode::Linear,
                    },
                ],
            },
            FloatCurveAsset {
                guid: StableCurveId(0xC002),
                name: "ClothDrag".to_string(),
                keys: vec![
                    FloatCurveKey {
                        time_norm: 0.0,
                        value: 0.15,
                        in_tangent: 0.0,
                        out_tangent: 0.8,
                        tangent_mode: TangentMode::Linear,
                    },
                    FloatCurveKey {
                        time_norm: 0.5,
                        value: 0.90,
                        in_tangent: 0.0,
                        out_tangent: 0.0,
                        tangent_mode: TangentMode::Auto,
                    },
                    FloatCurveKey {
                        time_norm: 1.0,
                        value: 0.20,
                        in_tangent: -0.9,
                        out_tangent: 0.0,
                        tangent_mode: TangentMode::Linear,
                    },
                ],
            },
        ],
        event_windows: vec![AnimEventWindowDef {
            guid: StableEventId(0xE101),
            name: "AttackSwing".to_string(),
            start_norm: 0.22,
            end_norm: 0.58,
            float_val: 1.0,
            int_val: 2,
        }],
        warp_windows: vec![WarpWindowAsset {
            target_name: "LedgeStrike".to_string(),
            start_norm: 0.15,
            end_norm: 0.65,
            warp_translation: true,
            warp_rotation: true,
        }],
        sync_markers: vec![
            SyncMarker3D {
                name: "LeftPlant".to_string(),
                time_norm: 0.12,
                marker_tag: 0,
            },
            SyncMarker3D {
                name: "RightPlant".to_string(),
                time_norm: 0.62,
                marker_tag: 1,
            },
        ],
        ..Default::default()
    }
}

/// Builds the default 4-frame editable 2D sprite clip strip showcasing sync markers & event windows.
pub(super) fn build_starter_sprite_clip() -> SpriteClip2D {
    SpriteClip2D {
        sync_markers: vec![
            SyncMarker2D {
                name: "StepL".to_string(),
                time_norm: 0.15,
                marker_tag: 0,
            },
            SyncMarker2D {
                name: "StepR".to_string(),
                time_norm: 0.65,
                marker_tag: 1,
            },
        ],
        event_windows: vec![AnimEventWindowDef {
            guid: StableEventId(0xE201),
            name: "HurtboxActive".to_string(),
            start_norm: 0.25,
            end_norm: 0.75,
            float_val: 1.0,
            int_val: 1,
        }],
        ..SpriteClip2D::from_grid(
            StableClipId(0xAE00_2D00_0001),
            "SpriteRunCycle_2D",
            4,
            1,
            4,
            12.0,
            true,
        )
    }
}
