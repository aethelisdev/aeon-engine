// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic Phase 2 merging of [`WorkerOutputShard`] slices sorted strictly by
//! `(execution_order, entity_bits, stack_index)`.

use super::storage::{ShardSignalOp, ShardTimerOp, WorkerOutputShard};
use crate::host_bridge::ScriptCommand;
use crate::manager::state::{ActiveScriptInstance, LivePropertyStore, ScriptHostRuntime};
use crate::scheduler::ScriptScheduleKey;
use crate::symbols::{SymbolId, SymbolInterner};
use crate::types::{ScriptLogEntry, ScriptLogLevel, ScriptRuntimeStatus};
use std::collections::HashMap;

/// Borrowed main-thread host destinations populated cleanly during Phase 2 shard merging.
pub struct ShardMergeTarget<'a> {
    /// Host runtime holding global symbols, scheduler, commands, debug shapes, logs, and calls.
    pub host: &'a mut ScriptHostRuntime,
    /// Cross-script cached live property map.
    pub(crate) property_cache: &'a mut LivePropertyStore,
    /// Active script instance registry updated with execution timings, start state, and faults.
    pub(crate) instances: &'a mut HashMap<(u64, u64), ActiveScriptInstance>,
}

/// Merges every recorded instance span across `shards` into `target` in exact deterministic
/// `(execution_order, entity_bits, stack_index)` order, resolving shard-local symbols in that
/// identical sorted order and clearing `shards` for capacity reuse.
pub fn merge_worker_shards(shards: &mut [WorkerOutputShard], target: &mut ShardMergeTarget<'_>) {
    let total_spans: usize = shards.iter().map(WorkerOutputShard::span_count).sum();
    if total_spans == 0 {
        for shard in shards {
            shard.clear();
        }
        return;
    }

    let mut ordered: Vec<(ScriptScheduleKey, usize, usize)> = Vec::with_capacity(total_spans);
    for (shard_idx, shard) in shards.iter().enumerate() {
        for (span_idx, span) in shard.spans.iter().enumerate() {
            ordered.push((span.key, shard_idx, span_idx));
        }
    }
    ordered.sort_unstable_by_key(|(key, shard_idx, span_idx)| (*key, *shard_idx, *span_idx));

    for (key, shard_idx, span_idx) in ordered {
        let shard = &mut shards[shard_idx];
        merge_single_span(shard, span_idx, key, target);
    }

    for shard in shards {
        shard.clear();
    }
}

fn merge_single_span(
    shard: &mut WorkerOutputShard,
    span_idx: usize,
    key: ScriptScheduleKey,
    target: &mut ShardMergeTarget<'_>,
) {
    let span = &shard.spans[span_idx];
    let attachment_id = span.attachment_id;
    let cmd_range = span.cmd_range.clone();
    let timer_range = span.timer_range.clone();
    let signal_range = span.signal_range.clone();
    let shape_range = span.shape_range.clone();
    let log_range = span.log_range.clone();
    let call_range = span.call_range.clone();
    let export_range = span.export_range.clone();
    let exec_us = span.exec_us;
    let mark_started = span.mark_started;
    let fault_message = span.fault_message.as_deref();
    let fault_script_path = span.fault_script_path.as_deref();

    let local_syms = &shard.local_symbols;

    for idx in cmd_range {
        if let Some(mut cmd) = shard.commands[idx].take() {
            remap_command_symbols(&mut cmd, local_syms, &mut target.host.symbols);
            target.host.commands.push(cmd);
        }
    }

    for idx in timer_range {
        if let Some(op) = shard.timer_ops[idx].take() {
            apply_timer_op(op, local_syms, target.host);
        }
    }

    for idx in signal_range {
        if let Some(op) = shard.signal_ops[idx].take() {
            apply_signal_op(op, local_syms, target.host);
        }
    }

    for idx in shape_range {
        if let Some(shape) = shard.debug_shapes[idx].take() {
            target.host.debug_shapes.push(shape);
        }
    }

    for idx in log_range {
        if let Some(entry) = shard.logs[idx].take() {
            target.host.logs.push(entry);
        }
    }

    for idx in call_range {
        if let Some(mut call) = shard.pending_calls[idx].take() {
            call.script_sym = resolve_symbol(call.script_sym, local_syms, &mut target.host.symbols);
            call.fn_sym = resolve_symbol(call.fn_sym, local_syms, &mut target.host.symbols);
            target.host.pending_calls.push(call);
        }
    }

    for idx in export_range {
        if let Some((sym, value)) = shard.live_exports[idx].take() {
            let resolved_sym = resolve_symbol(sym, local_syms, &mut target.host.symbols);
            if let Some(prop_name) = target.host.symbols.resolve(resolved_sym) {
                target.property_cache.set_property(
                    key.entity_bits,
                    attachment_id,
                    prop_name,
                    value,
                );
            }
        }
    }

    apply_instance_outcome(
        target,
        (key.entity_bits, attachment_id),
        exec_us,
        mark_started,
        fault_message,
        fault_script_path,
    );
}

fn resolve_symbol(sym: SymbolId, local_syms: &[String], global: &mut SymbolInterner) -> SymbolId {
    let Some(local_idx) = sym.shard_local_index() else {
        return sym;
    };
    let Some(text) = local_syms.get(local_idx) else {
        return SymbolId::INVALID;
    };
    global.intern(text)
}

fn remap_command_symbols(
    cmd: &mut ScriptCommand,
    local_syms: &[String],
    global: &mut SymbolInterner,
) {
    match cmd {
        ScriptCommand::SpawnPrefab { path_sym, .. }
        | ScriptCommand::PlayAudio {
            clip_sym: path_sym, ..
        }
        | ScriptCommand::EmitNamedEvent {
            event_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimSetBool {
            param_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimSetInt {
            param_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimSetFloat {
            param_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimSetTrigger {
            param_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimResetTrigger {
            param_sym: path_sym,
            ..
        }
        | ScriptCommand::MontageStop {
            montage_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimSetWarpTarget {
            target_sym: path_sym,
            ..
        }
        | ScriptCommand::AnimClearWarpTarget {
            target_sym: path_sym,
            ..
        } => {
            *path_sym = resolve_symbol(*path_sym, local_syms, global);
        }
        ScriptCommand::MontagePlay {
            montage_sym,
            section_sym,
            ..
        }
        | ScriptCommand::MontageJumpToSection {
            montage_sym,
            section_sym,
            ..
        } => {
            *montage_sym = resolve_symbol(*montage_sym, local_syms, global);
            if !section_sym.is_invalid() {
                *section_sym = resolve_symbol(*section_sym, local_syms, global);
            }
        }
        ScriptCommand::MontageSetNextSection {
            montage_sym,
            from_sym,
            next_sym,
            ..
        } => {
            *montage_sym = resolve_symbol(*montage_sym, local_syms, global);
            *from_sym = resolve_symbol(*from_sym, local_syms, global);
            if !next_sym.is_invalid() {
                *next_sym = resolve_symbol(*next_sym, local_syms, global);
            }
        }
        _ => {}
    }
}

fn apply_timer_op(op: ShardTimerOp, local_syms: &[String], host: &mut ScriptHostRuntime) {
    match op {
        ShardTimerOp::Schedule {
            entity_bits,
            attachment_id,
            timer_sym,
            delay_sec,
            repeat,
        } => {
            let sym = resolve_symbol(timer_sym, local_syms, &mut host.symbols);
            host.scheduler
                .schedule_timer(entity_bits, attachment_id, sym, delay_sec, repeat);
        }
        ShardTimerOp::Cancel {
            entity_bits,
            attachment_id,
            timer_sym,
        } => {
            let sym = resolve_symbol(timer_sym, local_syms, &mut host.symbols);
            host.scheduler.cancel_timer(entity_bits, attachment_id, sym);
        }
    }
}

fn apply_signal_op(op: ShardSignalOp, local_syms: &[String], host: &mut ScriptHostRuntime) {
    match op {
        ShardSignalOp::Push(mut signal) => {
            signal.signal_sym = resolve_symbol(signal.signal_sym, local_syms, &mut host.symbols);
            host.scheduler.push_signal(signal);
        }
        ShardSignalOp::Subscribe {
            entity_bits,
            attachment_id,
            signal_sym,
        } => {
            let sym = resolve_symbol(signal_sym, local_syms, &mut host.symbols);
            host.scheduler
                .subscribe_signal(entity_bits, attachment_id, sym);
        }
        ShardSignalOp::Unsubscribe {
            entity_bits,
            attachment_id,
            signal_sym,
        } => {
            let sym = resolve_symbol(signal_sym, local_syms, &mut host.symbols);
            host.scheduler
                .unsubscribe_signal(entity_bits, attachment_id, sym);
        }
    }
}

fn apply_instance_outcome(
    target: &mut ShardMergeTarget<'_>,
    key: (u64, u64),
    exec_us: u64,
    mark_started: bool,
    fault_message: Option<&str>,
    fault_script_path: Option<&str>,
) {
    if let Some(inst) = target.instances.get_mut(&key) {
        inst.exec_us = inst.exec_us.saturating_add(exec_us);
    }

    if let Some(msg) = fault_message {
        let path_owned = fault_script_path.map(str::to_owned);
        target.host.logs.push(ScriptLogEntry {
            level: ScriptLogLevel::Error,
            entity_bits: key.0,
            attachment_id: key.1,
            message: msg.to_owned(),
            source_file: path_owned.clone(),
            source_line: None,
        });
        if let Some(inst) = target.instances.get_mut(&key) {
            inst.status = ScriptRuntimeStatus::Faulted {
                message: msg.to_owned(),
                file: path_owned,
                line: None,
            };
        }
        return;
    }

    if mark_started && let Some(inst) = target.instances.get_mut(&key) {
        inst.started = true;
        inst.status = ScriptRuntimeStatus::Running;
    }
}