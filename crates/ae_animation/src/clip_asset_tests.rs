// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive golden-reference, additive invariance, root-motion baking, compression,
//! and malformed-input fault tests for `.aeanim` clip assets and stateless sampling.

use crate::clip::{Interpolation, Keyframe, RotationTrack, VectorTrack};
use crate::clip_asset::{
    AdditiveReference, AnimationClipAsset, CLIP_ASSET_FORMAT_VERSION, CLIP_ASSET_MAGIC,
    ClipDiagnosticCode, JointTransformTracks, MorphWeightTrack, RootMotionClipConfig,
    decode_clip_asset_auto, decode_clip_asset_binary, encode_clip_asset_binary,
    encode_clip_asset_json, validate_clip_asset,
};
use crate::import_processing::{
    CompressionConfig, LoopDetectionConfig, bake_root_motion_into_pose, convert_clip_to_additive,
    detect_clip_loop, strip_constant_tracks,
};
use crate::sampler::{
    SampledJointPose, sample_clip_stateless, sample_clip_stateless_into, sample_root_motion_track,
};
use crate::skeleton::{Joint, Skeleton};
use ae_animator::{
    AnimEventWindowDef, AnimationCodecId, FloatCurveAsset, FloatCurveKey, RootMotionMode,
    StableClipId, StableCurveId, StableEventId, TangentMode,
};
use glam::{Mat4, Quat, Vec3};

fn test_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        Joint::new("Root", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "Spine",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::IDENTITY,
        ),
    ])
}

#[test]
fn test_binary_and_json_roundtrip_plus_corruption_and_version_guards() {
    let mut clip = AnimationClipAsset::new(StableClipId(42), "Walk_Cycle", 1.2);
    clip.looping = true;
    clip.float_curves.push(FloatCurveAsset {
        guid: StableCurveId(7),
        name: "FootPlant".to_owned(),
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
    });
    clip.morph_tracks.push(MorphWeightTrack {
        target_index: 0,
        name: "Smile".to_owned(),
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: 0.2,
            },
            Keyframe {
                time: 1.2,
                value: 0.8,
            },
        ],
        interpolation: Interpolation::Linear,
    });

    let encoded = encode_clip_asset_binary(&clip).expect("binary encode");
    let decoded = decode_clip_asset_auto(&encoded).expect("binary auto decode");
    assert_eq!(decoded, clip);

    let json = encode_clip_asset_json(&clip).expect("json encode");
    let decoded_json = decode_clip_asset_auto(json.as_bytes()).expect("json auto decode");
    assert_eq!(decoded_json, clip);

    // Bit flip inside payload must trigger CRC32 rejection cleanly (0 panics).
    let mut corrupt = encoded.clone();
    if let Some(last) = corrupt.last_mut() {
        *last ^= 0x5A;
    }
    assert!(decode_clip_asset_binary(&corrupt).is_err());

    // Newer format_version inside envelope header must be rejected safely.
    let mut future_ver = encoded;
    let bad_ver = (CLIP_ASSET_FORMAT_VERSION + 1).to_le_bytes();
    future_ver[8..12].copy_from_slice(&bad_ver);
    assert!(decode_clip_asset_binary(&future_ver).is_err());

    // Reserved Quantized48Bit hook cannot be accidentally encoded/decoded without a decoder.
    let mut reserved_clip = clip.clone();
    reserved_clip.codec_id = AnimationCodecId::Quantized48Bit;
    assert!(encode_clip_asset_binary(&reserved_clip).is_err());
    assert!(
        validate_clip_asset(&reserved_clip)
            .iter()
            .any(|d| d.code == ClipDiagnosticCode::UnsupportedCodec)
    );

    // Corrupt header length and bad magic must error cleanly.
    assert!(decode_clip_asset_binary(&CLIP_ASSET_MAGIC[..4]).is_err());
    assert!(decode_clip_asset_binary(&[0u8; 32]).is_err());
}

#[test]
fn test_stateless_sampler_golden_wrapping_slerp_and_fault_resilience() {
    let skel = test_skeleton();
    let mut clip = AnimationClipAsset::new(StableClipId(9), "Turn", 2.0);
    clip.looping = true;

    let mut spine = JointTransformTracks::new(1, "Spine");
    spine.translation = Some(VectorTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: Vec3::new(0.0, 1.0, 0.0),
            },
            Keyframe {
                time: 2.0,
                value: Vec3::new(4.0, 1.0, 0.0),
            },
        ],
        interpolation: Interpolation::Linear,
    });
    // Antipodal second quaternion must take shortest 90-degree path through +45 deg at t = 1.0.
    spine.rotation = Some(RotationTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: Quat::IDENTITY,
            },
            Keyframe {
                time: 2.0,
                value: -Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
            },
        ],
        interpolation: Interpolation::Linear,
    });
    clip.joint_tracks.push(spine);

    // Out-of-bounds joint index track must be ignored safely without panicking.
    let mut oob = JointTransformTracks::new(99, "GhostBone");
    oob.translation = Some(VectorTrack {
        keyframes: vec![Keyframe {
            time: 0.0,
            value: Vec3::splat(99.0),
        }],
        interpolation: Interpolation::Linear,
    });
    clip.joint_tracks.push(oob);

    // Negative time -1.0 on 2.0s looping clip wraps to 1.0 -> midpoint (x = 2.0, yaw = 45 deg).
    let mut buf = [SampledJointPose::IDENTITY; 2];
    sample_clip_stateless_into(&clip, Some(&skel), -1.0, &mut buf, None);
    assert!((buf[1].translation.x - 2.0).abs() < 1e-4);
    let expected_mid = Quat::from_rotation_y(core::f32::consts::FRAC_PI_4);
    assert!(buf[1].rotation.dot(expected_mid).abs() > 0.9999);

    // Fault inputs: NaN time & degenerate zero quaternion fallback safely without NaN leakage.
    let nan_sample = sample_clip_stateless(&clip, Some(&skel), f32::NAN);
    assert!(nan_sample.joints[1].translation.is_finite());
    assert!(nan_sample.joints[1].rotation.is_finite());

    let mut bad_clip = AnimationClipAsset::new(StableClipId(10), "Bad", 0.0);
    bad_clip.event_windows.push(AnimEventWindowDef {
        guid: ae_animator::StableEventId(1),
        name: "Inverted".to_owned(),
        start_norm: 0.8,
        end_norm: 0.2,
        float_val: 0.0,
        int_val: 0,
    });
    bad_clip.joint_tracks.push(JointTransformTracks {
        joint_index: 0,
        joint_name: "Root".to_owned(),
        translation: None,
        rotation: Some(RotationTrack {
            keyframes: vec![Keyframe {
                time: 0.0,
                value: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            }],
            interpolation: Interpolation::Linear,
        }),
        scale: None,
    });
    let diags = validate_clip_asset(&bad_clip);
    assert!(
        diags
            .iter()
            .any(|d| d.code == ClipDiagnosticCode::InvalidWindowBounds)
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == ClipDiagnosticCode::MalformedTrack)
    );
    let zero_sample = sample_clip_stateless(&bad_clip, None, 0.5);
    assert_eq!(zero_sample.joints[0].rotation, Quat::IDENTITY);
}

#[test]
fn test_loop_detection_and_root_motion_bake_into_pose_invariants() {
    let skel = test_skeleton();
    let mut walk = AnimationClipAsset::new(StableClipId(20), "WalkForward", 1.0);
    walk.root_motion = RootMotionClipConfig {
        mode: RootMotionMode::extract_all(),
        root_joint_index: 0,
    };

    let mut root = JointTransformTracks::new(0, "Root");
    root.translation = Some(VectorTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: Vec3::new(0.0, 0.0, 0.0),
            },
            Keyframe {
                time: 0.5,
                value: Vec3::new(0.0, 0.0, 1.0),
            },
            Keyframe {
                time: 1.0,
                value: Vec3::new(0.0, 0.0, 2.0),
            },
        ],
        interpolation: Interpolation::Linear,
    });
    root.rotation = Some(RotationTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: Quat::IDENTITY,
            },
            Keyframe {
                time: 1.0,
                value: Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
            },
        ],
        interpolation: Interpolation::Linear,
    });
    let mut spine = JointTransformTracks::new(1, "Spine");
    spine.rotation = Some(RotationTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: Quat::from_rotation_x(0.1),
            },
            Keyframe {
                time: 0.5,
                value: Quat::from_rotation_x(0.35),
            },
            Keyframe {
                time: 1.0,
                value: Quat::from_rotation_x(0.1),
            },
        ],
        interpolation: Interpolation::Linear,
    });
    walk.joint_tracks.push(root);
    walk.joint_tracks.push(spine);

    // Upper body matches t=0 vs t=1; root XZ/Yaw drift is skipped because extract_all() is enabled.
    let cfg = LoopDetectionConfig::default();
    assert!(detect_clip_loop(&walk, Some(&skel), &cfg));
    // With skip_extracted_root_axes=false, XZ displacement of 2m disqualifies looping.
    assert!(!detect_clip_loop(
        &walk,
        Some(&skel),
        &LoopDetectionConfig {
            skip_extracted_root_axes: false,
            ..cfg
        }
    ));

    // Extract root motion: root visual joint becomes pinned at frame 0 while root_motion_track carries delta.
    bake_root_motion_into_pose(&mut walk, Some(&skel));
    let pose_end = sample_clip_stateless(&walk, Some(&skel), 1.0);
    assert!(pose_end.joints[0].translation.length() < 1e-5);
    assert!(pose_end.joints[0].rotation.dot(Quat::IDENTITY).abs() > 0.9999);

    let (rm_pos_mid, _) = sample_root_motion_track(&walk, 0.5);
    assert!((rm_pos_mid - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-4);
    let (rm_pos_end, rm_rot_end) = sample_root_motion_track(&walk, 1.0);
    assert!((rm_pos_end - Vec3::new(0.0, 0.0, 2.0)).length() < 1e-4);
    assert!(
        rm_rot_end
            .dot(Quat::from_rotation_y(core::f32::consts::FRAC_PI_2))
            .abs()
            > 0.9999
    );
}

#[test]
fn test_additive_baking_roundtrip_and_constant_track_stripping() {
    let skel = test_skeleton();

    let mut base_idle = AnimationClipAsset::new(StableClipId(30), "Idle", 1.0);
    let mut base_spine = JointTransformTracks::new(1, "Spine");
    base_spine.translation = Some(VectorTrack {
        keyframes: vec![Keyframe {
            time: 0.0,
            value: Vec3::new(0.0, 1.2, 0.0),
        }],
        interpolation: Interpolation::Linear,
    });
    base_spine.rotation = Some(RotationTrack {
        keyframes: vec![Keyframe {
            time: 0.0,
            value: Quat::from_rotation_x(0.2),
        }],
        interpolation: Interpolation::Linear,
    });
    base_idle.joint_tracks.push(base_spine);

    let target_pos = Vec3::new(0.25, 1.45, -0.1);
    let target_rot = Quat::from_rotation_y(0.6) * Quat::from_rotation_x(0.2);

    let mut aim = AnimationClipAsset::new(StableClipId(31), "AimRight", 1.0);
    let mut aim_spine = JointTransformTracks::new(1, "Spine");
    aim_spine.translation = Some(VectorTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: target_pos,
            },
            Keyframe {
                time: 1.0,
                value: target_pos,
            },
        ],
        interpolation: Interpolation::Linear,
    });
    // Include antipodal duplicate keyframe to prove ConstantStripped treats q and -q identically!
    aim_spine.rotation = Some(RotationTrack {
        keyframes: vec![
            Keyframe {
                time: 0.0,
                value: target_rot,
            },
            Keyframe {
                time: 1.0,
                value: -target_rot,
            },
        ],
        interpolation: Interpolation::Linear,
    });
    aim.joint_tracks.push(aim_spine);

    // ClipFrame error when reference missing must fail safely.
    assert!(
        convert_clip_to_additive(
            &mut aim.clone(),
            Some(&skel),
            AdditiveReference::ClipFrame {
                reference_clip_guid: StableClipId(30),
                time_secs: 0.0,
            },
            None
        )
        .is_err()
    );

    convert_clip_to_additive(
        &mut aim,
        Some(&skel),
        AdditiveReference::ClipFrame {
            reference_clip_guid: StableClipId(30),
            time_secs: 0.0,
        },
        Some(&base_idle),
    )
    .expect("additive conversion");

    let stripped = strip_constant_tracks(&mut aim, &CompressionConfig::default());
    assert_eq!(stripped, 2);
    assert_eq!(aim.codec_id, AnimationCodecId::ConstantStripped);

    let base_pose = sample_clip_stateless(&base_idle, Some(&skel), 0.0);
    let delta_pose = sample_clip_stateless(&aim, Some(&skel), 0.5);
    let reconstructed_t = base_pose.joints[1].translation + delta_pose.joints[1].translation;
    let reconstructed_r =
        (delta_pose.joints[1].rotation * base_pose.joints[1].rotation).normalize();
    assert!((reconstructed_t - target_pos).length() < 1e-4);
    assert!(reconstructed_r.dot(target_rot).abs() > 0.9999);
    let _ = StableEventId(0);
}
