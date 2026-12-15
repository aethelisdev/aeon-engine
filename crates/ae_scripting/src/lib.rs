// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular, zero-unsafe scripting host core uniting deterministic cross-entity scheduling,
//! integer symbol interning, host-side timers and signals, schema-resilient reload snapshots,
//! and subsystem command flushing across runtime backends.

pub mod backend;
pub mod command_flush;
pub mod extensions;
pub mod host_bridge;
pub mod manager;
pub mod scheduler;
pub mod shard;
pub mod symbols;
pub mod types;

#[cfg(test)]
mod animator_tests;
#[cfg(test)]
mod tests;

pub use backend::{ScriptBackend, ScriptInstance};
pub use command_flush::{
    PlatformSpawnOutcome, ScriptFlushReport, ScriptPlatformExecutor, flush_script_commands,
};
pub use extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
pub use host_bridge::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, AnimatorSymbolAction, EntityAnimatorSnapshot,
    Physics2DBodyShadow, Physics2DBodySnapshot, Physics2DOverlapHit, Physics2DQueryBackend,
    Physics2DQueryFilter, Physics2DRayHit, Physics2DReadCache, Physics2DScriptCommand,
    Physics2DWriteShadow, PlayerLookupCache, QueuedAnimatorCommand, ScriptCommand,
    ScriptDirectOutput, ScriptHostContext, ScriptHostOutput, ScriptReadView, resolve_body_snapshot,
};
pub use manager::{
    EntityScriptAttachmentSnapshot, ScriptHostRuntime, ScriptManager, ScriptTickInputs,
};
pub use scheduler::{HostScheduler, HostSignal, HostTimer, ScriptScheduleKey};
pub use shard::{
    InstanceOutputSpan, InstanceSpanOutcome, ShardMergeTarget, ShardSignalOp, ShardSpanCursor,
    ShardTimerOp, WorkerOutputShard, merge_worker_shards,
};
pub use symbols::{SHARD_LOCAL_SYMBOL_BIT, SymbolId, SymbolInterner};
pub use types::{
    MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptBudgetSnapshot, ScriptCollisionEvent, ScriptCustomCall,
    ScriptDebugShape, ScriptLifecyclePhase, ScriptLogEntry, ScriptLogLevel, ScriptPerFileTelemetry,
    ScriptPropertyDescriptor, ScriptPropertyKind, ScriptRuntimeStatus, ScriptStateSnapshot,
    ScriptTriggerEvent, WasmVmPreference,
};
