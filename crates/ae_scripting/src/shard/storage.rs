// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thread-local deferred output storage recorded by parallel script workers without `Arc`/`Mutex`.

use crate::extensions::ExtensionCommand;
use crate::host_bridge::ScriptCommand;
use crate::scheduler::{HostSignal, ScriptScheduleKey};
use crate::symbols::{SymbolId, SymbolInterner};
use crate::types::{
    MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptCustomCall, ScriptDebugShape, ScriptLogEntry,
};
use ae_plugin_api::ScriptPropertyValue;
use core::ops::Range;
use std::collections::HashMap;

/// Deferred host timer operation buffered inside a [`WorkerOutputShard`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShardTimerOp {
    /// Schedules or replaces a timer on the host scheduler.
    Schedule {
        /// Owning entity bits.
        entity_bits: u64,
        /// Owning script attachment identifier.
        attachment_id: u64,
        /// Timer symbol (either global or shard-local pending merge remap).
        timer_sym: SymbolId,
        /// Delay or repeat interval in seconds.
        delay_sec: f32,
        /// True for repeating interval timers.
        repeat: bool,
    },
    /// Cancels an active timer on the host scheduler.
    Cancel {
        /// Owning entity bits.
        entity_bits: u64,
        /// Owning script attachment identifier.
        attachment_id: u64,
        /// Timer symbol (either global or shard-local pending merge remap).
        timer_sym: SymbolId,
    },
}

/// Deferred host signal operation buffered inside a [`WorkerOutputShard`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShardSignalOp {
    /// Enqueues a targeted or broadcast gameplay signal.
    Push(HostSignal),
    /// Subscribes `(entity_bits, attachment_id)` to broadcast signals matching `signal_sym`.
    Subscribe {
        /// Target owner entity packed bits.
        entity_bits: u64,
        /// Target script attachment identifier.
        attachment_id: u64,
        /// Signal symbol (either global or shard-local pending merge remap).
        signal_sym: SymbolId,
    },
    /// Unsubscribes `(entity_bits, attachment_id)` from broadcast signals matching `signal_sym`.
    Unsubscribe {
        /// Target owner entity packed bits.
        entity_bits: u64,
        /// Target script attachment identifier.
        attachment_id: u64,
        /// Signal symbol (either global or shard-local pending merge remap).
        signal_sym: SymbolId,
    },
}

/// Final execution summary recorded at the completion of a single script invocation inside a shard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSpanOutcome {
    /// Measured execution cost in microseconds.
    pub exec_us: u64,
    /// When `true`, promotes the instance's `started` flag and sets status to `Running`.
    pub mark_started: bool,
    /// Optional fault error string transitioning the instance into `ScriptRuntimeStatus::Faulted`.
    pub fault_message: Option<String>,
    /// Optional script virtual path emitted in fault logs and diagnostics.
    pub fault_script_path: Option<String>,
}

/// Half-open offset snapshot taken before running one script callback into [`WorkerOutputShard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShardSpanCursor {
    key: ScriptScheduleKey,
    attachment_id: u64,
    cmd_start: usize,
    ext_cmd_start: usize,
    timer_start: usize,
    signal_start: usize,
    shape_start: usize,
    log_start: usize,
    call_start: usize,
    export_start: usize,
}

/// Contiguous slice metadata binding one script invocation's outputs to its global schedule key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceOutputSpan {
    /// Deterministic global ordering key `(execution_order, entity_bits, stack_index)`.
    pub key: ScriptScheduleKey,
    /// Owning script attachment identifier (`instances` map key pair `(entity_bits, attachment_id)`).
    pub attachment_id: u64,
    pub(super) cmd_range: Range<usize>,
    pub(super) ext_cmd_range: Range<usize>,
    pub(super) timer_range: Range<usize>,
    pub(super) signal_range: Range<usize>,
    pub(super) shape_range: Range<usize>,
    pub(super) log_range: Range<usize>,
    pub(super) call_range: Range<usize>,
    pub(super) export_range: Range<usize>,
    /// Measured execution duration in microseconds.
    pub exec_us: u64,
    /// True if lifecycle start completed cleanly and should transition the instance to `Running`.
    pub mark_started: bool,
    /// Optional trap/error summary transitioning the instance to `Faulted` on merge.
    pub fault_message: Option<String>,
    /// Optional source path recorded alongside [`Self::fault_message`].
    pub fault_script_path: Option<String>,
}

/// Reusable worker-local output accumulator requiring zero synchronization primitives (`Send + Sync`).
///
/// Each worker thread writes all script side-effects into its own [`WorkerOutputShard`] across
/// disjoint index spans, retaining backing vector capacities across frames (`Self::clear`). Phase 2
/// sorts all spans globally by `(execution_order, entity_bits, stack_index)` and moves items into
/// the host state cleanly without cloning.
#[derive(Default)]
pub struct WorkerOutputShard {
    pub(super) commands: Vec<Option<ScriptCommand>>,
    pub(super) ext_commands: Vec<Option<Box<dyn ExtensionCommand>>>,
    pub(super) timer_ops: Vec<Option<ShardTimerOp>>,
    pub(super) signal_ops: Vec<Option<ShardSignalOp>>,
    pub(super) debug_shapes: Vec<Option<ScriptDebugShape>>,
    pub(super) logs: Vec<Option<ScriptLogEntry>>,
    pub(super) pending_calls: Vec<Option<ScriptCustomCall>>,
    pub(super) live_exports: Vec<Option<(SymbolId, ScriptPropertyValue)>>,
    pub(super) local_symbols: Vec<String>,
    local_to_idx: HashMap<String, u32>,
    pub(super) spans: Vec<InstanceOutputSpan>,
}

impl std::fmt::Debug for WorkerOutputShard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerOutputShard")
            .field("commands", &self.commands.len())
            .field("ext_commands", &self.ext_commands.len())
            .field("timer_ops", &self.timer_ops.len())
            .field("signal_ops", &self.signal_ops.len())
            .field("spans", &self.spans.len())
            .finish()
    }
}

impl WorkerOutputShard {
    /// Creates an empty [`WorkerOutputShard`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all buffered outputs and spans while preserving allocated vector heap capacity.
    pub fn clear(&mut self) {
        self.commands.clear();
        self.ext_commands.clear();
        self.timer_ops.clear();
        self.signal_ops.clear();
        self.debug_shapes.clear();
        self.logs.clear();
        self.pending_calls.clear();
        self.live_exports.clear();
        self.local_symbols.clear();
        self.local_to_idx.clear();
        self.spans.clear();
    }

    /// Returns the number of completed instance execution spans recorded in this shard.
    #[must_use]
    pub fn span_count(&self) -> usize {
        self.spans.len()
    }

    /// Resolves `text` using read-only `global` symbols first (zero allocations when present),
    /// falling back to shard-local staging so Phase 2 merge interns novel strings in sorted order.
    ///
    /// Returns [`SymbolId::INVALID`] for empty strings or shard table overflow.
    pub fn intern_symbol(&mut self, global: &SymbolInterner, text: &str) -> SymbolId {
        if text.is_empty() {
            return SymbolId::INVALID;
        }
        if let Some(existing) = global.get(text) {
            return existing;
        }
        self.intern_local_only(text)
    }

    /// Stages `text` into this shard's local symbol table (used when VM host buffers execute
    /// without direct access to `global` `&SymbolInterner`).
    ///
    /// Phase 2 `merge_worker_shards` reconciles these IDs into [`SymbolInterner::intern`].
    pub fn intern_local_only(&mut self, text: &str) -> SymbolId {
        if text.is_empty() {
            return SymbolId::INVALID;
        }
        if let Some(&local_idx) = self.local_to_idx.get(text) {
            return SymbolId::from_shard_local(local_idx as usize).unwrap_or(SymbolId::INVALID);
        }
        let next_idx = self.local_symbols.len();
        let Some(id) = SymbolId::from_shard_local(next_idx) else {
            return SymbolId::INVALID;
        };
        let Ok(raw_idx) = u32::try_from(next_idx) else {
            return SymbolId::INVALID;
        };
        let owned = text.to_owned();
        self.local_symbols.push(owned.clone());
        self.local_to_idx.insert(owned, raw_idx);
        id
    }

    /// Resolves a shard-local symbol token back to its staged UTF-8 string slice.
    #[must_use]
    pub fn resolve_local(&self, sym: SymbolId) -> Option<&str> {
        let local_idx = sym.shard_local_index()?;
        self.local_symbols.get(local_idx).map(String::as_str)
    }

    /// Starts recording outputs for `(key, attachment_id)`.
    ///
    /// Pair every call with [`Self::finish_instance`] after the script invocation returns.
    #[must_use]
    pub fn begin_instance(&self, key: ScriptScheduleKey, attachment_id: u64) -> ShardSpanCursor {
        ShardSpanCursor {
            key,
            attachment_id,
            cmd_start: self.commands.len(),
            ext_cmd_start: self.ext_commands.len(),
            timer_start: self.timer_ops.len(),
            signal_start: self.signal_ops.len(),
            shape_start: self.debug_shapes.len(),
            log_start: self.logs.len(),
            call_start: self.pending_calls.len(),
            export_start: self.live_exports.len(),
        }
    }

    /// Seals the active instance output ranges started by `cursor` and records execution outcome.
    pub fn finish_instance(&mut self, cursor: ShardSpanCursor, outcome: InstanceSpanOutcome) {
        self.spans.push(InstanceOutputSpan {
            key: cursor.key,
            attachment_id: cursor.attachment_id,
            cmd_range: cursor.cmd_start..self.commands.len(),
            ext_cmd_range: cursor.ext_cmd_start..self.ext_commands.len(),
            timer_range: cursor.timer_start..self.timer_ops.len(),
            signal_range: cursor.signal_start..self.signal_ops.len(),
            shape_range: cursor.shape_start..self.debug_shapes.len(),
            log_range: cursor.log_start..self.logs.len(),
            call_range: cursor.call_start..self.pending_calls.len(),
            export_range: cursor.export_start..self.live_exports.len(),
            exec_us: outcome.exec_us,
            mark_started: outcome.mark_started,
            fault_message: outcome.fault_message,
            fault_script_path: outcome.fault_script_path,
        });
    }

    /// Appends a deferred subsystem command onto the shard buffer.
    pub fn push_command(&mut self, command: ScriptCommand) {
        self.commands.push(Some(command));
    }

    /// Appends a type-erased extension command onto the shard buffer.
    pub fn push_ext_command(&mut self, command: Box<dyn ExtensionCommand>) {
        self.ext_commands.push(Some(command));
    }

    /// Appends a deferred timer schedule/cancel operation onto the shard buffer.
    pub fn push_timer_op(&mut self, op: ShardTimerOp) {
        self.timer_ops.push(Some(op));
    }

    /// Appends a deferred signal enqueue/subscription operation onto the shard buffer.
    pub fn push_signal_op(&mut self, op: ShardSignalOp) {
        self.signal_ops.push(Some(op));
    }

    /// Appends a transient single-frame debug shape onto the shard buffer.
    pub fn push_debug_shape(&mut self, shape: ScriptDebugShape) {
        self.debug_shapes.push(Some(shape));
    }

    /// Appends a structured log entry onto the shard buffer for deterministic Phase 2 emission.
    pub fn push_log(&mut self, entry: ScriptLogEntry) {
        self.logs.push(Some(entry));
    }

    /// Enqueues a custom cross-script invocation if entity, symbol, and payload size (`<= 64 KiB`)
    /// pass validation; returns `true` when accepted.
    pub fn push_custom_call(&mut self, call: ScriptCustomCall) -> bool {
        if call.target_entity_bits == 0
            || call.fn_sym.is_invalid()
            || call.payload.len() > MAX_CUSTOM_CALL_PAYLOAD_BYTES
        {
            return false;
        }
        self.pending_calls.push(Some(call));
        true
    }

    /// Buffers an exported property snapshot update for Phase 2 cache synchronization.
    pub fn push_live_export(&mut self, prop_sym: SymbolId, value: ScriptPropertyValue) {
        if !prop_sym.is_invalid() {
            self.live_exports.push(Some((prop_sym, value)));
        }
    }
}
