// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Selective despawn pruning and canonical scene lifecycle hook dispatch (`on_destroy`,
//! `on_awake`, and broadcast [`crate::SceneScriptEvent`]) over [`ScriptManager`].

use super::coordinator::ScriptManager;
use super::state::ScriptTickInputs;
use crate::host_bridge::scene::{EntityAwakeEvent, EntityDestroyEvent};
use crate::types::{ContactPhase, ScriptLifecyclePhase};
use ae_ecs::{Entity, World};
use ae_plugin_api::ScriptLanguageKind;
use std::any::Any;

fn collect_sorted_entity_bits(entities: &[Entity]) -> Vec<u64> {
    let mut bits: Vec<u64> = entities.iter().map(|e| e.to_bits().get()).collect();
    bits.sort_unstable();
    bits.dedup();
    bits
}

fn entity_bits_alive(world: &World, bits: u64) -> bool {
    Entity::from_bits(bits).is_some_and(|e| world.contains(e))
}

impl ScriptManager {
    /// Removes script instances, timers, signal subscriptions, targeted pending signals, cached
    /// live properties, and stale physics/custom-call events referencing despawned entities in a
    /// single linear pass (`O(N)`), preserving all surviving (e.g. persistent) entities.
    ///
    /// Note: `host.commands`, `host.ext_commands`, and single-frame `debug_shapes` are intentionally
    /// retained because surviving persistent entities may have queued valid mutations earlier in
    /// the same frame; consuming hosts validate entity liveness when flushing those queues.
    ///
    /// Returns the number of pruned script instances.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        self.stale_keys_scratch.clear();
        self.stale_keys_scratch.extend(
            self.instances
                .keys()
                .copied()
                .filter(|&(bits, _)| !entity_bits_alive(world, bits)),
        );
        let pruned_instances = self.stale_keys_scratch.len();
        for idx in 0..pruned_instances {
            let key = self.stale_keys_scratch[idx];
            if let Some(inst) = self.instances.remove(&key) {
                drop(inst.instance);
            }
        }
        self.stale_keys_scratch.clear();

        let pruned_scheduler = self
            .host
            .scheduler
            .prune_dead_entities(|bits| entity_bits_alive(world, bits));

        let before_props = self.property_cache.by_entity.len();
        self.property_cache
            .by_entity
            .retain(|&bits, _| entity_bits_alive(world, bits));
        let pruned_props = before_props - self.property_cache.by_entity.len();

        let before_cols = self.pending_collisions.len();
        self.pending_collisions.retain(|c| {
            let a_alive = entity_bits_alive(world, c.entity_a_bits);
            let b_alive = entity_bits_alive(world, c.entity_b_bits);
            if c.phase == ContactPhase::Exit {
                a_alive || b_alive
            } else {
                a_alive && b_alive
            }
        });
        let before_trigs = self.pending_triggers.len();
        self.pending_triggers.retain(|t| {
            let a_alive = entity_bits_alive(world, t.entity_a_bits);
            let b_alive = entity_bits_alive(world, t.entity_b_bits);
            if t.phase == ContactPhase::Exit {
                a_alive || b_alive
            } else {
                a_alive && b_alive
            }
        });
        let before_breaks = self.pending_joint_broken_2d.len();
        self.pending_joint_broken_2d
            .retain(|jb| entity_bits_alive(world, jb.owner_entity_bits));
        let before_calls = self.host.pending_calls.len();
        self.host
            .pending_calls
            .retain(|call| entity_bits_alive(world, call.target_entity_bits));

        let pruned_queues = (before_cols - self.pending_collisions.len())
            + (before_trigs - self.pending_triggers.len())
            + (before_breaks - self.pending_joint_broken_2d.len())
            + (before_calls - self.host.pending_calls.len());

        if pruned_instances > 0 || pruned_scheduler > 0 || pruned_props > 0 || pruned_queues > 0 {
            self.last_synced_revision = None;
        }
        pruned_instances
    }

    /// Invokes [`ScriptLifecyclePhase::Destroy`] (`on_destroy`) — and [`EntityDestroyEvent`] for
    /// instances opting in via [`crate::ScriptInstance::wants_destroy_event`] — on live
    /// non-faulted script attachments owned by `entities` in deterministic
    /// `(execution_order, entity_bits, stack_index)` order.
    ///
    /// Runs even on attachments where `started == false` so resources allocated during `Awake`
    /// or instantiation are still cleaned up. Does not export live properties back to cache and
    /// leaves `ext_commands` intact for Intermediate Gate 1 session flushing without mutating
    /// `World` mid-teardown.
    pub fn dispatch_destroy_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
    ) {
        if entities.is_empty() {
            return;
        }
        let target_bits = collect_sorted_entity_bits(entities);
        self.dispatch_scheduled_extension_hooks(inputs, dt, false, |mgr, inputs, key, dt| {
            if target_bits.binary_search(&key.0).is_err() {
                return;
            }
            let _ = mgr.call_lifecycle_instance(inputs, key, ScriptLifecyclePhase::Destroy, dt);
            let wants_event = mgr
                .instances
                .get(&key)
                .and_then(|inst| inst.instance.as_ref())
                .is_some_and(|owned| owned.wants_destroy_event());
            if wants_event {
                let ev = EntityDestroyEvent { entity_bits: key.0 };
                let _ = mgr.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_extension_hook(&ev, ctx)
                });
            }
        });
    }

    /// Synchronizes newly spawned script attachments via [`Self::sync_instances`] and then
    /// dispatches [`EntityAwakeEvent`] (`on_awake`) for `entities`, guaranteeing newly spawned
    /// scene scripts are never silently skipped.
    pub fn sync_and_dispatch_awake_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) {
        if entities.is_empty()
            || !inputs
                .event_bus
                .is_module_enabled(ae_plugin_api::EngineModule::Scripting)
        {
            return;
        }
        self.sync_instances(inputs.world, loader);
        self.dispatch_awake_hooks(inputs, entities, dt);
    }

    /// Dispatches [`EntityAwakeEvent`] (`on_awake`) onto already-synced script attachments owned by
    /// `entities` that return `true` from [`crate::ScriptInstance::wants_awake_hook`] in
    /// deterministic `(execution_order, entity_bits, stack_index)` order.
    ///
    /// Callers spawning new entities should prefer [`Self::sync_and_dispatch_awake_hooks`] (or
    /// invoke [`Self::sync_instances`] immediately before calling this method). Leaves
    /// `SceneScriptCommand` packets in `ext_commands` for host re-entrancy deferral.
    pub fn dispatch_awake_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
    ) {
        if entities.is_empty() {
            return;
        }
        let target_bits = collect_sorted_entity_bits(entities);
        self.dispatch_scheduled_extension_hooks(inputs, dt, true, |mgr, inputs, key, dt| {
            if target_bits.binary_search(&key.0).is_err() {
                return;
            }
            let wants_awake = mgr
                .instances
                .get(&key)
                .and_then(|inst| inst.instance.as_ref())
                .is_some_and(|owned| owned.wants_awake_hook());
            if !wants_awake {
                return;
            }
            let ev = EntityAwakeEvent { entity_bits: key.0 };
            let _ = mgr.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                instance.invoke_extension_hook(&ev, ctx)
            });
        });
    }

    /// Dispatches [`ScriptLifecyclePhase::Start`] strictly once for newly spawned unstarted
    /// script attachments owned by `entities` in deterministic order, setting `started = true` on
    /// success so subsequent frames do not double-fire `on_start`.
    pub fn dispatch_start_hooks_for_entities(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
    ) {
        if entities.is_empty() {
            return;
        }
        let target_bits = collect_sorted_entity_bits(entities);
        self.dispatch_scheduled_extension_hooks(inputs, dt, true, |mgr, inputs, key, dt| {
            if target_bits.binary_search(&key.0).is_err() {
                return;
            }
            if mgr.instances.get(&key).is_none_or(|inst| inst.started) {
                return;
            }
            if mgr.call_lifecycle_instance(inputs, key, ScriptLifecyclePhase::Start, dt)
                && let Some(inst) = mgr.instances.get_mut(&key)
            {
                inst.started = true;
            }
        });
    }

    /// Broadcasts a type-erased extension hook payload (such as [`crate::SceneScriptEvent`]) to
    /// all active non-faulted script instances in deterministic
    /// `(execution_order, entity_bits, stack_index)` order, flushing signals, custom calls, and
    /// standard world commands on completion.
    ///
    /// For teardown hooks (`on_scene_unloading` / `on_scene_unloaded`) where structural
    /// `ScriptCommand`s must not mutate `World` mid-transition, prefer
    /// [`Self::dispatch_broadcast_extension_hook_with_flush`] with `flush_world_commands = false`.
    pub fn dispatch_broadcast_extension_hook<H: Any>(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        event: &H,
        dt: f32,
    ) {
        self.dispatch_broadcast_extension_hook_with_flush(inputs, event, dt, true);
    }

    /// Broadcasts a type-erased extension hook payload with explicit control over whether
    /// queued signals, custom calls, and `ScriptCommand`s flush immediately upon completion.
    ///
    /// `SceneScriptCommand` packets always remain inside `ext_commands` for host re-entrancy
    /// deferral regardless of `flush_world_commands`.
    pub fn dispatch_broadcast_extension_hook_with_flush<H: Any>(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        event: &H,
        dt: f32,
        flush_world_commands: bool,
    ) {
        self.dispatch_scheduled_extension_hooks(
            inputs,
            dt,
            flush_world_commands,
            |mgr, inputs, key, dt| {
                let _ = mgr.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_extension_hook(event, ctx)
                });
            },
        );
    }

    #[cfg(test)]
    pub(crate) fn test_inject_pending_events(
        &mut self,
        col_enter: crate::types::ScriptCollisionEvent,
        col_exit: crate::types::ScriptCollisionEvent,
        trig: crate::types::ScriptTriggerEvent,
        broken: crate::types::JointBrokenScriptEvent2D,
        calls: Vec<crate::types::ScriptCustomCall>,
    ) {
        self.pending_collisions.push(col_enter);
        self.pending_collisions.push(col_exit);
        self.pending_triggers.push(trig);
        self.pending_joint_broken_2d.push(broken);
        self.host.pending_calls.extend(calls);
    }

    #[cfg(test)]
    pub(crate) fn test_pending_queue_counts(
        &self,
    ) -> (
        usize,
        Option<crate::types::ContactPhase>,
        usize,
        usize,
        Vec<u64>,
    ) {
        (
            self.pending_collisions.len(),
            self.pending_collisions.first().map(|c| c.phase),
            self.pending_triggers.len(),
            self.pending_joint_broken_2d.len(),
            self.host
                .pending_calls
                .iter()
                .map(|c| c.target_entity_bits)
                .collect(),
        )
    }

    #[cfg(test)]
    pub(crate) fn test_drain_raw_commands_len(&mut self) -> usize {
        let len = self.host.commands.len();
        self.host.commands.clear();
        len
    }
}
