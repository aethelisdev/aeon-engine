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
    AnimatorScriptEvent, AnimatorStatePhase, AnimatorSymbolAction, DynamicJointKind2D,
    DynamicJointScriptSpec2D, EntityAnimatorSnapshot, MAX_DYNAMIC_JOINT_EPOCH,
    MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ, Physics2DBodyShadow, Physics2DBodySnapshot,
    Physics2DOverlapHit, Physics2DQueryBackend, Physics2DQueryFilter, Physics2DRayHit,
    Physics2DReadCache, Physics2DScriptCommand, Physics2DWriteShadow, PlayerLookupCache, QUERY_ALL,
    QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY, QueuedAnimatorCommand, ScriptCommand,
    ScriptDirectOutput, ScriptHostContext, ScriptHostOutput, ScriptReadView,
    allocate_dynamic_joint_token, is_valid_sensor_mode, pack_dynamic_joint_token,
    resolve_body_snapshot, resolve_collider_enabled, resolve_joint_alive,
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
    ContactPhase, JointBrokenScriptEvent2D, MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptBudgetSnapshot,
    ScriptCollisionEvent, ScriptCustomCall, ScriptDebugShape, ScriptLifecyclePhase, ScriptLogEntry,
    ScriptLogLevel, ScriptPerFileTelemetry, ScriptPropertyDescriptor, ScriptPropertyKind,
    ScriptRuntimeStatus, ScriptStateSnapshot, ScriptTriggerEvent, WasmVmPreference,
};
