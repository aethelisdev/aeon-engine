// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae-2d-physics` - High-Performance 2D Physics Simulation Subsystem for Aeon Engine.
//!
//! Provides Rapier2D-powered rigid body dynamics, collision detection, and spatial queries.
//! Pure ECS physics components live in [`ae_plugin_api`] (single source of truth).

pub mod determinism;
pub mod snapshot;
pub mod world;

#[cfg(test)]
mod spikes;
#[cfg(test)]
mod tests;

pub use ae_plugin_api::{
    BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
    ConstantForce2D, Effector2D, InterpolationMode2D, Joint2D, JointKind2D, Physics2DSettings,
    PhysicsMaterial2DAsset, RigidBody2D, RigidBodyType2D, Velocity2D,
};
pub use determinism::{DeterminismProfile2D, build_determinism_profile};
pub use snapshot::{
    RapierWorldSnapshot2D, Snapshot2DError, capture_rapier_snapshot, restore_rapier_snapshot,
};
pub use world::Physics2DWorld;
