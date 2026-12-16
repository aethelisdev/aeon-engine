// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bidirectional ECS ↔ Rapier2D synchronization pipeline: broad-phase layer groups,
//! material bindings, bitwise teleport/interpolation pose tracking, shear/flip math,
//! FIFO command execution, collider/body synchronization, and state caching.

pub mod broadphase;
pub mod collider_control;
pub mod colliders;
pub mod commands;
pub mod ecs;
pub mod materials;
pub mod physics;
pub mod pose_tracker;
pub mod scale_shear;
pub mod state;

pub use broadphase::collision_groups_for_collider;
pub use colliders::compute_collider_pose_for_entity;
pub use commands::PhysicsCommand2D;
pub use materials::MaterialBinding2D;
pub use pose_tracker::{InterpBodyPose2D, Pose2Bits, VisualPoseTracker2D};
pub use scale_shear::{
    PlanarTransform2D, decompose_planar_matrix, resolve_entity_planar_transform,
};
pub use state::{ColliderMeta2D, EcsSyncState2D, PendingJointEntry2D, ResolvedJointLink2D};
