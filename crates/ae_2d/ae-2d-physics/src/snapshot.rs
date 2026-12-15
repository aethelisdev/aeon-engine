// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binary world snapshot capture and restore for `Physics2DWorld` via `postcard`.
//!
//! Captures both full Rapier2D solver/broadphase/narrowphase sets and all engine sync tables
//! (`entity↔handle`, `pending_joints`, `pose_tracker`, `scale_cache`, `composite_caches`,
//! `PhysicsHooks2D`, KCC platform states, active contact/trigger sets, and queued commands),
//! enforcing build `DeterminismProfile2D` compatibility before restore.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ae_plugin_api::PHYSICS_2D_LAYER_COUNT;
use glam::Vec2;
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::determinism::{DeterminismProfile2D, build_determinism_profile};
use crate::events::PhysicsEventState2D;
use crate::geometry::composite::CompositeGridCache2D;
use crate::geometry::shapes::ShapeScaleCache2D;
use crate::hooks::PhysicsHooks2D;
use crate::joints::JointSystem2D;
use crate::kcc::KccPlatformState2D;
use crate::sync::commands::PhysicsCommand2D;
use crate::sync::pose_tracker::VisualPoseTracker2D;
use crate::sync::state::{
    ColliderMeta2D, EcsSyncState2D, PendingJointEntry2D, ResolvedJointLink2D, SavedMassGuard2D,
};
use crate::world::Physics2DWorld;

/// Errors raised when capturing or restoring a 2D physics snapshot.
#[derive(Debug, Error)]
pub enum Snapshot2DError {
    /// Serializing or deserializing snapshot data via `postcard` failed.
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

/// Authoritative Rapier2D world sets serialized together for deterministic restore.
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

/// Engine-owned synchronization, hook, joint, KCC, and active contact/trigger tables.
#[derive(Serialize, Deserialize)]
pub struct EngineSyncSnapshot2D {
    pub entity_to_body: BTreeMap<u64, RigidBodyHandle>,
    pub body_to_entity: BTreeMap<(u32, u32), u64>,
    pub entity_to_collider: BTreeMap<u64, ColliderMeta2D>,
    pub collider_to_entity: BTreeMap<(u32, u32), u64>,
    pub composite_caches: BTreeMap<u64, CompositeGridCache2D>,
    pub scale_cache: ShapeScaleCache2D,
    pub pose_tracker: VisualPoseTracker2D,
    pub shear_warned_entities: BTreeSet<u64>,
    pub pending_joints: BTreeMap<u64, PendingJointEntry2D>,
    pub resolved_joints: BTreeMap<u64, ResolvedJointLink2D>,
    pub joints: JointSystem2D,
    pub last_layer_matrix: Option<[u32; PHYSICS_2D_LAYER_COUNT]>,
    pub command_queue: VecDeque<PhysicsCommand2D>,
    pub teleport_count: u64,
    pub kcc_platform_states: BTreeMap<u64, KccPlatformState2D>,
    pub events: PhysicsEventState2D,
    pub hooks: PhysicsHooks2D,
    pub disabled_mass_guards: Vec<(u64, SavedMassGuard2D)>,
    pub authored_additional_mprops: Vec<(u64, SavedMassGuard2D)>,
    pub bodies_with_mass_override: Vec<u64>,
    pub invalidated_passive_entities: Vec<u64>,
    pub ecs_stay_collision_entities: Vec<u64>,
    pub ecs_stay_trigger_entities: Vec<u64>,
    pub script_stay_collision_entities: Vec<u64>,
    pub script_stay_trigger_entities: Vec<u64>,
}

/// Complete serializable 2D physics world snapshot uniting Rapier solver state and engine tables.
#[derive(Serialize, Deserialize)]
pub struct PhysicsWorldSnapshot2D {
    /// Core Rapier2D simulation sets and determinism header.
    pub rapier: RapierWorldSnapshot2D,
    /// Engine-level ECS bindings, pending joints, hooks, pose/scale caches, and KCC/event state.
    pub engine: EngineSyncSnapshot2D,
}

impl RapierWorldSnapshot2D {
    fn from_world(world: &Physics2DWorld) -> Self {
        Self {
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
        }
    }

    fn apply_into_fresh_world(self) -> Result<Physics2DWorld, Snapshot2DError> {
        let expected = build_determinism_profile();
        if self.profile != expected {
            return Err(Snapshot2DError::ProfileMismatch {
                expected,
                found: self.profile,
            });
        }

        let mut world = Physics2DWorld::new(Vec2::new(self.gravity_x, self.gravity_y));
        world.rigid_body_set = self.rigid_body_set;
        world.collider_set = self.collider_set;
        world.integration_parameters = self.integration_parameters;
        world.island_manager = self.island_manager;
        world.broad_phase = self.broad_phase;
        world.narrow_phase = self.narrow_phase;
        world.impulse_joint_set = self.impulse_joint_set;
        world.multibody_joint_set = self.multibody_joint_set;
        world.soft_body_set = self.soft_body_set;
        world.ccd_solver = self.ccd_solver;
        world.physics_pipeline = PhysicsPipeline::new();
        Ok(world)
    }
}

/// Serializes all Rapier2D world sets and solver auxiliary structures into `postcard` bytes.
pub fn capture_rapier_snapshot(world: &Physics2DWorld) -> Result<Vec<u8>, Snapshot2DError> {
    let payload = RapierWorldSnapshot2D::from_world(world);
    Ok(postcard::to_allocvec(&payload)?)
}

/// Reconstructs a `Physics2DWorld` from serialized Rapier-only `postcard` bytes.
pub fn restore_rapier_snapshot(bytes: &[u8]) -> Result<Physics2DWorld, Snapshot2DError> {
    let payload: RapierWorldSnapshot2D = postcard::from_bytes(bytes)?;
    payload.apply_into_fresh_world()
}

/// Serializes complete `Physics2DWorld` state (Rapier sets + engine sync tables, hooks, KCC,
/// pending joints, active event tracking, and pose/scale caches) into `postcard` bytes.
pub fn capture_world_snapshot(world: &Physics2DWorld) -> Result<Vec<u8>, Snapshot2DError> {
    let payload = PhysicsWorldSnapshot2D {
        rapier: RapierWorldSnapshot2D::from_world(world),
        engine: EngineSyncSnapshot2D {
            entity_to_body: world.ecs_sync.entity_to_body.clone(),
            body_to_entity: world.ecs_sync.body_to_entity.clone(),
            entity_to_collider: world.ecs_sync.entity_to_collider.clone(),
            collider_to_entity: world.ecs_sync.collider_to_entity.clone(),
            composite_caches: world.ecs_sync.composite_caches.clone(),
            scale_cache: world.ecs_sync.scale_cache.clone(),
            pose_tracker: world.ecs_sync.pose_tracker.clone(),
            shear_warned_entities: world.ecs_sync.shear_warned_entities.clone(),
            pending_joints: world.ecs_sync.pending_joints.clone(),
            resolved_joints: world.ecs_sync.resolved_joints.clone(),
            joints: world.ecs_sync.joints.clone(),
            last_layer_matrix: world.ecs_sync.last_layer_matrix,
            command_queue: world.ecs_sync.command_queue.clone(),
            teleport_count: world.ecs_sync.teleport_count,
            kcc_platform_states: world.ecs_sync.kcc_platform_states.clone(),
            events: world.ecs_sync.events.clone(),
            hooks: world.hooks.clone(),
            disabled_mass_guards: world.ecs_sync.disabled_mass_guards.clone(),
            authored_additional_mprops: world.ecs_sync.authored_additional_mprops.clone(),
            bodies_with_mass_override: world.ecs_sync.bodies_with_mass_override.clone(),
            invalidated_passive_entities: world.ecs_sync.invalidated_passive_entities.clone(),
            ecs_stay_collision_entities: world.ecs_sync.ecs_stay_collision_entities.clone(),
            ecs_stay_trigger_entities: world.ecs_sync.ecs_stay_trigger_entities.clone(),
            script_stay_collision_entities: world.ecs_sync.script_stay_collision_entities.clone(),
            script_stay_trigger_entities: world.ecs_sync.script_stay_trigger_entities.clone(),
        },
    };
    Ok(postcard::to_allocvec(&payload)?)
}

/// Reconstructs a complete `Physics2DWorld` from serialized `PhysicsWorldSnapshot2D` bytes,
/// verifying determinism profile compatibility.
pub fn restore_world_snapshot(bytes: &[u8]) -> Result<Physics2DWorld, Snapshot2DError> {
    let payload: PhysicsWorldSnapshot2D = postcard::from_bytes(bytes)?;
    let mut world = payload.rapier.apply_into_fresh_world()?;
    world.hooks = payload.engine.hooks;
    world.ecs_sync = EcsSyncState2D {
        entity_to_body: payload.engine.entity_to_body,
        body_to_entity: payload.engine.body_to_entity,
        entity_to_collider: payload.engine.entity_to_collider,
        collider_to_entity: payload.engine.collider_to_entity,
        composite_caches: payload.engine.composite_caches,
        scale_cache: payload.engine.scale_cache,
        pose_tracker: payload.engine.pose_tracker,
        shear_warned_entities: payload.engine.shear_warned_entities,
        pending_joints: payload.engine.pending_joints,
        resolved_joints: payload.engine.resolved_joints,
        joints: payload.engine.joints,
        last_layer_matrix: payload.engine.last_layer_matrix,
        command_queue: payload.engine.command_queue,
        teleport_count: payload.engine.teleport_count,
        kcc_platform_states: payload.engine.kcc_platform_states,
        events: payload.engine.events,
        disabled_mass_guards: payload.engine.disabled_mass_guards,
        authored_additional_mprops: payload.engine.authored_additional_mprops,
        bodies_with_mass_override: payload.engine.bodies_with_mass_override,
        invalidated_passive_entities: payload.engine.invalidated_passive_entities,
        ecs_stay_collision_entities: payload.engine.ecs_stay_collision_entities,
        ecs_stay_trigger_entities: payload.engine.ecs_stay_trigger_entities,
        script_stay_collision_entities: payload.engine.script_stay_collision_entities,
        script_stay_trigger_entities: payload.engine.script_stay_trigger_entities,
        scratch_to_remove: Vec::new(),
        scratch_moved_colliders: Vec::new(),
        scratch_guid_map: BTreeMap::new(),
        scratch_children_queue: Vec::new(),
    };
    Ok(world)
}

impl Physics2DWorld {
    /// Captures a complete `postcard`-encoded snapshot of this world (`Rapier` + engine state).
    pub fn capture_snapshot(&self) -> Result<Vec<u8>, Snapshot2DError> {
        capture_world_snapshot(self)
    }

    /// Restores a complete `Physics2DWorld` from `postcard` bytes created by [`Self::capture_snapshot`].
    pub fn restore_snapshot(bytes: &[u8]) -> Result<Self, Snapshot2DError> {
        restore_world_snapshot(bytes)
    }
}
