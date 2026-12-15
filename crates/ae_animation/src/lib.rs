// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Skeletal Animation & Keyframe Subsystem (`ae_animation`)
//!
//! Provides skeletal hierarchy evaluation, keyframe track sampling, quaternion Slerp interpolation,
//! crossfade clip blending, and 16-byte aligned SSBO Storage Buffer vertex skinning matrix palette computations.

pub mod clip;
pub mod clip_asset;
pub mod cursor_sampler;
pub mod ik;
pub mod import_processing;
pub mod inertialization;
pub mod motion_matching;
pub mod motion_warp;
pub mod player;
pub mod pose;
pub mod pose_evaluator;
pub mod pose_graph;
pub mod retarget;
pub mod sampler;
pub mod secondary_physics;
pub mod skeleton;
pub mod skinning;

#[cfg(test)]
mod clip_asset_tests;
#[cfg(test)]
mod pose_graph_tests;
#[cfg(test)]
mod pose_runtime_tests;
#[cfg(test)]
mod pose_snapshot_tests;
#[cfg(test)]
mod rig_ik_tests;
#[cfg(test)]
mod tests;

pub use clip::{
    AnimationClip, Channel, Interpolation, Keyframe, RotationTrack, TargetProperty, VectorTrack,
    find_keyframe_interval_with_cursor, safe_normalize_quat,
};
pub use clip_asset::{
    AdditiveReference, AnimationClipAsset, CLIP_ASSET_EXTENSION, CLIP_ASSET_FORMAT_VERSION,
    CLIP_ASSET_MAGIC, ClipDiagnostic, ClipDiagnosticCode, JointTransformTracks, MorphWeightTrack,
    RootMotionClipConfig, RootMotionTrack, SyncMarker3D, decode_clip_asset_auto,
    decode_clip_asset_binary, encode_clip_asset_binary, encode_clip_asset_json,
    validate_clip_asset,
};
pub use cursor_sampler::{
    BlendSpace2DEvalScratch, BlendSpace2DSampleParams, ClipSamplingCursor, JointTrackCursor,
    sample_blend_space_2d_into, sample_clip_cached_into,
};
pub use ik::{
    AimConstraint, BipedPelvisIkParams, CcdSolver, DampedTransformConstraint, FabrikSolver,
    IkSolveScratch, TwoBoneIkSolver, TwoBoneIkTarget, apply_multi_parent_constraint,
    solve_biped_pelvis_and_feet_ik,
};
pub use import_processing::{
    CompressionConfig, LoopDetectionConfig, bake_root_motion_into_pose, convert_clip_to_additive,
    detect_clip_loop, strip_constant_tracks,
};
pub use inertialization::{
    InertializationSolver, JointInertialState, MorphInertialState, POSE_RUNTIME_SNAPSHOT_VERSION,
    PoseRuntimeSnapshot, PoseSnapshotError, RootSampleCursorSnapshot, eval_quintic_decay,
    eval_quintic_vec3,
};
pub use motion_matching::{
    FEATURE_BONE_COUNT, MotionBoneFeature, MotionDatabaseEntry, MotionFeatureConfig,
    MotionMatchResult, MotionMatcherState, MotionMatchingWeights, MotionQuery, PoseDatabase,
    PoseFeatureVector, TRAJECTORY_POINT_COUNT, TrajectorySamplePoint,
};
pub use motion_warp::{
    MotionWarpSolver, MotionWarpTarget, RootMotionDelta, cancel_extracted_root_in_pose,
    extract_root_motion_interval, remaining_track_translation_len,
};
pub use player::{AnimationPlayer, AnimationState};
pub use pose::{
    AdditiveMeshScratch, BlendProfile, JointMask, MirrorJointMap, POSE_WEIGHT_EPSILON, PoseBuffer,
    SnapshotPose, apply_additive_pose, blend_override_masked, finalize_weighted_pose,
    shortest_path_slerp, weighted_accumulate_pose,
};
pub use pose_evaluator::{
    ClipAssetLookup, PoseEvalBindings, PoseEvalInputs, PoseEvaluator, WarpTargetLookup,
};
pub use pose_graph::{
    CompiledPoseGraph, MAX_SUBGRAPH_DEPTH, PoseGraphAsset, PoseGraphDiagnostic, PoseGraphEvaluator,
    PoseGraphLibrary, PoseGraphRuntimeContext, PoseNodeId, PoseNodeKind,
};
pub use retarget::{
    HumanoidBoneRole, RetargetScratch, RetargetTranslationMode, RigAvatar, RigBoneMapping,
    retarget_clip_asset, retarget_pose_into, retarget_root_translation,
};
pub use sampler::{
    SampledJointPose, StatelessPoseSample, normalize_sample_time, sample_clip_stateless,
    sample_clip_stateless_into, sample_root_motion_track,
};
pub use secondary_physics::{
    SpringBoneChain, SpringBoneSolver, SpringColliderSphere, TwistBoneSpec,
    apply_twist_distribution, blend_physics_pose_into, decompose_swing_twist,
};
pub use skeleton::{Joint, Skeleton};
pub use skinning::{
    BoneCapacityPreset, JointMatrix, SkinningPalette, compute_skinning_matrices,
    compute_skinning_matrices_into,
};
