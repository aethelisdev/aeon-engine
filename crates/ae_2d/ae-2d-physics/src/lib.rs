// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae-2d-physics` - High-Performance 2D Physics Simulation Subsystem for Aeon Engine.
//!
//! Provides Rapier2D-powered rigid body dynamics, collision detection, and spatial queries.
//! Pure ECS physics components live in [`ae_plugin_api`] (single source of truth).

pub mod composite;
pub mod composite_contour;
pub mod determinism;
pub mod shapes;
pub mod snapshot;
pub mod world;

#[cfg(test)]
mod spikes;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_composite;
#[cfg(test)]
mod tests_shapes;

pub use ae_plugin_api::{
    BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
    CompositeGeometryMode2D, ConstantForce2D, Effector2D, InterpolationMode2D, Joint2D,
    JointKind2D, Physics2DSettings, PhysicsMaterial2DAsset, RigidBody2D, RigidBodyType2D,
    TileShape2D, Velocity2D,
};
pub use composite::{CompositeGridCache2D, build_composite_chunk_shape};
pub use determinism::{DeterminismProfile2D, build_determinism_profile};
pub use shapes::{ShapeBuildError2D, ShapeScaleCache2D, build_rapier_shape};
pub use snapshot::{
    RapierWorldSnapshot2D, Snapshot2DError, capture_rapier_snapshot, restore_rapier_snapshot,
};
pub use world::Physics2DWorld;
