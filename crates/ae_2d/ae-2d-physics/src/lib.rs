// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae-2d-physics` - High-Performance 2D Physics Simulation Subsystem for Aeon Engine.
//!
//! Provides Rapier2D-powered rigid body dynamics, collision detection, and spatial queries.
//! Pure ECS physics components live in [`ae_plugin_api`] (single source of truth).

pub mod broadphase;
pub mod commands;
pub mod composite;
pub mod composite_contour;
pub mod determinism;
pub mod effectors;
pub mod hooks;
pub mod joint_builders;
pub mod joints;
pub mod materials;
pub mod pose_tracker;
pub mod scale_shear;
pub mod shapes;
pub mod snapshot;
pub mod sync_colliders;
pub mod sync_ecs;
pub mod sync_physics;
pub mod sync_state;
pub mod world;

#[cfg(test)]
mod spikes;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_composite;
#[cfg(test)]
mod tests_hooks_effectors;
#[cfg(test)]
mod tests_joints;
#[cfg(test)]
mod tests_shapes;
#[cfg(test)]
mod tests_sync;

pub use ae_plugin_api::{
    BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
    CompositeGeometryMode2D, ConstantForce2D, Effector2D, EffectorKind2D, InterpolationMode2D,
    Joint2D, JointBroken2D, JointKind2D, Physics2DSettings, PhysicsMaterial2DAsset,
    PointForceMode2D, RigidBody2D, RigidBodyType2D, TileShape2D, Velocity2D,
};
pub use broadphase::collision_groups_for_collider;
pub use commands::PhysicsCommand2D;
pub use composite::{CompositeGridCache2D, build_composite_chunk_shape};
pub use determinism::{DeterminismProfile2D, build_determinism_profile};
pub use effectors::apply_volume_effectors;
pub use hooks::{
    ConveyorSurfaceConfig2D, OneWaySurfaceConfig2D, PhysicsHooks2D, normalize_collider_pair,
};
pub use joint_builders::{build_rapier_joint, compute_connected_anchor_b, spring_coefficients};
pub use joints::{JointSystem2D, LiveJointRecord2D};
pub use materials::MaterialBinding2D;
pub use pose_tracker::{InterpBodyPose2D, Pose2Bits, VisualPoseTracker2D};
pub use scale_shear::{
    PlanarTransform2D, decompose_planar_matrix, resolve_entity_planar_transform,
};
pub use shapes::{ShapeBuildError2D, ShapeScaleCache2D, build_rapier_shape};
pub use snapshot::{
    RapierWorldSnapshot2D, Snapshot2DError, capture_rapier_snapshot, restore_rapier_snapshot,
};
pub use sync_state::{ColliderMeta2D, EcsSyncState2D, PendingJointEntry2D, ResolvedJointLink2D};
pub use world::Physics2DWorld;
