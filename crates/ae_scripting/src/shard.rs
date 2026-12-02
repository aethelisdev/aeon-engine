// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Lock-free thread-local script output sharding (`WorkerOutputShard`) and deterministic
//! `(execution_order, entity_bits, stack_index)` main-thread merging.

mod merge;
mod storage;

#[cfg(test)]
mod tests;

pub(crate) use merge::emit_script_log;
pub use merge::{ShardMergeTarget, merge_worker_shards};
pub use storage::{
    InstanceOutputSpan, InstanceSpanOutcome, ShardSignalOp, ShardSpanCursor, ShardTimerOp,
    WorkerOutputShard,
};