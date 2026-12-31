// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Selective despawn pruning and canonical scene lifecycle hook dispatch (`on_destroy`,
//! `on_awake`, and broadcast [`crate::SceneScriptEvent`]) over [`ScriptManager`].

use super::coordinator::ScriptManager;
use super::state::ScriptTickInputs;
use crate::host_bridge::scene::EntityAwakeEvent;
use crate::types::ScriptLifecyclePhase;
use ae_ecs::{Entity, World};
use ae_plugin_api::EngineModule;
use std::any::Any;

fn collect_sorted_entity_bits(entities: &[Entity]) -> Vec<u64> {
    let mut bits: Vec<u64> = entities.iter().map(|e| e.to_bits().get()).collect();
    bits.sort_unstable();
    bits.dedup();
    bits
}

impl ScriptManager {
    /// Removes script instances, timers, signal subscriptions, and cached live properties whose
    /// owning entities are no longer alive in `world`, preserving surviving persistent entities.
    ///
    /// Returns the number of pruned script instances.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        self.stale_keys_scratch.clear();
        self.stale_keys_scratch.extend(
            self.instances
                .keys()
                .copied()
                .filter(|&(bits, _)| Entity::from_bits(bits).is_none_or(|e| !world.contains(e))),
        );
        let pruned_instances = self.stale_keys_scratch.len();
        for idx in 0..pruned_instances {
            let key = self.stale_keys_scratch[idx];
            self.remove_instance(key);
        }
        self.stale_keys_scratch.clear();

        let pruned_scheduler = self
            .host
            .scheduler
            .prune_dead_entities(|bits| Entity::from_bits(bits).is_some_and(|e| world.contains(e)));
        let before_props = self.property_cache.by_entity.len();
        self.property_cache
            .by_entity
            .retain(|&bits, _| Entity::from_bits(bits).is_some_and(|e| world.contains(e)));
        let pruned_props = before_props - self.property_cache.by_entity.len();

        if pruned_instances > 0 || pruned_scheduler > 0 || pruned_props > 0 {
            self.last_synced_revision = None;
        }
        pruned_instances
    }

    /// Invokes [`ScriptLifecyclePhase::Destroy`] (`on_destroy`) on live script attachments owned
    /// by `entities` in deterministic `(execution_order, entity_bits, stack_index)` order.
    ///
    /// Call immediately **before** `despawn_scene_entities` so scripts can read their ECS
    /// components and emit `SessionSet`/`SessionRemove`/`SetTravelParam` commands flushed at
    /// Intermediate Gate 1.
    pub fn dispatch_destroy_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
    ) {
        if entities.is_empty() || !inputs.event_bus.is_module_enabled(EngineModule::Scripting) {
            return;
        }
        let target_bits = collect_sorted_entity_bits(entities);
        self.fill_schedule_scratch(false);
        let schedule = std::mem::take(&mut self.schedule_scratch);
        for &(_, key) in &schedule {
            if target_bits.binary_search(&key.0).is_ok() {
                let _ =
                    self.call_lifecycle_instance(inputs, key, ScriptLifecyclePhase::Destroy, dt);
            }
        }
        self.schedule_scratch = schedule;
    }

    /// Dispatches [`EntityAwakeEvent`] (`on_awake`) onto live script attachments owned by
    /// `entities` in deterministic `(execution_order, entity_bits, stack_index)` order.
    ///
    /// Call immediately after Gate 2 `SceneReadCache` synchronization and before `on_scene_loaded`.
    pub fn dispatch_awake_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entities: &[Entity],
        dt: f32,
    ) {
        if entities.is_empty() || !inputs.event_bus.is_module_enabled(EngineModule::Scripting) {
            return;
        }
        let target_bits = collect_sorted_entity_bits(entities);
        self.fill_schedule_scratch(false);
        let schedule = std::mem::take(&mut self.schedule_scratch);
        for &(_, key) in &schedule {
            if target_bits.binary_search(&key.0).is_ok() {
                let ev = EntityAwakeEvent { entity_bits: key.0 };
                let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_extension_hook(&ev, ctx)
                });
            }
        }
        self.schedule_scratch = schedule;
    }

    /// Broadcasts a type-erased extension hook payload (such as [`crate::SceneScriptEvent`]) to
    /// all active non-faulted script instances in deterministic
    /// `(execution_order, entity_bits, stack_index)` order.
    ///
    /// Flushes reactive signals, custom calls, and world commands on completion while leaving
    /// `SceneScriptCommand` packets safely inside `ext_commands` for host re-entrancy deferral.
    pub fn dispatch_broadcast_extension_hook<H: Any>(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        event: &H,
        dt: f32,
    ) {
        if !inputs.event_bus.is_module_enabled(EngineModule::Scripting) {
            return;
        }
        self.fill_schedule_scratch(false);
        let schedule = std::mem::take(&mut self.schedule_scratch);
        for &(_, key) in &schedule {
            let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                instance.invoke_extension_hook(event, ctx)
            });
        }
        self.schedule_scratch = schedule;
        self.dispatch_pending_signals(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);
    }
}
