// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic lifecycle execution, physics/timer/signal routing, command flushing,
//! and per-file frame budget collection for [`ScriptManager`].

use super::coordinator::ScriptManager;
use super::state::{
    ScriptCallerIdentity, ScriptTickInputs, build_host_context, find_attachment_overrides,
    language_slot, refresh_live_properties_for_instance,
};
use crate::backend::ScriptInstance;
use crate::command_flush::{ScriptFlushContext, flush_script_commands};
use crate::host_bridge::ScriptHostContext;
use crate::scheduler::ScriptScheduleKey;
use crate::types::{
    ScriptBudgetSnapshot, ScriptLifecyclePhase, ScriptLogEntry, ScriptLogLevel,
    ScriptPerFileTelemetry, ScriptRuntimeStatus,
};
use ae_ecs::Entity;
use ae_plugin_api::{EngineModule, ScriptLanguageKind};
use std::collections::BTreeMap;
use std::time::Instant;

impl ScriptManager {
    /// Executes physics-step script collision/trigger callbacks and `FixedUpdate` hooks in
    /// deterministic order, flushing deferred commands at phase completion.
    pub fn step_fixed_update(&mut self, inputs: &mut ScriptTickInputs<'_>, fixed_dt: f32) {
        if !inputs.event_bus.is_module_enabled(EngineModule::Scripting) {
            self.pending_collisions.clear();
            self.pending_triggers.clear();
            self.pending_joint_broken_2d.clear();
            return;
        }
        self.host.last_fixed_dt = fixed_dt.max(0.0);
        self.refresh_deterministic_lane_indices();
        self.dispatch_pending_physics_callbacks(inputs, fixed_dt);
        self.execute_phase(inputs, ScriptLifecyclePhase::FixedUpdate, fixed_dt);
        self.dispatch_pending_custom_calls(inputs, fixed_dt);
        self.flush_commands_to_world(inputs, fixed_dt);
    }

    /// Syncs world attachments, starts newly spawned scripts, ticks continuous host timers and
    /// cross-language signals, executes `Update` and `LateUpdate` phases cleanly, and captures
    /// the frame's per-file CPU budget telemetry.
    pub fn step_variable_frame(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
        dt: f32,
    ) {
        if !inputs.event_bus.is_module_enabled(EngineModule::Scripting) {
            return;
        }
        self.host.frame_count = self.host.frame_count.saturating_add(1);
        self.host.total_time += dt.max(0.0);

        self.sync_instances(inputs.world, loader);
        self.refresh_deterministic_lane_indices();
        self.execute_pending_starts(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);

        self.dispatch_due_timers(inputs, dt);
        self.dispatch_pending_signals(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);

        self.execute_phase(inputs, ScriptLifecyclePhase::Update, dt);
        self.dispatch_pending_signals(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);

        self.execute_phase(inputs, ScriptLifecyclePhase::LateUpdate, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);

        self.rebuild_budget_snapshot();
    }

    /// Runs edit-time validation (`on_validate`) immediately after an Inspector property change
    /// without starting Play mode.
    pub fn invoke_on_validate(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entity: Entity,
        attachment_id: u64,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) {
        self.sync_instances(inputs.world, loader);
        let key = (entity.to_bits().get(), attachment_id);
        let track_live_props = self
            .instances
            .get(&key)
            .filter(|i| !matches!(i.status, ScriptRuntimeStatus::Faulted { .. }))
            .map(|i| i.track_live_props);
        let Some(track_live_props) = track_live_props else {
            return;
        };
        if let Some(overrides) = find_attachment_overrides(inputs.world, key.0, key.1)
            && let Some(instance) = self
                .instances
                .get_mut(&key)
                .and_then(|i| i.instance.as_deref_mut())
        {
            let _ = instance.apply_overrides(&overrides);
            if track_live_props {
                refresh_live_properties_for_instance(
                    &mut self.property_cache,
                    instance,
                    key.0,
                    key.1,
                    &self.host.symbols,
                    &overrides,
                );
            }
        }
        let _ = self.call_lifecycle_instance(inputs, key, ScriptLifecyclePhase::Validate, 0.0);
        self.flush_commands_to_world(inputs, 0.0);
    }

    fn execute_pending_starts(&mut self, inputs: &mut ScriptTickInputs<'_>, dt: f32) {
        self.execute_phase_partitioned(
            inputs,
            ScriptLifecyclePhase::Start,
            dt,
            super::parallel::LifecycleFilter::OnlyUnstarted,
        );
    }

    fn execute_phase(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        phase: ScriptLifecyclePhase,
        dt: f32,
    ) {
        self.execute_phase_partitioned(
            inputs,
            phase,
            dt,
            super::parallel::LifecycleFilter::AllStarted,
        );
    }

    /// Recomputes deterministic per-instance execution lane ordinals sorted by
    /// `(execution_order, entity_bits, stack_index)` so 1-thread and N-thread dynamic joint
    /// allocations produce bit-identical `slot_token`s.
    pub(super) fn refresh_deterministic_lane_indices(&mut self) {
        self.fill_schedule_scratch(false);
        for idx in 0..self.schedule_scratch.len() {
            let key = self.schedule_scratch[idx].1;
            if let Some(inst) = self.instances.get_mut(&key) {
                inst.lane_idx = u32::try_from(idx).unwrap_or(u32::MAX);
            }
        }
    }

    /// Collects sorted, deduplicated entity IDs whose live scripts declare `on_collision_stay` or
    /// `on_trigger_stay` handlers so `ae-2d-physics` skips Stay event emission for unsubscribed pairs.
    pub fn collect_stay_subscriptions_2d(
        &self,
        out_collision: &mut Vec<u64>,
        out_trigger: &mut Vec<u64>,
    ) {
        out_collision.clear();
        out_trigger.clear();
        for inst in self.instances.values() {
            if matches!(inst.status, ScriptRuntimeStatus::Faulted { .. }) {
                continue;
            }
            let Some(owned) = inst.instance.as_ref() else {
                continue;
            };
            if owned.wants_collision_phase(crate::types::ContactPhase::Stay) {
                out_collision.push(inst.entity_bits);
            }
            if owned.wants_trigger_phase(crate::types::ContactPhase::Stay) {
                out_trigger.push(inst.entity_bits);
            }
        }
        out_collision.sort_unstable();
        out_collision.dedup();
        out_trigger.sort_unstable();
        out_trigger.dedup();
    }

    /// Clears intra-tick per-lane write-through shadows on all active script instances.
    ///
    /// Called only after tick command flushing + `ReadCache` refresh (and during mode transitions /
    /// snapshot restores) rather than at callback boundaries.
    pub fn clear_frame_shadows(&mut self) {
        for inst in self.instances.values_mut() {
            if let Some(owned) = inst.instance.as_deref_mut() {
                owned.clear_frame_shadows();
            }
        }
    }

    pub(super) fn fill_schedule_scratch(&mut self, require_started: bool) {
        self.schedule_scratch.clear();
        for (&key, inst) in &self.instances {
            if matches!(inst.status, ScriptRuntimeStatus::Faulted { .. }) {
                continue;
            }
            if require_started && !inst.started {
                continue;
            }
            let sort_key = ScriptScheduleKey {
                execution_order: inst.execution_order,
                entity_bits: inst.entity_bits,
                stack_index: inst.stack_index,
            };
            self.schedule_scratch.push((sort_key, key));
        }
        self.schedule_scratch.sort_unstable_by_key(|(k, _)| *k);
    }

    pub(super) fn invoke_on_instance<F>(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        key: (u64, u64),
        dt: f32,
        sync_props_after: bool,
        invoke: F,
    ) -> bool
    where
        F: FnOnce(&mut dyn ScriptInstance, &mut ScriptHostContext<'_>) -> Result<(), String>,
    {
        let (mut instance, track_live_props, lane_idx) = {
            let Some(inst) = self
                .instances
                .get_mut(&key)
                .filter(|i| !matches!(i.status, ScriptRuntimeStatus::Faulted { .. }))
            else {
                return false;
            };
            let Some(owned) = inst.instance.take() else {
                return false;
            };
            (owned, inst.track_live_props, inst.lane_idx)
        };

        let start_t = Instant::now();
        let res = {
            let mut ctx = build_host_context(
                inputs,
                &self.property_cache,
                &self.extensions,
                &mut self.host,
                dt,
                ScriptCallerIdentity {
                    entity_bits: key.0,
                    attachment_id: key.1,
                    lane_idx,
                },
            );
            invoke(&mut *instance, &mut ctx)
        };
        let elapsed_us = u64::try_from(start_t.elapsed().as_micros()).unwrap_or(u64::MAX);

        let ok = match res {
            Ok(()) => {
                if sync_props_after && track_live_props {
                    self.sync_instance_live_properties(key, &mut *instance);
                }
                true
            }
            Err(err) => {
                let script_path = self
                    .instances
                    .get(&key)
                    .map(|i| i.script_path.clone())
                    .unwrap_or_default();
                self.mark_instance_faulted(key, &script_path, err);
                false
            }
        };

        if let Some(inst) = self.instances.get_mut(&key) {
            inst.exec_us = inst.exec_us.saturating_add(elapsed_us);
            inst.instance = Some(instance);
        }
        ok
    }

    pub(super) fn call_lifecycle_instance(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        key: (u64, u64),
        phase: ScriptLifecyclePhase,
        dt: f32,
    ) -> bool {
        if let Some(inst) = self.instances.get(&key)
            && let Some(owned_ref) = inst.instance.as_ref()
            && !owned_ref.wants_lifecycle_phase(phase)
        {
            return true;
        }
        let sync_props_after = phase != ScriptLifecyclePhase::Destroy;
        self.invoke_on_instance(inputs, key, dt, sync_props_after, |instance, ctx| {
            instance.invoke_lifecycle(phase, ctx)
        })
    }

    fn dispatch_due_timers(&mut self, inputs: &mut ScriptTickInputs<'_>, dt: f32) {
        let due_list = self.host.scheduler.advance_timers(dt);
        for due in due_list {
            let key = (due.entity_bits, due.attachment_id);
            let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                instance.invoke_timer(due.timer_sym, ctx)
            });
        }
    }

    pub(super) fn dispatch_pending_signals(&mut self, inputs: &mut ScriptTickInputs<'_>, dt: f32) {
        let signals = self.host.scheduler.drain_signals();
        if signals.is_empty() {
            return;
        }
        self.fill_schedule_scratch(false);
        for signal in signals {
            for idx in 0..self.schedule_scratch.len() {
                let key = self.schedule_scratch[idx].1;
                let targeted = signal.target_bits.is_some_and(|tb| tb == key.0);
                let subscribed = signal.target_bits.is_none()
                    && self
                        .host
                        .scheduler
                        .is_subscribed(key.0, key.1, signal.signal_sym);
                if !targeted && !subscribed {
                    continue;
                }
                let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_signal(&signal, ctx)
                });
            }
        }
    }

    pub(super) fn dispatch_pending_custom_calls(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        dt: f32,
    ) {
        const MAX_CUSTOM_CALL_HOPS: usize = 16;

        for _ in 0..MAX_CUSTOM_CALL_HOPS {
            if self.host.pending_calls.is_empty() {
                return;
            }
            let calls = std::mem::take(&mut self.host.pending_calls);
            self.fill_schedule_scratch(false);
            for call in calls {
                self.dispatch_single_custom_call(inputs, &call, dt);
            }
        }
        if !self.host.pending_calls.is_empty() {
            log::warn!(
                "[Scripting] Dropped {} queued custom script calls after reaching max hop limit",
                self.host.pending_calls.len()
            );
            self.host.pending_calls.clear();
        }
    }

    fn dispatch_single_custom_call(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        call: &crate::types::ScriptCustomCall,
        dt: f32,
    ) {
        let Some(fn_name) = self.host.symbols.resolve(call.fn_sym).map(str::to_owned) else {
            return;
        };
        let script_filter = (!call.script_sym.is_invalid())
            .then(|| {
                self.host
                    .symbols
                    .resolve(call.script_sym)
                    .map(str::to_owned)
            })
            .flatten();

        for idx in 0..self.schedule_scratch.len() {
            let key = self.schedule_scratch[idx].1;
            if key.0 != call.target_entity_bits {
                continue;
            }
            if let Some(expected_path) = &script_filter
                && self
                    .instances
                    .get(&key)
                    .is_none_or(|inst| inst.script_path != *expected_path)
            {
                continue;
            }
            let _ = self.invoke_on_instance(inputs, key, dt, true, |instance, ctx| {
                instance
                    .invoke_custom_fn(&fn_name, &call.payload, ctx)
                    .map(|_| ())
            });
        }
    }

    fn dispatch_pending_physics_callbacks(&mut self, inputs: &mut ScriptTickInputs<'_>, dt: f32) {
        let collisions = std::mem::take(&mut self.pending_collisions);
        let triggers = std::mem::take(&mut self.pending_triggers);
        let broken_joints = std::mem::take(&mut self.pending_joint_broken_2d);
        if collisions.is_empty() && triggers.is_empty() && broken_joints.is_empty() {
            return;
        }

        self.fill_schedule_scratch(false);
        for col in collisions {
            for (self_bits, other_bits) in [
                (col.entity_a_bits, col.entity_b_bits),
                (col.entity_b_bits, col.entity_a_bits),
            ] {
                for idx in 0..self.schedule_scratch.len() {
                    let key = self.schedule_scratch[idx].1;
                    if key.0 != self_bits {
                        continue;
                    }
                    let wants = self
                        .instances
                        .get(&key)
                        .and_then(|inst| inst.instance.as_ref())
                        .is_some_and(|owned| owned.wants_collision_phase(col.phase));
                    if !wants {
                        continue;
                    }
                    let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                        instance.invoke_collision(
                            other_bits,
                            col.normal,
                            col.impulse,
                            col.phase,
                            ctx,
                        )
                    });
                }
            }
        }

        for trig in triggers {
            for (self_bits, other_bits) in [
                (trig.entity_a_bits, trig.entity_b_bits),
                (trig.entity_b_bits, trig.entity_a_bits),
            ] {
                for idx in 0..self.schedule_scratch.len() {
                    let key = self.schedule_scratch[idx].1;
                    if key.0 != self_bits {
                        continue;
                    }
                    let wants = self
                        .instances
                        .get(&key)
                        .and_then(|inst| inst.instance.as_ref())
                        .is_some_and(|owned| owned.wants_trigger_phase(trig.phase));
                    if !wants {
                        continue;
                    }
                    let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                        instance.invoke_trigger(other_bits, trig.phase, ctx)
                    });
                }
            }
        }

        for jb in broken_joints {
            for idx in 0..self.schedule_scratch.len() {
                let key = self.schedule_scratch[idx].1;
                if key.0 != jb.owner_entity_bits {
                    continue;
                }
                let wants = self
                    .instances
                    .get(&key)
                    .and_then(|inst| inst.instance.as_ref())
                    .is_some_and(|owned| owned.wants_joint_broken_2d());
                if !wants {
                    continue;
                }
                let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_extension_hook(&jb, ctx)
                });
            }
        }
    }

    fn mark_instance_faulted(&mut self, key: (u64, u64), script_path: &str, message: String) {
        self.host.logs.push(ScriptLogEntry {
            level: ScriptLogLevel::Error,
            entity_bits: key.0,
            attachment_id: key.1,
            message: message.clone(),
            source_file: Some(script_path.to_owned()),
            source_line: None,
        });
        if let Some(inst) = self.instances.get_mut(&key) {
            inst.status = ScriptRuntimeStatus::Faulted {
                message,
                file: Some(script_path.to_owned()),
                line: None,
            };
        }
    }

    pub(super) fn flush_commands_to_world(&mut self, inputs: &mut ScriptTickInputs<'_>, dt: f32) {
        if self.host.commands.is_empty() {
            return;
        }
        let report = flush_script_commands(
            &mut self.host.commands,
            &mut ScriptFlushContext {
                world: inputs.world,
                physics: inputs.physics.as_deref_mut(),
                event_bus: inputs.event_bus,
                symbols: &self.host.symbols,
                platform: match inputs.platform {
                    Some(ref mut executor) => Some(&mut **executor),
                    None => None,
                },
                delta_time: dt,
            },
        );
        for err in report.platform_errors {
            self.host.logs.push(ScriptLogEntry {
                level: ScriptLogLevel::Error,
                entity_bits: 0,
                attachment_id: 0,
                message: err,
                source_file: None,
                source_line: None,
            });
        }
    }

    fn rebuild_budget_snapshot(&mut self) {
        let mut grouped: BTreeMap<(String, u8), (ScriptLanguageKind, u64, u32, u32)> =
            BTreeMap::new();
        let mut total_exec_us = 0u64;
        let mut total_instances = 0u32;
        let mut total_faulted = 0u32;

        for inst in self.instances.values() {
            total_exec_us = total_exec_us.saturating_add(inst.exec_us);
            total_instances = total_instances.saturating_add(1);
            let is_faulted = u32::from(matches!(inst.status, ScriptRuntimeStatus::Faulted { .. }));
            total_faulted = total_faulted.saturating_add(is_faulted);

            let lang_key = u8::try_from(language_slot(inst.language)).unwrap_or(0);
            let entry = grouped
                .entry((inst.script_path.clone(), lang_key))
                .or_insert((inst.language, 0, 0, 0));
            entry.1 = entry.1.saturating_add(inst.exec_us);
            entry.2 = entry.2.saturating_add(1);
            entry.3 = entry.3.saturating_add(is_faulted);
        }

        let mut per_file: Vec<ScriptPerFileTelemetry> = grouped
            .into_iter()
            .map(
                |((script_path, _), (language, us, count, faulted))| ScriptPerFileTelemetry {
                    script_path,
                    language,
                    total_exec_us: us,
                    instance_count: count,
                    faulted_count: faulted,
                },
            )
            .collect();
        per_file.sort_by(|a, b| {
            b.total_exec_us
                .cmp(&a.total_exec_us)
                .then_with(|| a.script_path.cmp(&b.script_path))
        });

        self.budget = ScriptBudgetSnapshot {
            total_exec_us,
            total_instances,
            total_faulted,
            per_file,
        };
        for inst in self.instances.values_mut() {
            inst.exec_us = 0;
        }
    }

    /// Evaluates an interactive Console Watch / REPL expression against `(entity, attachment_id)`'s
    /// isolated runtime scope without poisoning attachment fault state on invalid syntax/expressions.
    pub fn eval_watch(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        entity: Entity,
        attachment_id: u64,
        expr: &str,
    ) -> Result<String, String> {
        let key = (entity.to_bits().get(), attachment_id);
        let (mut instance, track_live_props, lane_idx) = {
            let Some(inst) = self.instances.get_mut(&key) else {
                return Err(
                    "Selected entity has no active script instance for watch evaluation".to_owned(),
                );
            };
            let Some(owned) = inst.instance.take() else {
                return Err(
                    "Selected script instance is unavailable (check Faulted status)".to_owned(),
                );
            };
            (owned, inst.track_live_props, inst.lane_idx)
        };

        let eval_res = {
            let mut ctx = build_host_context(
                inputs,
                &self.property_cache,
                &self.extensions,
                &mut self.host,
                0.0,
                ScriptCallerIdentity {
                    entity_bits: key.0,
                    attachment_id: key.1,
                    lane_idx,
                },
            );
            instance.eval_watch(expr, &mut ctx)
        };

        if eval_res.is_ok() && track_live_props {
            self.sync_instance_live_properties(key, &mut *instance);
        }

        if let Some(inst) = self.instances.get_mut(&key) {
            inst.instance = Some(instance);
        }

        if eval_res.is_ok() {
            self.flush_commands_to_world(inputs, 0.0);
        }
        eval_res
    }

    fn sync_instance_live_properties(
        &mut self,
        key: (u64, u64),
        instance: &mut dyn ScriptInstance,
    ) {
        let snapshot = instance.export_fields(&mut self.host.symbols);
        for (sym, val) in snapshot.fields {
            if let Some(name) = self.host.symbols.resolve(sym) {
                self.property_cache.set_property(key.0, key.1, name, val);
            }
        }
    }
}
