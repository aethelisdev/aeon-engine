// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Retained ECS-to-Rapier mapping tables, pending joint queues, and scratch allocations for `Physics2DWorld`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ae_ecs::Entity;
use ae_plugin_api::{EntityGuid, PHYSICS_2D_LAYER_COUNT};
use glam::Vec2;
use rapier2d::prelude::{ColliderHandle, MassProperties, RigidBodyHandle};
use serde::{Deserialize, Serialize};

use crate::events::PhysicsEventState2D;
use crate::geometry::composite::CompositeGridCache2D;
use crate::geometry::shapes::ShapeScaleCache2D;
use crate::joints::JointSystem2D;
use crate::kcc::KccPlatformState2D;
use crate::sync::commands::PhysicsCommand2D;
use crate::sync::materials::MaterialBinding2D;
use crate::sync::pose_tracker::{Pose2Bits, VisualPoseTracker2D};

/// Saved pre-disable mass properties preventing mid-air body freezing when all colliders turn off.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedMassGuard2D {
    /// Local-space center of mass preserved while active colliders are disabled.
    pub com: [f32; 2],
    /// Linear mass scalar in kilograms (`>= 0.0`).
    pub mass: f32,
    /// Planar Z principal angular inertia (`>= 0.0`).
    pub inertia: f32,
}

impl SavedMassGuard2D {
    /// Captures a serializable mass-guard record from Rapier [`MassProperties`].
    #[must_use]
    pub fn from_rapier(props: &MassProperties) -> Self {
        Self {
            com: [props.local_com.x, props.local_com.y],
            mass: props.mass(),
            inertia: props.principal_inertia(),
        }
    }

    /// Converts this record back into Rapier [`MassProperties`].
    #[must_use]
    pub fn to_rapier(self) -> MassProperties {
        MassProperties::new(Vec2::new(self.com[0], self.com[1]), self.mass, self.inertia)
    }
}

/// Inserts `key` into a capacity-preserving sorted `u64` list without duplicates.
pub fn sorted_vec_insert_key(vec: &mut Vec<u64>, key: u64) {
    if let Err(idx) = vec.binary_search(&key) {
        vec.insert(idx, key);
    }
}

/// Returns `true` when `key` exists in a sorted `u64` slice.
#[must_use]
pub fn sorted_vec_contains(vec: &[u64], key: u64) -> bool {
    vec.binary_search(&key).is_ok()
}

/// Removes `key` from a sorted `u64` list if present.
pub fn sorted_vec_remove_key(vec: &mut Vec<u64>, key: u64) {
    if let Ok(idx) = vec.binary_search(&key) {
        vec.remove(idx);
    }
}

/// Upserts `(key, val)` inside a capacity-preserving sorted vector keyed by `u64`.
pub fn sorted_map_upsert<T>(vec: &mut Vec<(u64, T)>, key: u64, val: T) {
    match vec.binary_search_by_key(&key, |&(k, _)| k) {
        Ok(idx) => vec[idx].1 = val,
        Err(idx) => vec.insert(idx, (key, val)),
    }
}

/// Reads a `Copy` value by `key` from a sorted vector.
#[must_use]
pub fn sorted_map_get<T: Copy>(vec: &[(u64, T)], key: u64) -> Option<T> {
    vec.binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .map(|idx| vec[idx].1)
}

/// Removes `key` from a sorted key-value vector, returning its previous value if present.
pub fn sorted_map_remove<T>(vec: &mut Vec<(u64, T)>, key: u64) -> Option<T> {
    vec.binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .map(|idx| vec.remove(idx).1)
}

/// Per-collider metadata retained across frames for dirty checking and cleanup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderMeta2D {
    /// Active Rapier collider handle.
    pub handle: ColliderHandle,
    /// Packed `Entity::to_bits().get()` of the owning rigid body, or `None` if standalone static.
    pub parent_body_entity_bits: Option<u64>,
    /// Deterministic structural digest of [`ae_plugin_api::ColliderShape2D`].
    pub shape_digest: u64,
    /// Last applied material asset/override binding.
    pub material_binding: MaterialBinding2D,
    /// Last applied collision layer index (`0..32`).
    pub layer: u8,
    /// Last applied collision filter override.
    pub filter_override: Option<u32>,
    /// Last relative pose wrt parent body (or world pose if static).
    pub last_local_pose: Pose2Bits,
}

/// Deferred joint waiting for its target `EntityGuid` or rigid body to appear in ECS sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingJointEntry2D {
    /// Owning entity packed 64-bit ID (`Entity::to_bits().get()`).
    pub entity_bits: u64,
    /// Owning entity persistent GUID, if attached.
    pub entity_guid: Option<EntityGuid>,
    /// Target entity persistent GUID awaited for resolution.
    pub target_guid: EntityGuid,
}

/// Resolved rigid body endpoint handles backing a live [`ae_plugin_api::Joint2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedJointLink2D {
    /// Primary rigid body handle belonging to the joint owner entity.
    pub body_a: RigidBodyHandle,
    /// Connected rigid body handle, or `None` when bound to the world sentinel anchor.
    pub body_b: Option<RigidBodyHandle>,
}

/// Cohesive retained synchronization state owned by [`crate::Physics2DWorld`].
#[derive(Default, Clone)]
pub struct EcsSyncState2D {
    /// ECS entity (`Entity::to_bits().get()`) -> Rapier rigid body handle.
    pub entity_to_body: BTreeMap<u64, RigidBodyHandle>,
    /// Rapier rigid body handle raw `(index, generation)` -> ECS entity (`Entity::to_bits().get()`).
    pub body_to_entity: BTreeMap<(u32, u32), u64>,
    /// ECS collider entity (`Entity::to_bits().get()`) -> single-shape collider metadata.
    pub entity_to_collider: BTreeMap<u64, ColliderMeta2D>,
    /// Rapier collider handle raw `(index, generation)` -> ECS entity (`Entity::to_bits().get()`).
    pub collider_to_entity: BTreeMap<(u32, u32), u64>,
    /// Chunked incremental `CompositeGrid` caches keyed by collider entity bits.
    pub composite_caches: BTreeMap<u64, CompositeGridCache2D>,
    /// Bitwise world scale cache avoiding redundant shape rebuilds on idle frames.
    pub scale_cache: ShapeScaleCache2D,
    /// Bitwise visual pose & interpolation history preventing false parent/child teleports.
    pub pose_tracker: VisualPoseTracker2D,
    /// Entities already warned about affine shear from rotated non-uniform ancestors.
    pub shear_warned_entities: BTreeSet<u64>,
    /// Joints waiting for either owner or connected `EntityGuid` rigid bodies to spawn.
    pub pending_joints: BTreeMap<u64, PendingJointEntry2D>,
    /// Joints whose rigid body endpoints have been resolved cleanly.
    pub resolved_joints: BTreeMap<u64, ResolvedJointLink2D>,
    /// Materialized Rapier2D impulse joints, sentinel anchor, and break events.
    pub joints: JointSystem2D,
    /// Snapshot of the last applied global 32x32 broad-phase layer collision matrix.
    pub last_layer_matrix: Option<[u32; PHYSICS_2D_LAYER_COUNT]>,
    /// FIFO command queue consumed deterministically before physics steps.
    pub command_queue: VecDeque<PhysicsCommand2D>,
    /// Cumulative external teleports detected via bitwise mismatch (diagnostic & test metric).
    pub teleport_count: u64,
    /// Retained grounded platform pose states per active KCC entity (`entity_bits`).
    pub kcc_platform_states: BTreeMap<u64, KccPlatformState2D>,
    /// Retained contact/trigger pairs and drained 2D collision/trigger event buffers.
    pub events: PhysicsEventState2D,
    /// Temporary mass guards preserving dynamic body mass when all attached colliders are disabled.
    pub disabled_mass_guards: Vec<(u64, SavedMassGuard2D)>,
    /// Last authored `RigidBody2D` additional mass properties per rigid body (`entity_bits`).
    pub authored_additional_mprops: Vec<(u64, SavedMassGuard2D)>,
    /// Sorted entity list of bodies carrying an explicit `RigidBody2D::mass_override`.
    pub bodies_with_mass_override: Vec<u64>,
    /// Sorted entity list whose active pairs must be invalidated instead of passive-sleep retained.
    pub invalidated_passive_entities: Vec<u64>,
    /// Sorted ECS solid collider entity IDs opted into `CollisionStay2D`.
    pub ecs_stay_collision_entities: Vec<u64>,
    /// Sorted ECS sensor collider entity IDs opted into `TriggerStay2D`.
    pub ecs_stay_trigger_entities: Vec<u64>,
    /// Sorted script-subscribed solid entity IDs requiring `CollisionStay2D`.
    pub script_stay_collision_entities: Vec<u64>,
    /// Sorted script-subscribed trigger entity IDs requiring `TriggerStay2D`.
    pub script_stay_trigger_entities: Vec<u64>,
    /// Reusable scratch buffer for despawned entity cleanup.
    pub(crate) scratch_to_remove: Vec<u64>,
    /// Reusable scratch buffer for colliders needing same-frame BVH AABB sync.
    pub(crate) scratch_moved_colliders: Vec<ColliderHandle>,
    /// Reusable scratch lookup mapping `EntityGuid` -> packed ECS `entity_bits`.
    pub(crate) scratch_guid_map: BTreeMap<EntityGuid, u64>,
    /// Reusable scratch list of descendant entities updated during transform write-back.
    pub(crate) scratch_children_queue: Vec<Entity>,
}

impl EcsSyncState2D {
    /// Looks up the Rapier rigid body handle mapped to packed `entity_bits`.
    #[must_use]
    pub fn body_handle(&self, entity_bits: u64) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity_bits).copied()
    }

    /// Looks up the primary Rapier collider handle mapped to packed `entity_bits`.
    #[must_use]
    pub fn collider_handle(&self, entity_bits: u64) -> Option<ColliderHandle> {
        self.entity_to_collider
            .get(&entity_bits)
            .map(|meta| meta.handle)
    }

    /// Enqueues a [`PhysicsCommand2D`] onto the FIFO queue for pre-step execution.
    pub fn enqueue_command(&mut self, command: PhysicsCommand2D) {
        self.command_queue.push_back(command);
    }

    /// Returns `true` when either collider/body endpoint opted into `Stay` emission for `is_sensor`.
    #[must_use]
    pub fn is_stay_pair_subscribed(
        &self,
        ent_a_bits: u64,
        body_a_bits: Option<u64>,
        ent_b_bits: u64,
        body_b_bits: Option<u64>,
        is_sensor: bool,
    ) -> bool {
        let (ecs_list, script_list) = if is_sensor {
            (
                &self.ecs_stay_trigger_entities,
                &self.script_stay_trigger_entities,
            )
        } else {
            (
                &self.ecs_stay_collision_entities,
                &self.script_stay_collision_entities,
            )
        };
        let check = |bits: u64| {
            sorted_vec_contains(ecs_list, bits) || sorted_vec_contains(script_list, bits)
        };
        check(ent_a_bits)
            || check(ent_b_bits)
            || body_a_bits.is_some_and(check)
            || body_b_bits.is_some_and(check)
    }

    /// Replaces script-side `Stay` entity subscriptions (sorted in place, retaining capacity).
    pub fn set_script_stay_subscriptions(&mut self, collision_bits: &[u64], trigger_bits: &[u64]) {
        self.script_stay_collision_entities.clear();
        self.script_stay_collision_entities
            .extend_from_slice(collision_bits);
        self.script_stay_collision_entities.sort_unstable();
        self.script_stay_collision_entities.dedup();

        self.script_stay_trigger_entities.clear();
        self.script_stay_trigger_entities
            .extend_from_slice(trigger_bits);
        self.script_stay_trigger_entities.sort_unstable();
        self.script_stay_trigger_entities.dedup();
    }

    /// Clears all retained ECS-physics mappings, caches, pending joints, and command queues.
    pub fn clear(&mut self) {
        self.entity_to_body.clear();
        self.body_to_entity.clear();
        self.entity_to_collider.clear();
        self.collider_to_entity.clear();
        self.composite_caches.clear();
        self.scale_cache.clear();
        self.pose_tracker.clear();
        self.shear_warned_entities.clear();
        self.pending_joints.clear();
        self.resolved_joints.clear();
        self.joints.clear();
        self.last_layer_matrix = None;
        self.command_queue.clear();
        self.teleport_count = 0;
        self.kcc_platform_states.clear();
        self.events.clear();
        self.disabled_mass_guards.clear();
        self.authored_additional_mprops.clear();
        self.bodies_with_mass_override.clear();
        self.invalidated_passive_entities.clear();
        self.ecs_stay_collision_entities.clear();
        self.ecs_stay_trigger_entities.clear();
        self.script_stay_collision_entities.clear();
        self.script_stay_trigger_entities.clear();
        self.scratch_to_remove.clear();
        self.scratch_moved_colliders.clear();
        self.scratch_guid_map.clear();
        self.scratch_children_queue.clear();
    }
}
