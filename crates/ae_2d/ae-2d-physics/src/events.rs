// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic two-sided opt-in 2D collision, force, and sensor trigger event extraction.

use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;

use ae_ecs::Entity;
use ae_plugin_api::{
    CollisionEnter2D, CollisionExit2D, CollisionManifoldEvent2D, CollisionStay2D, ContactForce2D,
    ContactPoint2D, DynamicEventBus, JointBroken2D, PairEvent2D, TriggerEnter2D, TriggerExit2D,
    TriggerStay2D,
};
use glam::Vec2;
use rapier2d::prelude::{
    ActiveEvents, Collider, ColliderHandle, ColliderSet, CollisionEvent, ContactForceEvent,
    ContactPair, NarrowPhase, RigidBody, RigidBodyHandle, RigidBodySet,
};
use serde::{Deserialize, Serialize};

use crate::hooks::normalize_collider_pair;
use crate::sync::state::{EcsSyncState2D, sorted_vec_contains};

/// Generational contact/trigger pair identifier sorted canonically by `(index, generation)`.
pub type RawColliderPairKey2D = ((u32, u32), (u32, u32));

/// Retained active contact/trigger tracking sets and drained per-step 2D physics events.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhysicsEventState2D {
    /// Solid opted-in pairs currently experiencing active solved contact.
    pub active_solid_contacts: BTreeSet<RawColliderPairKey2D>,
    /// Active sensor trigger pairs currently intersecting.
    pub active_sensor_overlaps: BTreeSet<RawColliderPairKey2D>,
    /// Buffered [`CollisionEnter2D`] events awaiting drain.
    #[serde(skip)]
    pub collision_enter: Vec<CollisionEnter2D>,
    /// Buffered [`CollisionStay2D`] events awaiting drain.
    #[serde(skip)]
    pub collision_stay: Vec<CollisionStay2D>,
    /// Buffered [`CollisionExit2D`] events awaiting drain.
    #[serde(skip)]
    pub collision_exit: Vec<CollisionExit2D>,
    /// Buffered [`ContactForce2D`] threshold events awaiting drain.
    #[serde(skip)]
    pub contact_forces: Vec<ContactForce2D>,
    /// Buffered [`TriggerEnter2D`] events awaiting drain.
    #[serde(skip)]
    pub trigger_enter: Vec<TriggerEnter2D>,
    /// Buffered [`TriggerStay2D`] events awaiting drain.
    #[serde(skip)]
    pub trigger_stay: Vec<TriggerStay2D>,
    /// Buffered [`TriggerExit2D`] events awaiting drain.
    #[serde(skip)]
    pub trigger_exit: Vec<TriggerExit2D>,
}

/// Snapshot of drained 2D physics step events including joint ruptures.
#[derive(Debug, Clone, Default)]
pub struct Physics2DEventBatch {
    pub collision_enter: Vec<CollisionEnter2D>,
    pub collision_stay: Vec<CollisionStay2D>,
    pub collision_exit: Vec<CollisionExit2D>,
    pub contact_forces: Vec<ContactForce2D>,
    pub trigger_enter: Vec<TriggerEnter2D>,
    pub trigger_stay: Vec<TriggerStay2D>,
    pub trigger_exit: Vec<TriggerExit2D>,
    pub joint_broken: Vec<JointBroken2D>,
}

impl PhysicsEventState2D {
    /// Emits `CollisionExit2D` and `TriggerExit2D` for all active pairs referencing `handle`
    /// before removing `handle` from persistent pair tracking (despawn cleanup).
    pub fn emit_despawn_exits_and_remove(
        &mut self,
        collider_set: &ColliderSet,
        collider_to_entity: &std::collections::BTreeMap<(u32, u32), u64>,
        body_to_entity: &std::collections::BTreeMap<(u32, u32), u64>,
        handle: ColliderHandle,
    ) {
        let raw = handle.into_raw_parts();
        let solid_matches: Vec<RawColliderPairKey2D> = self
            .active_solid_contacts
            .iter()
            .copied()
            .filter(|&(a, b)| a == raw || b == raw)
            .collect();
        for key in solid_matches {
            self.active_solid_contacts.remove(&key);
            if let Some(pair_ev) = build_pair_event_from_raw_maps(
                collider_set,
                collider_to_entity,
                body_to_entity,
                key.0,
                key.1,
            ) {
                self.collision_exit.push(CollisionExit2D(pair_ev));
            }
        }
        let sensor_matches: Vec<RawColliderPairKey2D> = self
            .active_sensor_overlaps
            .iter()
            .copied()
            .filter(|&(a, b)| a == raw || b == raw)
            .collect();
        for key in sensor_matches {
            self.active_sensor_overlaps.remove(&key);
            if let Some(pair_ev) = build_pair_event_from_raw_maps(
                collider_set,
                collider_to_entity,
                body_to_entity,
                key.0,
                key.1,
            ) {
                self.trigger_exit.push(TriggerExit2D(pair_ev));
            }
        }
    }

    /// Purges all active contact and sensor overlap pairs referencing `handle`.
    pub fn remove_collider(&mut self, handle: ColliderHandle) {
        let raw = handle.into_raw_parts();
        self.active_solid_contacts
            .retain(|&(a, b)| a != raw && b != raw);
        self.active_sensor_overlaps
            .retain(|&(a, b)| a != raw && b != raw);
    }

    /// Clears both retained active pair sets and all pending event buffers.
    pub fn clear(&mut self) {
        self.active_solid_contacts.clear();
        self.active_sensor_overlaps.clear();
        self.clear_buffered_events();
    }

    /// Clears only the transient event output queues while keeping persistent active contact tracking.
    pub fn clear_buffered_events(&mut self) {
        self.collision_enter.clear();
        self.collision_stay.clear();
        self.collision_exit.clear();
        self.contact_forces.clear();
        self.trigger_enter.clear();
        self.trigger_stay.clear();
        self.trigger_exit.clear();
    }

    /// Returns `true` when all buffered event queues are empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.collision_enter.is_empty()
            && self.collision_stay.is_empty()
            && self.collision_exit.is_empty()
            && self.contact_forces.is_empty()
            && self.trigger_enter.is_empty()
            && self.trigger_stay.is_empty()
            && self.trigger_exit.is_empty()
    }
}

/// Drains all buffered 2D collision, trigger, force, and joint-break events deterministically.
pub(crate) fn drain_event_batch(sync: &mut EcsSyncState2D) -> Physics2DEventBatch {
    let mut batch = Physics2DEventBatch {
        collision_enter: std::mem::take(&mut sync.events.collision_enter),
        collision_stay: std::mem::take(&mut sync.events.collision_stay),
        collision_exit: std::mem::take(&mut sync.events.collision_exit),
        contact_forces: std::mem::take(&mut sync.events.contact_forces),
        trigger_enter: std::mem::take(&mut sync.events.trigger_enter),
        trigger_stay: std::mem::take(&mut sync.events.trigger_stay),
        trigger_exit: std::mem::take(&mut sync.events.trigger_exit),
        joint_broken: std::mem::take(&mut sync.joints.joint_broken_events),
    };
    batch
        .joint_broken
        .sort_by_key(|ev| ev.joint_entity.to_bits().get());
    batch
}

/// Forwards all drained 2D physics and joint-break events into the core [`DynamicEventBus`].
pub(crate) fn forward_events_to_bus(sync: &mut EcsSyncState2D, bus: &mut DynamicEventBus) {
    let batch = drain_event_batch(sync);
    for ev in batch.collision_enter {
        bus.send(ev);
    }
    for ev in batch.collision_stay {
        bus.send(ev);
    }
    for ev in batch.collision_exit {
        bus.send(ev);
    }
    for ev in batch.contact_forces {
        bus.send(ev);
    }
    for ev in batch.trigger_enter {
        bus.send(ev);
    }
    for ev in batch.trigger_stay {
        bus.send(ev);
    }
    for ev in batch.trigger_exit {
        bus.send(ev);
    }
    for ev in batch.joint_broken {
        bus.send(ev);
    }
}

/// Collects solved solid contacts, opt-in collision events, contact force events, and sensor trigger
/// transitions after one physics step (preserving Spike-2 one-way contact suppression).
pub(crate) fn collect_step_events(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    narrow_phase: &NarrowPhase,
    sync: &mut EcsSyncState2D,
    collision_rx: &Receiver<CollisionEvent>,
    force_rx: &Receiver<ContactForceEvent>,
) {
    // Drain raw channel so transient buffered items never accumulate across steps.
    // Spike 2 confirmed one-way platforms clear `solver_contacts` cleanly, so deriving solid
    // events from `pair.has_any_active_contact()` guarantees one-way pass-through suppression.
    while collision_rx.try_recv().is_ok() {}

    let mut staged = PhysicsEventState2D::default();
    collect_solid_events(
        rigid_body_set,
        collider_set,
        narrow_phase,
        sync,
        &mut staged,
    );
    collect_force_events(
        rigid_body_set,
        collider_set,
        narrow_phase,
        sync,
        force_rx,
        &mut staged,
    );
    collect_trigger_events(
        rigid_body_set,
        collider_set,
        narrow_phase,
        sync,
        &mut staged,
    );

    sync.events.active_solid_contacts = staged.active_solid_contacts;
    sync.events.active_sensor_overlaps = staged.active_sensor_overlaps;
    sync.invalidated_passive_entities.clear();
    append_sorted(
        &mut staged.collision_enter,
        &mut sync.events.collision_enter,
        |e| manifold_sort_key(&e.0),
    );
    append_sorted(
        &mut staged.collision_stay,
        &mut sync.events.collision_stay,
        |e| manifold_sort_key(&e.0),
    );
    append_sorted(
        &mut staged.collision_exit,
        &mut sync.events.collision_exit,
        |e| pair_sort_key(&e.0),
    );
    append_sorted(
        &mut staged.contact_forces,
        &mut sync.events.contact_forces,
        |e| manifold_sort_key(&e.manifold),
    );
    append_sorted(
        &mut staged.trigger_enter,
        &mut sync.events.trigger_enter,
        |e| pair_sort_key(&e.0),
    );
    append_sorted(
        &mut staged.trigger_stay,
        &mut sync.events.trigger_stay,
        |e| pair_sort_key(&e.0),
    );
    append_sorted(
        &mut staged.trigger_exit,
        &mut sync.events.trigger_exit,
        |e| pair_sort_key(&e.0),
    );
}

fn collect_solid_events(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    narrow_phase: &NarrowPhase,
    sync: &EcsSyncState2D,
    staged: &mut PhysicsEventState2D,
) {
    for pair in narrow_phase.contact_pairs() {
        let (Some(col1), Some(col2)) = (
            collider_set.get(pair.collider1),
            collider_set.get(pair.collider2),
        ) else {
            continue;
        };
        if !col1.is_enabled() || !col2.is_enabled() || col1.is_sensor() || col2.is_sensor() {
            continue;
        }
        let opted_in = col1
            .active_events()
            .contains(ActiveEvents::COLLISION_EVENTS)
            || col2
                .active_events()
                .contains(ActiveEvents::COLLISION_EVENTS);
        if !opted_in || !pair.has_any_active_contact() {
            continue;
        }
        let Some(manifold) =
            build_collision_manifold_event(rigid_body_set, collider_set, sync, pair)
        else {
            continue;
        };

        let key = normalize_collider_pair(pair.collider1, pair.collider2);
        staged.active_solid_contacts.insert(key);
        if sync.events.active_solid_contacts.contains(&key) {
            let rb_a = col1.parent().and_then(|h| rigid_body_set.get(h));
            let rb_b = col2.parent().and_then(|h| rigid_body_set.get(h));
            let passive_pair = is_passive_or_sleeping(rb_a) && is_passive_or_sleeping(rb_b);
            let subscribed = !passive_pair
                && sync.is_stay_pair_subscribed(
                    manifold.collider_a.to_bits().get(),
                    manifold.body_a.map(|b| b.to_bits().get()),
                    manifold.collider_b.to_bits().get(),
                    manifold.body_b.map(|b| b.to_bits().get()),
                    false,
                );
            if subscribed {
                staged.collision_stay.push(CollisionStay2D(manifold));
            }
        } else {
            staged.collision_enter.push(CollisionEnter2D(manifold));
        }
    }

    let prev_solid: Vec<RawColliderPairKey2D> = sync
        .events
        .active_solid_contacts
        .difference(&staged.active_solid_contacts)
        .copied()
        .collect();
    for key in prev_solid {
        if can_retain_passive_pair(rigid_body_set, collider_set, sync, key, false).is_some() {
            staged.active_solid_contacts.insert(key);
            continue;
        }
        if let Some(pair_ev) = build_pair_event_from_raw(collider_set, sync, key.0, key.1) {
            staged.collision_exit.push(CollisionExit2D(pair_ev));
        }
    }
}

fn collect_force_events(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    narrow_phase: &NarrowPhase,
    sync: &EcsSyncState2D,
    force_rx: &Receiver<ContactForceEvent>,
    staged: &mut PhysicsEventState2D,
) {
    while let Ok(force_ev) = force_rx.try_recv() {
        let Some(pair) = narrow_phase.contact_pair(force_ev.collider1, force_ev.collider2) else {
            continue;
        };
        if !pair.has_any_active_contact() {
            continue;
        }
        let (Some(col1), Some(col2)) = (
            collider_set.get(pair.collider1),
            collider_set.get(pair.collider2),
        ) else {
            continue;
        };
        if col1.is_sensor() || col2.is_sensor() {
            continue;
        }
        let opted_in = col1
            .active_events()
            .contains(ActiveEvents::CONTACT_FORCE_EVENTS)
            || col2
                .active_events()
                .contains(ActiveEvents::CONTACT_FORCE_EVENTS);
        if !opted_in {
            continue;
        }
        if let Some(manifold) =
            build_collision_manifold_event(rigid_body_set, collider_set, sync, pair)
        {
            staged.contact_forces.push(ContactForce2D {
                manifold,
                total_force_magnitude: force_ev.total_force_magnitude,
            });
        }
    }
}

fn collect_trigger_events(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    narrow_phase: &NarrowPhase,
    sync: &EcsSyncState2D,
    staged: &mut PhysicsEventState2D,
) {
    for (h1, h2, intersecting) in narrow_phase.intersection_pairs() {
        if !intersecting {
            continue;
        }
        let (Some(c1), Some(c2)) = (collider_set.get(h1), collider_set.get(h2)) else {
            continue;
        };
        if !c1.is_enabled() || !c2.is_enabled() || (!c1.is_sensor() && !c2.is_sensor()) {
            continue;
        }
        let key = normalize_collider_pair(h1, h2);
        let Some(pair_ev) = build_pair_event_from_raw(collider_set, sync, key.0, key.1) else {
            continue;
        };
        staged.active_sensor_overlaps.insert(key);
        if sync.events.active_sensor_overlaps.contains(&key) {
            let subscribed = sync.is_stay_pair_subscribed(
                pair_ev.collider_a.to_bits().get(),
                pair_ev.body_a.map(|b| b.to_bits().get()),
                pair_ev.collider_b.to_bits().get(),
                pair_ev.body_b.map(|b| b.to_bits().get()),
                true,
            );
            if subscribed {
                staged.trigger_stay.push(TriggerStay2D(pair_ev));
            }
        } else {
            staged.trigger_enter.push(TriggerEnter2D(pair_ev));
        }
    }

    let prev_sensors: Vec<RawColliderPairKey2D> = sync
        .events
        .active_sensor_overlaps
        .difference(&staged.active_sensor_overlaps)
        .copied()
        .collect();
    for key in prev_sensors {
        if let Some(pair_ev) =
            can_retain_passive_pair(rigid_body_set, collider_set, sync, key, true)
        {
            staged.active_sensor_overlaps.insert(key);
            let subscribed = sync.is_stay_pair_subscribed(
                pair_ev.collider_a.to_bits().get(),
                pair_ev.body_a.map(|b| b.to_bits().get()),
                pair_ev.collider_b.to_bits().get(),
                pair_ev.body_b.map(|b| b.to_bits().get()),
                true,
            );
            if subscribed {
                staged.trigger_stay.push(TriggerStay2D(pair_ev));
            }
            continue;
        }
        if let Some(pair_ev) = build_pair_event_from_raw(collider_set, sync, key.0, key.1) {
            staged.trigger_exit.push(TriggerExit2D(pair_ev));
        }
    }
}

#[inline]
fn is_passive_or_sleeping(rb_opt: Option<&RigidBody>) -> bool {
    rb_opt.is_none_or(|rb| rb.is_fixed() || rb.is_sleeping())
}

fn can_retain_passive_pair(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    sync: &EcsSyncState2D,
    key: RawColliderPairKey2D,
    expect_sensor: bool,
) -> Option<PairEvent2D> {
    let h_a = ColliderHandle::from_raw_parts(key.0.0, key.0.1);
    let h_b = ColliderHandle::from_raw_parts(key.1.0, key.1.1);
    let col_a = collider_set.get(h_a)?;
    let col_b = collider_set.get(h_b)?;
    if !col_a.is_enabled() || !col_b.is_enabled() {
        return None;
    }
    let has_sensor = col_a.is_sensor() || col_b.is_sensor();
    if has_sensor != expect_sensor {
        return None;
    }
    let rb_a = col_a.parent().and_then(|h| rigid_body_set.get(h));
    let rb_b = col_b.parent().and_then(|h| rigid_body_set.get(h));
    if !is_passive_or_sleeping(rb_a) || !is_passive_or_sleeping(rb_b) {
        return None;
    }
    let pair_ev = build_pair_event_from_raw(collider_set, sync, key.0, key.1)?;
    let is_invalidated = |col_ent: Entity, body_ent: Option<Entity>| {
        sorted_vec_contains(&sync.invalidated_passive_entities, col_ent.to_bits().get())
            || body_ent.is_some_and(|b| {
                sorted_vec_contains(&sync.invalidated_passive_entities, b.to_bits().get())
            })
    };
    if is_invalidated(pair_ev.collider_a, pair_ev.body_a)
        || is_invalidated(pair_ev.collider_b, pair_ev.body_b)
    {
        return None;
    }
    Some(pair_ev)
}

/// Resolves canonical A/B entity endpoints and extracts up to 2 [`ContactPoint2D`] entries
/// from `pair`'s solved manifolds without heap allocation.
pub(crate) fn build_collision_manifold_event(
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    sync: &EcsSyncState2D,
    pair: &ContactPair,
) -> Option<CollisionManifoldEvent2D> {
    let ep1 = resolve_endpoint(collider_set, sync, pair.collider1)?;
    let ep2 = resolve_endpoint(collider_set, sync, pair.collider2)?;
    let (a, b, swapped) = if ep1.col_ent.to_bits().get() <= ep2.col_ent.to_bits().get() {
        (ep1, ep2, false)
    } else {
        (ep2, ep1, true)
    };
    let normal_sign = if swapped { -1.0_f32 } else { 1.0_f32 };
    let impulse_sign = if swapped { -1.0_f32 } else { 1.0_f32 };

    let mut out = CollisionManifoldEvent2D::new(a.col_ent, a.body_ent, b.col_ent, b.body_ent);
    let col1 = collider_set.get(pair.collider1)?;
    let col2 = collider_set.get(pair.collider2)?;
    let rb_a = a.rb_handle.and_then(|h| rigid_body_set.get(h));
    let rb_b = b.rb_handle.and_then(|h| rigid_body_set.get(h));

    for manifold in pair.solver_manifolds() {
        let normal = manifold.data.normal * normal_sign;
        for pt in &manifold.points {
            if out.contact_count >= 2 {
                return Some(out);
            }
            let p1 = col1.position() * pt.local_p1;
            let p2 = col2.position() * pt.local_p2;
            let world_point = (p1 + p2) * 0.5;
            let vel_a = rb_a
                .map(|rb| rb.velocity_at_point(world_point))
                .unwrap_or(Vec2::ZERO);
            let vel_b = rb_b
                .map(|rb| rb.velocity_at_point(world_point))
                .unwrap_or(Vec2::ZERO);
            let rel_vel = vel_b - vel_a;

            out.push_contact(ContactPoint2D {
                point: [world_point.x, world_point.y],
                normal: [normal.x, normal.y],
                relative_velocity: [rel_vel.x, rel_vel.y],
                normal_impulse: pt.data.impulse.abs(),
                tangent_impulse: pt.data.tangent_impulse[0] * impulse_sign,
                separation: pt.dist,
            });
        }
    }
    Some(out)
}

#[derive(Clone, Copy)]
struct EndpointInfo2D {
    col_ent: Entity,
    body_ent: Option<Entity>,
    rb_handle: Option<RigidBodyHandle>,
}

fn resolve_endpoint(
    collider_set: &ColliderSet,
    sync: &EcsSyncState2D,
    handle: ColliderHandle,
) -> Option<EndpointInfo2D> {
    let col_bits = sync
        .collider_to_entity
        .get(&handle.into_raw_parts())
        .copied()?;
    let col_ent = Entity::from_bits(col_bits)?;
    let col = collider_set.get(handle)?;
    let rb_handle = col.parent();
    let body_ent = resolve_body_entity(col, sync);
    Some(EndpointInfo2D {
        col_ent,
        body_ent,
        rb_handle,
    })
}

pub(crate) fn resolve_body_entity(col: &Collider, sync: &EcsSyncState2D) -> Option<Entity> {
    let rb_handle = col.parent()?;
    let bits = sync
        .body_to_entity
        .get(&rb_handle.into_raw_parts())
        .copied()?;
    Entity::from_bits(bits)
}

fn build_pair_event_from_raw(
    collider_set: &ColliderSet,
    sync: &EcsSyncState2D,
    raw_a: (u32, u32),
    raw_b: (u32, u32),
) -> Option<PairEvent2D> {
    build_pair_event_from_raw_maps(
        collider_set,
        &sync.collider_to_entity,
        &sync.body_to_entity,
        raw_a,
        raw_b,
    )
}

fn build_pair_event_from_raw_maps(
    collider_set: &ColliderSet,
    collider_to_entity: &std::collections::BTreeMap<(u32, u32), u64>,
    body_to_entity: &std::collections::BTreeMap<(u32, u32), u64>,
    raw_a: (u32, u32),
    raw_b: (u32, u32),
) -> Option<PairEvent2D> {
    let ent_a_bits = collider_to_entity.get(&raw_a).copied()?;
    let ent_b_bits = collider_to_entity.get(&raw_b).copied()?;
    let col_a_ent = Entity::from_bits(ent_a_bits)?;
    let col_b_ent = Entity::from_bits(ent_b_bits)?;
    let h_a = ColliderHandle::from_raw_parts(raw_a.0, raw_a.1);
    let h_b = ColliderHandle::from_raw_parts(raw_b.0, raw_b.1);
    let resolve_body = |col: &Collider| {
        let rb_handle = col.parent()?;
        body_to_entity
            .get(&rb_handle.into_raw_parts())
            .copied()
            .and_then(Entity::from_bits)
    };
    let body_a = collider_set.get(h_a).and_then(resolve_body);
    let body_b = collider_set.get(h_b).and_then(resolve_body);

    if ent_a_bits <= ent_b_bits {
        Some(PairEvent2D {
            collider_a: col_a_ent,
            body_a,
            collider_b: col_b_ent,
            body_b,
        })
    } else {
        Some(PairEvent2D {
            collider_a: col_b_ent,
            body_a: body_b,
            collider_b: col_a_ent,
            body_b: body_a,
        })
    }
}

#[inline]
fn manifold_sort_key(m: &CollisionManifoldEvent2D) -> (u64, u64) {
    (m.collider_a.to_bits().get(), m.collider_b.to_bits().get())
}

#[inline]
fn pair_sort_key(p: &PairEvent2D) -> (u64, u64) {
    (p.collider_a.to_bits().get(), p.collider_b.to_bits().get())
}

fn append_sorted<T, K: Ord>(src: &mut Vec<T>, dst: &mut Vec<T>, key: impl FnMut(&T) -> K) {
    src.sort_by_key(key);
    dst.append(src);
}
