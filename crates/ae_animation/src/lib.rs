// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Skeletal Animation & Keyframe Subsystem (`ae_animation`)
//!
//! Provides skeletal hierarchy evaluation, keyframe track sampling, quaternion Slerp interpolation,
//! crossfade clip blending, and 16-byte aligned SSBO Storage Buffer vertex skinning matrix palette computations.

pub mod clip;
pub mod clip_asset;
pub mod import_processing;
pub mod player;
pub mod sampler;
pub mod skeleton;
pub mod skinning;

#[cfg(test)]
mod clip_asset_tests;
#[cfg(test)]
mod tests;

pub use clip::{
    AnimationClip, Channel, Interpolation, Keyframe, RotationTrack, TargetProperty, VectorTrack,
    safe_normalize_quat,
};
pub use clip_asset::{
    AdditiveReference, AnimationClipAsset, CLIP_ASSET_EXTENSION, CLIP_ASSET_FORMAT_VERSION,
    CLIP_ASSET_MAGIC, ClipDiagnostic, ClipDiagnosticCode, JointTransformTracks, MorphWeightTrack,
    RootMotionClipConfig, RootMotionTrack, SyncMarker3D, decode_clip_asset_auto,
    decode_clip_asset_binary, encode_clip_asset_binary, encode_clip_asset_json,
    validate_clip_asset,
};
pub use import_processing::{
    CompressionConfig, LoopDetectionConfig, bake_root_motion_into_pose, convert_clip_to_additive,
    detect_clip_loop, strip_constant_tracks,
};
pub use player::{AnimationPlayer, AnimationState};
pub use sampler::{
    SampledJointPose, StatelessPoseSample, normalize_sample_time, sample_clip_stateless,
    sample_clip_stateless_into, sample_root_motion_track,
};
pub use skeleton::{Joint, Skeleton};
pub use skinning::{BoneCapacityPreset, JointMatrix, SkinningPalette, compute_skinning_matrices};