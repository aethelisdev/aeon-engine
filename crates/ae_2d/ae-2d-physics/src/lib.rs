// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae-2d-physics` - High-Performance 2D Physics Simulation Subsystem for Aeon Engine.
//!
//! Provides Rapier2D-powered rigid body dynamics, collision detection, and spatial queries.
//! Pure ECS physics components live in [`ae_plugin_api`] (single source of truth).

pub mod debug;
pub mod determinism;
pub mod effectors;
pub mod events;
pub mod geometry;
pub mod hooks;
pub mod joints;
pub mod kcc;
pub mod queries;
pub mod snapshot;
pub mod sync;
pub mod trajectory;
pub mod world;
pub mod world_set;

#[cfg(test)]
mod spikes;
#[cfg(test)]
mod tests;

pub use ae_plugin_api::{
    BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
    CompositeGeometryMode2D, ConstantForce2D, Effector2D, EffectorKind2D, InterpolationMode2D,
    Joint2D, JointBroken2D, JointKind2D, Physics2DSettings, PhysicsMaterial2DAsset,
    PointForceMode2D, RigidBody2D, RigidBodyType2D, TileShape2D, Velocity2D,
};
pub use debug::{
    MAX_DEBUG_RAYS_2D, Physics2DBodySleepState, Physics2DDebugBodyMetrics, Physics2DDebugCollider,
    Physics2DDebugContact, Physics2DDebugJoint, Physics2DDebugOptions, Physics2DDebugRay,
    Physics2DDebugShape, Physics2DDebugSnapshot, Physics2DDebugStats, extract_debug_snapshot_2d,
};
pub use determinism::{DeterminismProfile2D, build_determinism_profile};
pub use effectors::apply_volume_effectors;
pub use events::{Physics2DEventBatch, PhysicsEventState2D};
pub use geometry::{
    CompositeGridCache2D, ShapeBuildError2D, ShapeScaleCache2D, build_composite_chunk_shape,
    build_rapier_shape,
};
pub use hooks::{
    ConveyorSurfaceConfig2D, OneWaySurfaceConfig2D, PhysicsHooks2D, normalize_collider_pair,
};
pub use joints::{
    DynamicJointAttachSpec2D, DynamicJointKind2D, DynamicJointRecord2D, JointSystem2D,
    LiveJointRecord2D, MAX_DYNAMIC_JOINT_EPOCH, MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ,
    auto_configure_joint_connected_anchor_ecs, build_rapier_joint, compute_connected_anchor_b,
    joint_world_anchors, next_dynamic_joint_epoch, pack_dynamic_joint_token, spring_coefficients,
    update_joint_anchor_a_from_world, update_joint_anchor_b_from_world,
};
pub use kcc::{CharacterMoveOutcome2D, KccPlatformState2D};
pub use queries::{
    ContactFilter2D, ContactInfo2D, DistanceResult2D, Hit2D, OverlapHit2D, QuerySensorMode2D,
    ShapeSweep2D,
};
pub use snapshot::{
    EngineSyncSnapshot2D, PhysicsWorldSnapshot2D, RapierWorldSnapshot2D, Snapshot2DError,
    capture_rapier_snapshot, capture_world_snapshot, restore_rapier_snapshot,
    restore_world_snapshot,
};
pub use sync::{
    ColliderMeta2D, EcsSyncState2D, InterpBodyPose2D, MaterialBinding2D, PendingJointEntry2D,
    PhysicsCommand2D, PlanarTransform2D, Pose2Bits, ResolvedJointLink2D, VisualPoseTracker2D,
    collision_groups_for_collider, compute_collider_pose_for_entity, decompose_planar_matrix,
    resolve_entity_planar_transform,
};
pub use trajectory::{TrajectoryPoint2D, TrajectoryPredictConfig2D, TrajectoryResult2D};
pub use world::Physics2DWorld;
pub use world_set::{
    PhysicsWorld2DId, PhysicsWorld2DSet, PhysicsWorld2DSlot, StepAccumulationOutcome2D,
};
