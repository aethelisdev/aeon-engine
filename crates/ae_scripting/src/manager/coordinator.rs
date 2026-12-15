// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Lifecycle synchronization, atomic hot-reload swaps, debug gizmo vertex drain, and
//! Play/Edit isolation for [`ScriptManager`].

use super::parallel::ParallelExecItem;
use super::state::{
    ActiveScriptInstance, BACKEND_COUNT, DesiredAttachmentSpec, LivePropertyStore,
    ScriptHostRuntime, find_attachment_overrides, language_slot,
    refresh_live_properties_for_instance,
};
use crate::backend::ScriptBackend;
use crate::scheduler::{HostScheduler, ScriptScheduleKey};
use crate::shard::{ShardMergeTarget, WorkerOutputShard, merge_worker_shards};
use crate::symbols::SymbolInterner;
use crate::types::{
    ContactPhase, JointBrokenScriptEvent2D, ScriptBudgetSnapshot, ScriptCollisionEvent,
    ScriptDebugShape, ScriptLogEntry, ScriptLogLevel, ScriptRuntimeStatus, ScriptTriggerEvent,
};
use ae_core::events::{CollisionEnter, CollisionExit, DynamicEventBus, TriggerEnter, TriggerExit};
use ae_ecs::{Entity, World};
use ae_gizmos::{DebugLineVertex, DebugShapes};
use ae_plugin_api::{
    CollisionEnter2D, CollisionExit2D, CollisionStay2D, EngineModule, JointBroken2D,
    ScriptLanguageKind, ScriptStack, TriggerEnter2D, TriggerExit2D, TriggerStay2D,
};
use std::collections::{HashMap, HashSet};

/// Primary scripting engine coordinator owned by `ae_app::SimulationHost`.
///
/// Guarantees deterministic global ordering `(execution_order, entity_bits, stack_index)`,
/// fault isolation per script instance, hot-reload preservation of both host timers/signals
/// and schema-matched field snapshots, and zero-allocation per-file budget telemetry.
pub struct ScriptManager {
    pub(super) host: ScriptHostRuntime,
    pub(super) backends: [Option<Box<dyn ScriptBackend>>; BACKEND_COUNT],
    pub(super) instances: HashMap<(u64, u64), ActiveScriptInstance>,
    pub(super) property_cache: LivePropertyStore,
    pub(super) extensions: crate::extensions::ExtensionReadRegistry,
    pub(super) pending_collisions: Vec<ScriptCollisionEvent>,
    pub(super) pending_triggers: Vec<ScriptTriggerEvent>,
    pub(super) pending_joint_broken_2d: Vec<JointBrokenScriptEvent2D>,
    pub(super) budget: ScriptBudgetSnapshot,
    pub(super) schedule_scratch: Vec<(ScriptScheduleKey, (u64, u64))>,
    pub(super) last_synced_revision: Option<u64>,
    pub(super) sync_scan_count: u64,
    pub(super) desired_scratch: Vec<DesiredAttachmentSpec>,
    pub(super) live_keys_scratch: HashSet<(u64, u64)>,
    pub(super) stale_keys_scratch: Vec<(u64, u64)>,
    pub(super) parallel_worker_count: Option<usize>,
    pub(super) worker_shards_scratch: Vec<WorkerOutputShard>,
    pub(super) parallel_items_scratch: Vec<ParallelExecItem>,
    pub(super) sequential_keys_scratch: Vec<(u64, u64)>,
}

impl Default for ScriptManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptManager {
    /// Creates an empty [`ScriptManager`] with no registered language backends yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            host: ScriptHostRuntime::default(),
            backends: [None, None],
            instances: HashMap::new(),
            property_cache: LivePropertyStore::default(),
            extensions: crate::extensions::ExtensionReadRegistry::new(),
            pending_collisions: Vec::new(),
            pending_triggers: Vec::new(),
            pending_joint_broken_2d: Vec::new(),
            budget: ScriptBudgetSnapshot::default(),
            schedule_scratch: Vec::new(),
            last_synced_revision: None,
            sync_scan_count: 0,
            desired_scratch: Vec::new(),
            live_keys_scratch: HashSet::new(),
            stale_keys_scratch: Vec::new(),
            parallel_worker_count: None,
            worker_shards_scratch: Vec::new(),
            parallel_items_scratch: Vec::new(),
            sequential_keys_scratch: Vec::new(),
        }
    }

    /// Registers a concrete runtime backend (WASM or Rhai) for its [`ScriptLanguageKind`].
    pub fn register_backend(&mut self, backend: Box<dyn ScriptBackend>) {
        let slot = language_slot(backend.language());
        self.backends[slot] = Some(backend);
        self.last_synced_revision = None;
    }

    /// Forces the next [`Self::sync_instances`] call to rescan `World` even if
    /// `World::structural_revision()` has not changed (e.g. after in-place `ScriptStack` edits).
    pub fn invalidate_instance_sync(&mut self) {
        self.last_synced_revision = None;
    }

    /// Returns the total number of full ECS `ScriptStack` scans executed across frames.
    #[must_use]
    pub const fn sync_scan_count(&self) -> u64 {
        self.sync_scan_count
    }

    /// Returns whether active script `(entity_bits, attachment_id)` is configured for parallel execution.
    #[must_use]
    pub fn is_instance_parallel(&self, entity_bits: u64, attachment_id: u64) -> Option<bool> {
        self.instances
            .get(&(entity_bits, attachment_id))
            .map(|inst| inst.parallel)
    }

    /// Deterministically merges worker output shards in `(execution_order, entity_bits, stack_index)`
    /// order into host commands, scheduler timers/signals, debug shapes, logs, calls, properties,
    /// and instance health/timing state.
    pub fn merge_output_shards(&mut self, shards: &mut [WorkerOutputShard]) {
        let mut target = ShardMergeTarget {
            host: &mut self.host,
            property_cache: &mut self.property_cache,
            instances: &mut self.instances,
        };
        merge_worker_shards(shards, &mut target);
    }

    /// Returns a read-only handle to the host symbol interner.
    #[must_use]
    pub const fn symbols(&self) -> &SymbolInterner {
        &self.host.symbols
    }

    /// Returns a read-only view of the accumulated host runtime state (commands, shapes, logs, calls).
    #[must_use]
    pub const fn host_runtime(&self) -> &ScriptHostRuntime {
        &self.host
    }

    /// Returns a mutable handle to the host symbol interner.
    pub fn symbols_mut(&mut self) -> &mut SymbolInterner {
        &mut self.host.symbols
    }

    /// Returns a read-only view of the host timer/signal scheduler.
    #[must_use]
    pub const fn scheduler(&self) -> &HostScheduler {
        &self.host.scheduler
    }

    /// Returns a mutable handle to the host timer/signal scheduler.
    pub fn scheduler_mut(&mut self) -> &mut HostScheduler {
        &mut self.host.scheduler
    }

    /// Queries a cached or exported live script property value for `entity_bits`.
    #[must_use]
    pub fn get_cached_property(
        &self,
        entity_bits: u64,
        prop_name: &str,
    ) -> Option<ae_plugin_api::ScriptPropertyValue> {
        use crate::host_bridge::ScriptPropertyLookup;
        self.property_cache
            .get_script_property(entity_bits, prop_name)
    }

    /// Returns the latest frame's per-file scripting budget breakdown sorted descending by cost.
    #[must_use]
    pub const fn budget_snapshot(&self) -> &ScriptBudgetSnapshot {
        &self.budget
    }

    /// Returns the runtime health of `(entity_bits, attachment_id)`.
    #[must_use]
    pub fn status_of(&self, entity_bits: u64, attachment_id: u64) -> Option<&ScriptRuntimeStatus> {
        self.instances
            .get(&(entity_bits, attachment_id))
            .map(|inst| &inst.status)
    }

    /// Returns how many times `(entity_bits, attachment_id)` has been hot-reloaded.
    #[must_use]
    pub fn reload_count(&self, entity_bits: u64, attachment_id: u64) -> Option<u32> {
        self.instances
            .get(&(entity_bits, attachment_id))
            .map(|inst| inst.reload_count)
    }

    /// Clears a `Faulted` status so the script retries execution cleanly on the next frame.
    pub fn reset_fault(&mut self, entity_bits: u64, attachment_id: u64) -> bool {
        let Some(inst) = self.instances.get_mut(&(entity_bits, attachment_id)) else {
            return false;
        };
        if matches!(inst.status, ScriptRuntimeStatus::Faulted { .. }) {
            inst.status = ScriptRuntimeStatus::Idle;
            return true;
        }
        false
    }

    /// Inspects physics `CollisionEnter`/`CollisionExit` and `TriggerEnter`/`TriggerExit` events
    /// from `event_bus` without draining queues so downstream behavior systems remain unaffected.
    pub fn queue_physics_events_from_bus(&mut self, event_bus: &DynamicEventBus) {
        if !event_bus.is_module_enabled(EngineModule::Scripting) {
            return;
        }
        if let Some(cols) = event_bus.inspect_events::<CollisionEnter>() {
            for col in cols {
                self.pending_collisions.push(ScriptCollisionEvent {
                    entity_a_bits: col.entity_a.to_bits().get(),
                    entity_b_bits: col.entity_b.to_bits().get(),
                    normal: col.normal.unwrap_or([0.0, 1.0, 0.0]),
                    impulse: col.impulse,
                    phase: ContactPhase::Enter,
                });
            }
        }
        if let Some(cols) = event_bus.inspect_events::<CollisionExit>() {
            for col in cols {
                self.pending_collisions.push(ScriptCollisionEvent {
                    entity_a_bits: col.entity_a.to_bits().get(),
                    entity_b_bits: col.entity_b.to_bits().get(),
                    normal: [0.0, 1.0, 0.0],
                    impulse: 0.0,
                    phase: ContactPhase::Exit,
                });
            }
        }
        if let Some(trigs) = event_bus.inspect_events::<TriggerEnter>() {
            for trig in trigs {
                self.pending_triggers.push(ScriptTriggerEvent {
                    entity_a_bits: trig.entity_a.to_bits().get(),
                    entity_b_bits: trig.entity_b.to_bits().get(),
                    phase: ContactPhase::Enter,
                });
            }
        }
        if let Some(trigs) = event_bus.inspect_events::<TriggerExit>() {
            for trig in trigs {
                self.pending_triggers.push(ScriptTriggerEvent {
                    entity_a_bits: trig.entity_a.to_bits().get(),
                    entity_b_bits: trig.entity_b.to_bits().get(),
                    phase: ContactPhase::Exit,
                });
            }
        }
        if let Some(cols2d) = event_bus.inspect_events::<CollisionEnter2D>() {
            for col in cols2d {
                let primary = col.0.contacts().first();
                let normal = primary.map_or([0.0, 1.0, 0.0], |c| [c.normal[0], c.normal[1], 0.0]);
                let impulse = primary.map_or(0.0, |c| c.normal_impulse);
                let ent_a = col.0.body_a.unwrap_or(col.0.collider_a);
                let ent_b = col.0.body_b.unwrap_or(col.0.collider_b);
                self.pending_collisions.push(ScriptCollisionEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    normal,
                    impulse,
                    phase: ContactPhase::Enter,
                });
            }
        }
        if let Some(cols2d) = event_bus.inspect_events::<CollisionStay2D>() {
            for col in cols2d {
                let primary = col.0.contacts().first();
                let normal = primary.map_or([0.0, 1.0, 0.0], |c| [c.normal[0], c.normal[1], 0.0]);
                let impulse = primary.map_or(0.0, |c| c.normal_impulse);
                let ent_a = col.0.body_a.unwrap_or(col.0.collider_a);
                let ent_b = col.0.body_b.unwrap_or(col.0.collider_b);
                self.pending_collisions.push(ScriptCollisionEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    normal,
                    impulse,
                    phase: ContactPhase::Stay,
                });
            }
        }
        if let Some(cols2d) = event_bus.inspect_events::<CollisionExit2D>() {
            for col in cols2d {
                let ent_a = col.0.body_a.unwrap_or(col.0.collider_a);
                let ent_b = col.0.body_b.unwrap_or(col.0.collider_b);
                self.pending_collisions.push(ScriptCollisionEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    normal: [0.0, 1.0, 0.0],
                    impulse: 0.0,
                    phase: ContactPhase::Exit,
                });
            }
        }
        if let Some(trigs2d) = event_bus.inspect_events::<TriggerEnter2D>() {
            for trig in trigs2d {
                let ent_a = trig.0.body_a.unwrap_or(trig.0.collider_a);
                let ent_b = trig.0.body_b.unwrap_or(trig.0.collider_b);
                self.pending_triggers.push(ScriptTriggerEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    phase: ContactPhase::Enter,
                });
            }
        }
        if let Some(trigs2d) = event_bus.inspect_events::<TriggerStay2D>() {
            for trig in trigs2d {
                let ent_a = trig.0.body_a.unwrap_or(trig.0.collider_a);
                let ent_b = trig.0.body_b.unwrap_or(trig.0.collider_b);
                self.pending_triggers.push(ScriptTriggerEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    phase: ContactPhase::Stay,
                });
            }
        }
        if let Some(trigs2d) = event_bus.inspect_events::<TriggerExit2D>() {
            for trig in trigs2d {
                let ent_a = trig.0.body_a.unwrap_or(trig.0.collider_a);
                let ent_b = trig.0.body_b.unwrap_or(trig.0.collider_b);
                self.pending_triggers.push(ScriptTriggerEvent {
                    entity_a_bits: ent_a.to_bits().get(),
                    entity_b_bits: ent_b.to_bits().get(),
                    phase: ContactPhase::Exit,
                });
            }
        }
        if let Some(breaks) = event_bus.inspect_events::<JointBroken2D>() {
            for jb in breaks {
                let connected = if jb.body_b == Some(jb.joint_entity) {
                    Some(jb.body_a)
                } else {
                    jb.body_b
                };
                self.pending_joint_broken_2d.push(JointBrokenScriptEvent2D {
                    owner_entity_bits: jb.joint_entity.to_bits().get(),
                    connected_entity_bits: connected.map_or(0, |e| e.to_bits().get()),
                    dynamic_joint_id: jb.dynamic_joint_id.unwrap_or(0),
                    peak_force: jb.peak_force,
                    peak_torque: jb.peak_torque,
                });
            }
        }
    }

    /// Atomically swaps compiled module/script bytes for `(language, script_path)`, migrating
    /// matching field snapshots, reapplying `ScriptStack` Inspector overrides, and preserving all
    /// active host timers and signal subscriptions.
    ///
    /// Returns the number of live instances updated.
    pub fn swap_reloaded_module(
        &mut self,
        language: ScriptLanguageKind,
        script_path: &str,
        new_bytes: &[u8],
        world: &World,
    ) -> Result<usize, String> {
        let slot = language_slot(language);
        let backend = self.backends[slot]
            .as_deref_mut()
            .ok_or_else(|| format!("No script backend registered for {language:?}"))?;

        backend.load_module(script_path, new_bytes)?;

        let keys: Vec<(u64, u64)> = self
            .instances
            .iter()
            .filter(|(_, inst)| inst.language == language && inst.script_path == script_path)
            .map(|(&k, _)| k)
            .collect();

        let mut swapped = 0usize;
        for key in keys {
            let Some(inst) = self.instances.get_mut(&key) else {
                continue;
            };
            let old_snapshot = inst
                .instance
                .take()
                .map(|mut old_inst| old_inst.export_fields(&mut self.host.symbols));

            let mut new_inst =
                backend.instantiate(script_path, inst.entity_bits, inst.attachment_id)?;
            if let Some(snapshot) = old_snapshot {
                new_inst.import_fields(&snapshot, &self.host.symbols);
            }

            if let Some(overrides) =
                find_attachment_overrides(world, inst.entity_bits, inst.attachment_id)
            {
                new_inst.apply_overrides(&overrides)?;
                refresh_live_properties_for_instance(
                    &mut self.property_cache,
                    &mut *new_inst,
                    inst.entity_bits,
                    inst.attachment_id,
                    &self.host.symbols,
                    &overrides,
                );
                inst.track_live_props = true;
            }

            inst.instance = Some(new_inst);
            inst.status = if inst.started {
                ScriptRuntimeStatus::Running
            } else {
                ScriptRuntimeStatus::Idle
            };
            inst.reload_count = inst.reload_count.saturating_add(1);
            swapped += 1;
        }
        Ok(swapped)
    }

    /// Reconciles active script instances with `world`'s [`ScriptStack`] components, loading and
    /// instantiating new attachments and cleanly destroying removed or disabled ones.
    ///
    /// Skips ECS archetype scanning in `O(1)` when `world.structural_revision()` matches the last
    /// synchronized world revision.
    pub fn sync_instances(
        &mut self,
        world: &World,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) {
        let rev = world.structural_revision();
        if self.last_synced_revision == Some(rev) {
            return;
        }
        self.sync_scan_count = self.sync_scan_count.saturating_add(1);

        let mut desired = std::mem::take(&mut self.desired_scratch);
        desired.clear();
        self.live_keys_scratch.clear();
        self.stale_keys_scratch.clear();

        for (ent, stack) in world.query::<(Entity, &ScriptStack)>().iter() {
            let entity_bits = ent.to_bits().get();
            for (stack_index, entry) in stack.entries.iter().enumerate() {
                if !entry.enabled || entry.script_path.is_empty() {
                    continue;
                }
                let key = (entity_bits, entry.attachment_id);
                self.live_keys_scratch.insert(key);
                desired.push(DesiredAttachmentSpec {
                    entity_bits,
                    attachment_id: entry.attachment_id,
                    script_path: entry.script_path.clone(),
                    language: entry.language,
                    execution_order: entry.execution_order,
                    stack_index,
                    parallel: entry.parallel,
                    overrides: entry.overrides.clone(),
                });
            }
        }

        self.stale_keys_scratch.extend(
            self.instances
                .keys()
                .copied()
                .filter(|k| !self.live_keys_scratch.contains(k)),
        );
        for idx in 0..self.stale_keys_scratch.len() {
            let key = self.stale_keys_scratch[idx];
            self.remove_instance(key);
        }

        for spec in desired.drain(..) {
            let key = (spec.entity_bits, spec.attachment_id);
            if let Some(existing) = self.instances.get_mut(&key) {
                if existing.language == spec.language && existing.script_path == spec.script_path {
                    existing.execution_order = spec.execution_order;
                    existing.stack_index = spec.stack_index;
                    existing.parallel = spec.parallel;
                    continue;
                }
                self.remove_instance(key);
            }
            self.create_instance_from_spec(spec, loader);
        }

        self.desired_scratch = desired;
        self.refresh_deterministic_lane_indices();
        self.last_synced_revision = Some(rev);
    }

    pub(super) fn remove_instance(&mut self, key: (u64, u64)) {
        let Some(inst) = self.instances.remove(&key) else {
            return;
        };
        self.host
            .scheduler
            .remove_attachment(inst.entity_bits, inst.attachment_id);
        drop(inst.instance);
        self.property_cache
            .remove_attachment(inst.entity_bits, inst.attachment_id);
    }

    fn create_instance_from_spec(
        &mut self,
        spec: DesiredAttachmentSpec,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) {
        let key = (spec.entity_bits, spec.attachment_id);
        let slot = language_slot(spec.language);
        let Some(backend) = self.backends[slot].as_deref_mut() else {
            return;
        };

        let mut inst_res =
            backend.instantiate(&spec.script_path, spec.entity_bits, spec.attachment_id);
        if inst_res.is_err()
            && let Some(bytes) = loader(&spec.script_path, spec.language)
        {
            match backend.load_module(&spec.script_path, &bytes) {
                Ok(()) => {
                    inst_res = backend.instantiate(
                        &spec.script_path,
                        spec.entity_bits,
                        spec.attachment_id,
                    );
                }
                Err(err) => {
                    self.record_fault(key, spec, err);
                    return;
                }
            }
        }

        let mut instance = match inst_res {
            Ok(inst) => inst,
            Err(err) => {
                self.record_fault(key, spec, err);
                return;
            }
        };

        if let Err(err) = instance.apply_overrides(&spec.overrides) {
            self.record_fault(key, spec, err);
            return;
        }

        let has_descriptors = !backend.describe_properties(&spec.script_path).is_empty();
        let track_live_props = has_descriptors || !spec.overrides.is_empty();
        if track_live_props {
            refresh_live_properties_for_instance(
                &mut self.property_cache,
                &mut *instance,
                spec.entity_bits,
                spec.attachment_id,
                &self.host.symbols,
                &spec.overrides,
            );
        }

        self.instances.insert(
            key,
            ActiveScriptInstance {
                entity_bits: spec.entity_bits,
                attachment_id: spec.attachment_id,
                script_path: spec.script_path,
                language: spec.language,
                execution_order: spec.execution_order,
                stack_index: spec.stack_index,
                lane_idx: 0,
                parallel: spec.parallel,
                instance: Some(instance),
                started: false,
                track_live_props,
                status: ScriptRuntimeStatus::Idle,
                reload_count: 0,
                exec_us: 0,
            },
        );
    }

    fn record_fault(&mut self, key: (u64, u64), spec: DesiredAttachmentSpec, message: String) {
        self.host.logs.push(ScriptLogEntry {
            level: ScriptLogLevel::Error,
            entity_bits: spec.entity_bits,
            attachment_id: spec.attachment_id,
            message: message.clone(),
            source_file: Some(spec.script_path.clone()),
            source_line: None,
        });
        self.instances.insert(
            key,
            ActiveScriptInstance {
                entity_bits: spec.entity_bits,
                attachment_id: spec.attachment_id,
                script_path: spec.script_path,
                language: spec.language,
                execution_order: spec.execution_order,
                stack_index: spec.stack_index,
                lane_idx: 0,
                parallel: spec.parallel,
                instance: None,
                started: false,
                track_live_props: false,
                status: ScriptRuntimeStatus::Faulted {
                    message,
                    file: None,
                    line: None,
                },
                reload_count: 0,
                exec_us: 0,
            },
        );
    }

    /// Converts and drains single-frame debug draw primitives into renderer-ready [`DebugLineVertex`]es.
    pub fn take_debug_line_vertices(&mut self) -> Vec<DebugLineVertex> {
        if self.host.debug_shapes.is_empty() {
            return Vec::new();
        }
        let mut vertices = Vec::with_capacity(self.host.debug_shapes.len() * 8);
        for shape in self.host.debug_shapes.drain(..) {
            match shape {
                ScriptDebugShape::Line { start, end, color } => {
                    vertices.push(DebugLineVertex {
                        position: start,
                        color,
                    });
                    vertices.push(DebugLineVertex {
                        position: end,
                        color,
                    });
                }
                ScriptDebugShape::Sphere {
                    center,
                    radius,
                    color,
                } => {
                    let model = cgmath::Matrix4::from_translation(cgmath::Vector3::new(
                        center[0], center[1], center[2],
                    ));
                    DebugShapes::generate_sphere_lines(&mut vertices, &model, radius, color);
                }
            }
        }
        vertices
    }

    /// Drains accumulated caller-tracked script logs for Editor Console display.
    pub fn drain_logs(&mut self) -> Vec<ScriptLogEntry> {
        std::mem::take(&mut self.host.logs)
    }

    /// Tears down all live script instances, timers, signals, commands, and transient debug shapes
    /// during `Edit <-> Play` mode transitions so no simulation state leaks back to Edit mode.
    pub fn reset_for_mode_transition(&mut self) {
        let keys: Vec<(u64, u64)> = self.instances.keys().copied().collect();
        for key in keys {
            self.remove_instance(key);
        }
        self.host.scheduler.clear();
        self.host.commands.clear();
        self.host.debug_shapes.clear();
        self.host.ext_commands.clear();
        self.host.total_time = 0.0;
        self.pending_collisions.clear();
        self.pending_triggers.clear();
        self.pending_joint_broken_2d.clear();
        self.property_cache.by_entity.clear();
        self.extensions.clear();
        self.budget = ScriptBudgetSnapshot::default();
        self.last_synced_revision = None;
    }
}
