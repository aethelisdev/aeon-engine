// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon 2D Skeletal Animation, 2D IK & Mesh Deformation (`ae-2d-skeleton`)
//!
//! GPU-independent 2D skeletal bone hierarchies (`Skeleton2D`, `PoseBuffer2D`), layered
//! `ae_animator`-compatible skeletal clip blending (`SkeletalEvaluator2D`), analytic two-bone
//! and iterative FABRIK 2D inverse kinematics (`TwoBoneIk2D`, `FabrikChain2D`), and triangulated
//! 2D sprite mesh Linear Blend Skinning (`SpriteMesh2D`, `MeshSkin2D`).

pub mod clip_2d;
pub mod ik_2d;
pub mod skeleton;
pub mod skinning_2d;

#[cfg(test)]
mod tests;

pub use clip_2d::{
    BoneMask2D, BoneTrack2D, CompiledSkeletalClip2D, ScalarKey2D, SkeletalClip2DAsset,
    SkeletalClipLibrary2D, SkeletalEvaluator2D, Vec2Key2D,
};
pub use ik_2d::{FabrikChain2D, FabrikJointConstraint2D, IkScratch2D, TwoBoneIk2D};
pub use skeleton::{Affine2D, Bone2D, Bone2DPose, Bone2DWorld, PoseBuffer2D, Skeleton2D};
pub use skinning_2d::{MeshSkin2D, SkinnedMesh2DVertex, SpriteMesh2D, skin_mesh_2d_local_into};
