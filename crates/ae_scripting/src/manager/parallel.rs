// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wavefront two-phase parallel lifecycle executor using scoped OS worker threads
//! (`std::thread::scope`) over `&World` + `&ScriptReadView` with zero `Arc`/`Mutex`.
//!
//! Scripts sharing the same `execution_order` tier execute concurrently across entity-aligned
//! worker chunks into thread-local `WorkerOutputShard` buffers, then barrier-merge deterministically
//! in `(execution_order, entity_bits, stack_index)` order before the next `execution_order` tier.

use super::coordinator::ScriptManager;
use super::state::{LivePropertyStore, ScriptTickInputs};
use crate::backend::ScriptInstance;
use crate::extensions::ExtensionReadRegistry;
use crate::host_bridge::{PlayerLookupCache, ScriptHostContext, ScriptReadView};
use crate::scheduler::ScriptScheduleKey;
use crate::shard::{InstanceSpanOutcome, WorkerOutputShard};
use crate::symbols::SymbolInterner;
use crate::types::{ScriptLifecyclePhase, ScriptRuntimeStatus};
use ae_ecs::World;
use ae_input::InputManager;
use ae_physics::PhysicsWorld;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LifecycleFilter {
    OnlyUnstarted,
    AllStarted,
}

pub(crate) struct ParallelExecItem {
    pub key: ScriptScheduleKey,
    pub attachment_id: u64,
    pub lane_idx: u32,
    pub track_live_props: bool,
    pub script_path: String,
    pub instance: Box<dyn ScriptInstance>,
}

#[derive(Clone, Copy)]
struct WorkerReadSnapshot<'a> {
    world: &'a World,
    physics: Option<&'a PhysicsWorld>,
    input: Option<&'a InputManager>,
    properties: &'a LivePropertyStore,
    global_symbols: &'a SymbolInterner,
    extensions: &'a ExtensionReadRegistry,
    player_cache: PlayerLookupCache,
    dt: f32,
    fixed_dt: f32,
    total_time: f32,
    frame_count: u64,
}

impl<'a> WorkerReadSnapshot<'a> {
    fn for_instance(
        &self,
        self_entity_bits: u64,
        self_attachment_id: u64,
        self_lane_idx: u32,
    ) -> ScriptReadView<'a> {
        ScriptReadView {
            world: self.world,
            physics: self.physics,
            input: self.input,
            properties: self.properties,
            global_symbols: Some(self.global_symbols),
            extensions: Some(self.extensions),
            player_cache: self.player_cache,
            delta_time: self.dt,
            fixed_delta_time: self.fixed_dt,
            total_time: self.total_time,
            frame_count: self.frame_count,
            self_entity_bits,
            self_attachment_id,
            self_lane_idx,
        }
    }
}

impl ScriptManager {
    /// Overrides the worker thread pool size used by Phase 1 parallel execution (`None` restores
    /// hardware concurrency via `std::thread::available_parallelism`, `Some(1)` forces single-thread).
    pub fn set_parallel_worker_count(&mut self, count: Option<usize>) {
        self.parallel_worker_count = count.map(|n| n.max(1));
    }

    /// Resolves effective worker count for `item_count` pending parallel instances.
    #[must_use]
    pub fn resolved_worker_count(&self, item_count: usize) -> usize {
        if item_count <= 1 {
            return item_count;
        }
        let configured = self.parallel_worker_count.unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        });
        configured.max(1).min(item_count)
    }

    /// Executes `phase` in deterministic `execution_order` wavefronts across all eligible instances:
    /// - Within each `execution_order` wave, `parallel == true` `Send` instances execute across
    ///   `std::thread::scope` workers (entity-affinity chunks) into lock-free `WorkerOutputShard`s,
    ///   then barrier-merge in `(execution_order, entity_bits, stack_index)` order.
    /// - `parallel == false` instances in that wave run sequentially on the main thread.
    pub(super) fn execute_phase_partitioned(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        phase: ScriptLifecyclePhase,
        dt: f32,
        filter: LifecycleFilter,
    ) {
        let require_started = filter == LifecycleFilter::AllStarted;
        let mark_started_on_ok = filter == LifecycleFilter::OnlyUnstarted;
        self.fill_schedule_scratch(require_started);
        if self.schedule_scratch.is_empty() {
            return;
        }

        let mut schedule = std::mem::take(&mut self.schedule_scratch);
        let mut cursor = 0usize;
        while cursor < schedule.len() {
            let tier_order = schedule[cursor].0.execution_order;
            let mut tier_end = cursor + 1;
            while tier_end < schedule.len() && schedule[tier_end].0.execution_order == tier_order {
                tier_end += 1;
            }
            self.execute_execution_order_wave(
                inputs,
                &schedule[cursor..tier_end],
                phase,
                dt,
                mark_started_on_ok,
            );
            cursor = tier_end;
        }
        schedule.clear();
        self.schedule_scratch = schedule;
    }

    fn execute_execution_order_wave(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        wave: &[(ScriptScheduleKey, (u64, u64))],
        phase: ScriptLifecyclePhase,
        dt: f32,
        mark_started_on_ok: bool,
    ) {
        let mut parallel_items = std::mem::take(&mut self.parallel_items_scratch);
        parallel_items.clear();
        let mut sequential_keys = std::mem::take(&mut self.sequential_keys_scratch);
        sequential_keys.clear();

        for &(sort_key, map_key) in wave {
            let Some(inst) = self.instances.get_mut(&map_key) else {
                continue;
            };
            if matches!(inst.status, ScriptRuntimeStatus::Faulted { .. }) || inst.instance.is_none()
            {
                continue;
            }
            if mark_started_on_ok && inst.started {
                continue;
            }
            if let Some(owned_ref) = inst.instance.as_ref()
                && !owned_ref.wants_lifecycle_phase(phase)
            {
                if mark_started_on_ok {
                    inst.started = true;
                    inst.status = ScriptRuntimeStatus::Running;
                }
                continue;
            }
            if !inst.parallel {
                sequential_keys.push(map_key);
                continue;
            }
            if let Some(owned) = inst.instance.take() {
                parallel_items.push(ParallelExecItem {
                    key: sort_key,
                    attachment_id: inst.attachment_id,
                    lane_idx: inst.lane_idx,
                    track_live_props: inst.track_live_props,
                    script_path: std::mem::take(&mut inst.script_path),
                    instance: owned,
                });
            }
        }

        if !parallel_items.is_empty() {
            self.run_parallel_stage(inputs, &mut parallel_items, phase, dt, mark_started_on_ok);
            for item in parallel_items.drain(..) {
                let map_key = (item.key.entity_bits, item.attachment_id);
                if let Some(slot) = self.instances.get_mut(&map_key) {
                    slot.script_path = item.script_path;
                    slot.instance = Some(item.instance);
                }
            }
        }
        self.parallel_items_scratch = parallel_items;

        for &key in &sequential_keys {
            let ok = self.call_lifecycle_instance(inputs, key, phase, dt);
            if ok
                && mark_started_on_ok
                && let Some(inst) = self.instances.get_mut(&key)
            {
                inst.started = true;
                inst.status = ScriptRuntimeStatus::Running;
            }
        }
        self.sequential_keys_scratch = sequential_keys;
    }

    fn run_parallel_stage(
        &mut self,
        inputs: &ScriptTickInputs<'_>,
        parallel_items: &mut [ParallelExecItem],
        phase: ScriptLifecyclePhase,
        dt: f32,
        mark_started_on_ok: bool,
    ) {
        let requested_workers = self.resolved_worker_count(parallel_items.len());
        let mut shards = std::mem::take(&mut self.worker_shards_scratch);

        let actual_workers = {
            let snapshot = WorkerReadSnapshot {
                world: inputs.world,
                physics: inputs.physics.as_deref(),
                input: inputs.input,
                properties: &self.property_cache,
                global_symbols: &self.host.symbols,
                extensions: &self.extensions,
                player_cache: PlayerLookupCache::from_world(inputs.world),
                dt,
                fixed_dt: self.host.last_fixed_dt,
                total_time: self.host.total_time,
                frame_count: self.host.frame_count,
            };

            let chunks = split_entity_chunks(parallel_items, requested_workers);
            let chunk_count = chunks.len();
            if shards.len() < chunk_count {
                shards.resize_with(chunk_count, WorkerOutputShard::new);
            }
            for shard in &mut shards[..chunk_count] {
                shard.clear();
            }

            if chunk_count == 1 {
                if let Some(chunk) = chunks.into_iter().next() {
                    run_worker_chunk(
                        chunk,
                        &snapshot,
                        phase,
                        true,
                        mark_started_on_ok,
                        &mut shards[0],
                    );
                }
            } else {
                std::thread::scope(|scope| {
                    for (chunk, shard) in chunks.into_iter().zip(shards[..chunk_count].iter_mut()) {
                        scope.spawn(move || {
                            run_worker_chunk(
                                chunk,
                                &snapshot,
                                phase,
                                true,
                                mark_started_on_ok,
                                shard,
                            );
                        });
                    }
                });
            }
            chunk_count
        };

        self.merge_output_shards(&mut shards[..actual_workers]);
        self.worker_shards_scratch = shards;
    }
}

fn split_entity_chunks(
    mut slice: &mut [ParallelExecItem],
    worker_count: usize,
) -> Vec<&mut [ParallelExecItem]> {
    let target_workers = worker_count.max(1);
    let mut chunks = Vec::with_capacity(target_workers);
    for remaining_workers in (1..=target_workers).rev() {
        if slice.is_empty() {
            break;
        }
        if remaining_workers == 1 {
            chunks.push(slice);
            break;
        }
        let approx = slice.len().div_ceil(remaining_workers);
        let mut split_idx = approx.min(slice.len());
        while split_idx < slice.len()
            && slice[split_idx].key.entity_bits == slice[split_idx - 1].key.entity_bits
        {
            split_idx += 1;
        }
        let (head, tail) = slice.split_at_mut(split_idx);
        chunks.push(head);
        slice = tail;
    }
    chunks
}

fn run_worker_chunk(
    chunk: &mut [ParallelExecItem],
    snapshot: &WorkerReadSnapshot<'_>,
    phase: ScriptLifecyclePhase,
    sync_props_after: bool,
    mark_started_on_ok: bool,
    shard: &mut WorkerOutputShard,
) {
    for item in chunk {
        let cursor = shard.begin_instance(item.key, item.attachment_id);
        let start_t = Instant::now();
        let res = {
            let local_read =
                snapshot.for_instance(item.key.entity_bits, item.attachment_id, item.lane_idx);
            let mut ctx = ScriptHostContext::sharded(local_read, shard);
            item.instance.invoke_lifecycle(phase, &mut ctx)
        };
        let exec_us = u64::try_from(start_t.elapsed().as_micros()).unwrap_or(u64::MAX);

        match res {
            Ok(()) => {
                if sync_props_after && item.track_live_props {
                    item.instance
                        .export_fields_into_shard(snapshot.global_symbols, shard);
                }
                shard.finish_instance(
                    cursor,
                    InstanceSpanOutcome {
                        exec_us,
                        mark_started: mark_started_on_ok,
                        fault_message: None,
                        fault_script_path: None,
                    },
                );
            }
            Err(err) => {
                shard.finish_instance(
                    cursor,
                    InstanceSpanOutcome {
                        exec_us,
                        mark_started: false,
                        fault_message: Some(err),
                        fault_script_path: Some(item.script_path.clone()),
                    },
                );
            }
        }
    }
}
