// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binary world snapshot capture and restore for `Physics2DWorld` via `postcard`.

use glam::Vec2;
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::determinism::{DeterminismProfile2D, build_determinism_profile};
use crate::world::Physics2DWorld;

/// Errors raised when capturing or restoring a 2D physics snapshot.
#[derive(Debug, Error)]
pub enum Snapshot2DError {
    /// Serializing snapshot data into `postcard` failed.
    #[error("failed to serialize 2D physics snapshot: {0}")]
    Encode(#[from] postcard::Error),
    /// Snapshot was recorded under a different build determinism profile (`Strict` vs `Fast`).
    #[error("snapshot determinism profile mismatch: expected {expected:?}, got {found:?}")]
    ProfileMismatch {
        /// Active build determinism profile.
        expected: DeterminismProfile2D,
        /// Profile recorded inside the serialized snapshot.
        found: DeterminismProfile2D,
    },
}

/// Authoritative Rapier2D world state serialized together for deterministic restore.
#[derive(Serialize, Deserialize)]
pub struct RapierWorldSnapshot2D {
    /// Build determinism profile active when this snapshot was created.
    pub profile: DeterminismProfile2D,
    /// World gravity X component.
    pub gravity_x: f32,
    /// World gravity Y component.
    pub gravity_y: f32,
    /// All active, sleeping, kinematic, and fixed rigid bodies.
    pub rigid_body_set: RigidBodySet,
    /// All attached and static colliders.
    pub collider_set: ColliderSet,
    /// Solver integration parameters and length unit scale.
    pub integration_parameters: IntegrationParameters,
    /// Island manager tracking awake/sleeping clusters and warmstart state.
    pub island_manager: IslandManager,
    /// Broad-phase BVH acceleration tree.
    pub broad_phase: BroadPhaseBvh,
    /// Narrow-phase manifold store, contact pairs, and warmstart impulses.
    pub narrow_phase: NarrowPhase,
    /// Impulse joints set.
    pub impulse_joint_set: ImpulseJointSet,
    /// Multibody joints set.
    pub multibody_joint_set: MultibodyJointSet,
    /// Soft body set.
    pub soft_body_set: SoftBodySet,
    /// Continuous collision detection solver state.
    pub ccd_solver: CCDSolver,
}

/// Serializes all Rapier2D world sets and solver auxiliary structures into `postcard` bytes.
pub fn capture_rapier_snapshot(world: &Physics2DWorld) -> Result<Vec<u8>, Snapshot2DError> {
    let payload = RapierWorldSnapshot2D {
        profile: build_determinism_profile(),
        gravity_x: world.gravity.x,
        gravity_y: world.gravity.y,
        rigid_body_set: world.rigid_body_set.clone(),
        collider_set: world.collider_set.clone(),
        integration_parameters: world.integration_parameters,
        island_manager: world.island_manager.clone(),
        broad_phase: world.broad_phase.clone(),
        narrow_phase: world.narrow_phase.clone(),
        impulse_joint_set: world.impulse_joint_set.clone(),
        multibody_joint_set: world.multibody_joint_set.clone(),
        soft_body_set: world.soft_body_set.clone(),
        ccd_solver: world.ccd_solver.clone(),
    };
    Ok(postcard::to_allocvec(&payload)?)
}

/// Reconstructs a `Physics2DWorld` from serialized `postcard` bytes, verifying determinism profile parity.
pub fn restore_rapier_snapshot(bytes: &[u8]) -> Result<Physics2DWorld, Snapshot2DError> {
    let payload: RapierWorldSnapshot2D = postcard::from_bytes(bytes)?;
    let expected = build_determinism_profile();
    if payload.profile != expected {
        return Err(Snapshot2DError::ProfileMismatch {
            expected,
            found: payload.profile,
        });
    }

    let mut world = Physics2DWorld::new(Vec2::new(payload.gravity_x, payload.gravity_y));
    world.rigid_body_set = payload.rigid_body_set;
    world.collider_set = payload.collider_set;
    world.integration_parameters = payload.integration_parameters;
    world.island_manager = payload.island_manager;
    world.broad_phase = payload.broad_phase;
    world.narrow_phase = payload.narrow_phase;
    world.impulse_joint_set = payload.impulse_joint_set;
    world.multibody_joint_set = payload.multibody_joint_set;
    world.soft_body_set = payload.soft_body_set;
    world.ccd_solver = payload.ccd_solver;
    // Fresh pipeline has `joint_selection_primed = false` so joint caches re-sync cleanly.
    world.physics_pipeline = PhysicsPipeline::new();
    Ok(world)
}
