// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` 2D physics read cache, deterministic slot token allocator,
//! and write-through shadow composition helpers (`0` steady-state heap allocations).

use super::shadow::Physics2DWriteShadow;
use super::types::{
    MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ, Physics2DBodySnapshot,
    Physics2DColliderSnapshot, Physics2DQueryBackend, pack_dynamic_joint_token,
};
use crate::host_bridge::sorted_table::{sorted_get, sorted_upsert};
use std::fmt;
use std::sync::Arc;

/// Resolves an entity's effective 2D physics snapshot by layering per-lane `shadow`
/// over the shared frame [`Physics2DReadCache`].
#[must_use]
pub fn resolve_body_snapshot(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<Physics2DBodySnapshot> {
    let base = cache.and_then(|c| c.snapshot(entity_bits));
    let overlay = shadow.and_then(|s| s.get(entity_bits));
    match (base, overlay) {
        (Some(b), Some(ov)) => Some(ov.merge_into(b)),
        (Some(b), None) => Some(b),
        (None, Some(ov)) => Some(ov.merge_into(Physics2DBodySnapshot::default())),
        (None, None) => None,
    }
}

/// Resolves effective [`Physics2DColliderSnapshot`] for `entity_bits`, honoring intra-tick `shadow`.
#[must_use]
pub fn resolve_collider_snapshot(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<Physics2DColliderSnapshot> {
    let base = cache.and_then(|c| c.collider(entity_bits));
    let overlay = shadow.and_then(|s| s.collider(entity_bits));
    match (base, overlay) {
        (Some(b), Some(ov)) => Some(ov.merge_into(b)),
        (Some(b), None) => Some(b),
        (None, Some(ov)) if cache.is_none() => {
            Some(ov.merge_into(Physics2DColliderSnapshot::default()))
        }
        _ => None,
    }
}

/// Resolves effective `Collider2D.enabled` for `entity_bits`, honoring intra-tick `shadow` writes.
#[must_use]
pub fn resolve_collider_enabled(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<bool> {
    if let Some(ov) = shadow.and_then(|s| s.collider_enabled(entity_bits)) {
        return Some(ov);
    }
    cache.and_then(|c| c.collider_enabled(entity_bits))
}

/// Resolves effective parametric collider full planar `[width, height]` extents for `entity_bits`.
#[must_use]
pub fn resolve_collider_size(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<[f32; 2]> {
    resolve_collider_snapshot(entity_bits, cache, shadow).and_then(|c| c.size)
}

/// Resolves effective `Collider2D.offset` `[x, y]` for `entity_bits`, honoring intra-tick `shadow`.
#[must_use]
pub fn resolve_collider_offset(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<[f32; 2]> {
    resolve_collider_snapshot(entity_bits, cache, shadow).map(|c| c.offset)
}

/// Resolves effective `RigidBody2D.gravity_scale` for `entity_bits`, honoring intra-tick `shadow`.
#[must_use]
pub fn resolve_gravity_scale(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<f32> {
    resolve_body_snapshot(entity_bits, cache, shadow)
        .filter(|s| s.has_rigid_body)
        .map(|s| s.gravity_scale)
}

/// Resolves whether `(owner_bits, slot_token)` is alive, layering per-lane attaches/detaches
/// over `cache.live_dynamic_joints`.
#[must_use]
pub fn resolve_joint_alive(
    owner_bits: u64,
    slot_token: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> bool {
    if slot_token == 0 {
        return false;
    }
    if let Some(ov) = shadow.and_then(|s| s.dynamic_joint_override(owner_bits, slot_token)) {
        return ov;
    }
    cache.is_some_and(|c| c.is_dynamic_joint_alive(owner_bits, slot_token))
}

/// Allocates a collision-free deterministic 60-bit dynamic joint `slot_token` at script call time,
/// reading live tokens from `cache` + `shadow` so flush never alters or shifts the returned token.
///
/// Returns `0` when validation fails (`owner == target`, target lacks `RigidBody2D` when
/// `target_bits != 0`, `lane_idx >= 2^20`, or all `2^16` slots for this lane are exhausted).
#[must_use]
pub fn allocate_dynamic_joint_token(
    owner_bits: u64,
    target_bits: u64,
    lane_idx: u32,
    cache: Option<&Physics2DReadCache>,
    shadow: &mut Physics2DWriteShadow,
) -> u64 {
    let Some(c) = cache else {
        return 0;
    };
    let Some(owner_snap) = c.snapshot(owner_bits) else {
        return 0;
    };
    if !owner_snap.has_rigid_body {
        return 0;
    }
    if target_bits != 0 {
        if target_bits == owner_bits {
            return 0;
        }
        let Some(target_snap) = c.snapshot(target_bits) else {
            return 0;
        };
        if !target_snap.has_rigid_body {
            return 0;
        }
    }
    if lane_idx > MAX_DYNAMIC_JOINT_LANE {
        return 0;
    }

    let epoch = c.dynamic_joint_epoch();
    let start_seq = shadow.next_dynamic_joint_seq();
    for seq in start_seq..=MAX_DYNAMIC_JOINT_SEQ {
        let Some(token) = pack_dynamic_joint_token(epoch, lane_idx, seq) else {
            return 0;
        };
        let collides = c.epoch_wrapped()
            && (c.is_dynamic_joint_alive(owner_bits, token)
                || shadow.dynamic_joint_override(owner_bits, token) == Some(true));
        if !collides {
            shadow.advance_dynamic_joint_seq(seq.saturating_add(1));
            return token;
        }
    }
    0
}

/// Lock-free `Sync` 2D physics read cache stored in [`crate::ExtensionReadRegistry`].
///
/// Backed by capacity-retaining sorted `Vec` tables (`0` steady-state heap allocations per tick)
/// with deterministic binary-search lookups.
pub struct Physics2DReadCache {
    bodies: Vec<(u64, Physics2DBodySnapshot)>,
    colliders: Vec<(u64, Physics2DColliderSnapshot)>,
    live_dynamic_joints: Vec<(u64, u64)>,
    dynamic_joint_epoch: u32,
    epoch_wrapped: bool,
    query_backend: Option<Arc<dyn Physics2DQueryBackend>>,
}

impl Default for Physics2DReadCache {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Physics2DReadCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Physics2DReadCache")
            .field("body_count", &self.bodies.len())
            .field("collider_count", &self.colliders.len())
            .field("dynamic_joint_count", &self.live_dynamic_joints.len())
            .field("dynamic_joint_epoch", &self.dynamic_joint_epoch)
            .field("epoch_wrapped", &self.epoch_wrapped)
            .field("has_query_backend", &self.query_backend.is_some())
            .finish()
    }
}

impl Physics2DReadCache {
    /// Creates an empty [`Physics2DReadCache`] starting at `dynamic_joint_epoch = 1`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bodies: Vec::new(),
            colliders: Vec::new(),
            live_dynamic_joints: Vec::new(),
            dynamic_joint_epoch: 1,
            epoch_wrapped: false,
            query_backend: None,
        }
    }

    /// Clears cached body, collider, and dynamic-joint tables while retaining `Vec` capacity.
    pub fn clear_bodies(&mut self) {
        self.bodies.clear();
        self.colliders.clear();
        self.live_dynamic_joints.clear();
        self.dynamic_joint_epoch = 1;
        self.epoch_wrapped = false;
    }

    /// Appends a snapshot during batch construction; call [`Self::finish_populate`] when done,
    /// or use [`Self::insert_snapshot`] for single sorted insertions.
    pub fn push_snapshot_unsorted(&mut self, entity_bits: u64, snapshot: Physics2DBodySnapshot) {
        self.bodies.push((entity_bits, snapshot));
    }

    /// Appends a full collider snapshot during batch construction before [`Self::finish_populate`].
    pub fn push_collider_unsorted(
        &mut self,
        entity_bits: u64,
        snapshot: Physics2DColliderSnapshot,
    ) {
        self.colliders.push((entity_bits, snapshot));
    }

    /// Appends a collider `enabled` flag during batch construction before [`Self::finish_populate`].
    pub fn push_collider_enabled_unsorted(&mut self, entity_bits: u64, enabled: bool) {
        self.colliders.push((
            entity_bits,
            Physics2DColliderSnapshot {
                enabled,
                ..Physics2DColliderSnapshot::default()
            },
        ));
    }

    /// Appends a live dynamic joint pair `(owner_bits, slot_token)` before [`Self::finish_populate`].
    pub fn push_dynamic_joint_unsorted(&mut self, owner_bits: u64, slot_token: u64) {
        self.live_dynamic_joints.push((owner_bits, slot_token));
    }

    /// Finalizes unsorted batch pushes into canonical binary-searchable sorted order.
    pub fn finish_populate(&mut self) {
        self.bodies.sort_unstable_by_key(|(k, _)| *k);
        self.bodies.dedup_by_key(|(k, _)| *k);
        self.colliders.sort_unstable_by_key(|(k, _)| *k);
        self.colliders.dedup_by_key(|(k, _)| *k);
        self.live_dynamic_joints.sort_unstable();
        self.live_dynamic_joints.dedup();
    }

    /// Sets the authoritative dynamic joint epoch and wraparound flag from `JointSystem2D`.
    pub fn set_dynamic_joint_epoch(&mut self, epoch: u32, epoch_wrapped: bool) {
        self.dynamic_joint_epoch = epoch.max(1);
        self.epoch_wrapped = epoch_wrapped;
    }

    /// Returns the current authoritative 24-bit dynamic joint epoch (`>= 1`).
    #[must_use]
    pub const fn dynamic_joint_epoch(&self) -> u32 {
        self.dynamic_joint_epoch
    }

    /// Returns `true` when `JointSystem2D` has wrapped its 24-bit epoch counter.
    #[must_use]
    pub const fn epoch_wrapped(&self) -> bool {
        self.epoch_wrapped
    }

    /// Inserts or replaces an authoritative snapshot for `entity_bits` while keeping sort order.
    pub fn insert_snapshot(&mut self, entity_bits: u64, snapshot: Physics2DBodySnapshot) {
        sorted_upsert(&mut self.bodies, entity_bits, snapshot);
    }

    /// Inserts or replaces a full collider snapshot for `entity_bits` while keeping sort order.
    pub fn insert_collider(&mut self, entity_bits: u64, snapshot: Physics2DColliderSnapshot) {
        sorted_upsert(&mut self.colliders, entity_bits, snapshot);
    }

    /// Inserts or replaces collider enabled status for `entity_bits` while keeping sort order.
    pub fn insert_collider_enabled(&mut self, entity_bits: u64, enabled: bool) {
        let mut snap = self.collider(entity_bits).unwrap_or_default();
        snap.enabled = enabled;
        sorted_upsert(&mut self.colliders, entity_bits, snap);
    }

    /// Inserts a live dynamic joint record `(owner_bits, slot_token)` while keeping sort order.
    pub fn insert_live_dynamic_joint(&mut self, owner_bits: u64, slot_token: u64) {
        let key = (owner_bits, slot_token);
        if let Err(idx) = self.live_dynamic_joints.binary_search(&key) {
            self.live_dynamic_joints.insert(idx, key);
        }
    }

    /// Returns cached body snapshot for `entity_bits`, if tracked in `Mode2D`.
    #[must_use]
    pub fn snapshot(&self, entity_bits: u64) -> Option<Physics2DBodySnapshot> {
        sorted_get(&self.bodies, &entity_bits)
    }

    /// Returns cached full collider snapshot for `entity_bits`, if tracked.
    #[must_use]
    pub fn collider(&self, entity_bits: u64) -> Option<Physics2DColliderSnapshot> {
        sorted_get(&self.colliders, &entity_bits)
    }

    /// Returns cached `Collider2D.enabled` value for `entity_bits`, if tracked.
    #[must_use]
    pub fn collider_enabled(&self, entity_bits: u64) -> Option<bool> {
        self.collider(entity_bits).map(|c| c.enabled)
    }

    /// Returns `true` when `(owner_bits, slot_token)` is present in authoritative live joints.
    #[must_use]
    pub fn is_dynamic_joint_alive(&self, owner_bits: u64, slot_token: u64) -> bool {
        self.live_dynamic_joints
            .binary_search(&(owner_bits, slot_token))
            .is_ok()
    }

    /// Mounts or clears the temporary live spatial query backend (`Arc` refcount only; zero clones).
    pub fn set_query_backend(&mut self, backend: Option<Arc<dyn Physics2DQueryBackend>>) {
        self.query_backend = backend;
    }

    /// Returns active spatial query backend when running inside `Mode2D` simulation.
    #[must_use]
    pub fn query_backend(&self) -> Option<&dyn Physics2DQueryBackend> {
        self.query_backend.as_deref()
    }
}
