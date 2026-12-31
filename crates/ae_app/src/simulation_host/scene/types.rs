// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Core state, command, snapshot, and canonical lifecycle event types for
//! [`super::SceneRuntimeManager`].

use super::session_store::SessionValue;
use ae_ecs::Entity;
use ae_plugin_api::{
    EntityGuid, PersistPolicy, SceneEnvironmentSettings, SceneHandle, SceneLoadMode, SceneOpId,
};
use ae_world::SceneTarget;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Lifecycle state of an asynchronous or synchronous scene operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneOpState {
    /// Queued and awaiting execution at the next end-of-frame flush boundary.
    Pending,
    /// Decoding `.aeworld` and missing assets on background `rayon` workers (`0.00..0.90`).
    Preloading,
    /// Background decode finished and `StagingAssetPins` are acquired (`0.90`).
    ReadyToActivate,
    /// Uploading buffers/textures and compiling sliced shaders on the main thread (`0.90..0.98`).
    UploadingGpu,
    /// Executing canonical teardown, dimension/env sync, spawn, and lifecycle hooks (`0.98..1.00`).
    Activating,
    /// Scene load or unload completed cleanly (`1.00`).
    Completed,
    /// Preempted by `last-Single-wins`, explicit `CancelOp`, or unload-during-preload.
    Cancelled,
    /// Terminated with a typed error without tearing down the live scene.
    Failed(SceneErrorCode),
}

impl SceneOpState {
    /// Returns `true` if the operation is still active (not `Completed`, `Cancelled`, or `Failed`).
    #[inline]
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Pending
                | Self::Preloading
                | Self::ReadyToActivate
                | Self::UploadingGpu
                | Self::Activating
        )
    }
}

/// Typed failure codes surfaced by scene resolution, validation, unloading, and session quotas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneErrorCode {
    /// Requested alias, build index, or VFS archive was not found.
    NotFound,
    /// Target path failed traversal or extension validation.
    InvalidPath,
    /// Archive failed header, CRC32, entity limit, or binary decode checks.
    DecodeFailed,
    /// Scene domain (`is_2d`) conflicted with an explicit dimension expectation.
    DimensionMismatch,
    /// Attempted to unload the final remaining loaded scene.
    CannotUnloadLastScene,
    /// Referenced [`SceneHandle`] is invalid or not currently loaded.
    SceneNotLoaded,
    /// Operation was cancelled prior to activation.
    Cancelled,
    /// `SessionStore` or `travel_params` exceeded configured key or byte quotas.
    QuotaExceeded,
}

/// Authoritative metadata snapshot tracked for each currently loaded scene.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSceneInfo {
    /// Unique lossless runtime handle (`1..=i64::MAX`, never `INVALID` or `PERSISTENT`).
    pub handle: SceneHandle,
    /// Logical scene alias or filename stem.
    pub name: String,
    /// Sanitized VFS-relative `.aeworld` path (empty for ad-hoc untitled scenes).
    pub path: String,
    /// Persistent GUID read from the `.aeworld` header.
    pub world_guid: EntityGuid,
    /// `true` for 2D scenes, `false` for 3D scenes.
    pub is_2d: bool,
    /// `true` when this scene is currently the authoritative active scene.
    pub is_active: bool,
    /// `true` when backed by spatial chunk streaming (`BTreeMap<SceneHandle, RuntimeStreamingManager>`).
    pub is_partitioned: bool,
    /// Cubic spatial cell size in world units.
    pub cell_size: f32,
    /// Number of non-persistent entities currently spawned in this scene.
    pub entity_count: usize,
    /// Atmosphere, lighting, post-processing, and physics gravity owned by this scene.
    pub environment: SceneEnvironmentSettings,
}

/// Progress and error record tracked per [`SceneOpId`].
#[derive(Debug, Clone, PartialEq)]
pub struct SceneOpRecord {
    /// Monotonic lossless operation identifier (`1..=i64::MAX`).
    pub op_id: SceneOpId,
    /// Current lifecycle state.
    pub state: SceneOpState,
    /// Normalized progress across `[0.0, 1.0]`.
    pub progress: f32,
    /// Whether the operation may enter GPU upload / activation once preloaded.
    pub allow_activation: bool,
    /// `Single` replacement or `Additive` overlay semantics.
    pub mode: SceneLoadMode,
    /// Resolved VFS-relative target path (or raw query text when resolution failed).
    pub target_path: String,
    /// Resolved logical display name.
    pub target_name: String,
    /// Assigned runtime scene handle once activated (`INVALID` until then).
    pub scene_handle: SceneHandle,
    /// `true` when executing the intermediate stage of a two-stage `TransitionScene` load.
    pub is_transition_stage: bool,
    /// Populated when `state` is [`SceneOpState::Failed`].
    pub error_code: Option<SceneErrorCode>,
}

/// Internal runtime command processed by [`super::executor::flush_scene_transitions`].
///
/// Decoupled from `ScriptCommand` so scripting backends bridge onto this single authoritative
/// queue through extension channels without duplicating transition logic.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneCommand {
    /// Loads a scene synchronously (deferred to end-of-frame) or asynchronously via background preload.
    Load {
        /// Caller- or allocator-assigned lossless operation ID.
        op_id: SceneOpId,
        /// Target alias, build index, or VFS path.
        target: SceneTarget,
        /// Replacement (`Single`) or overlay (`Additive`) mode.
        mode: SceneLoadMode,
        /// When `true`, launches VFS-native background preload (`rayon`) and sliced GPU upload.
        async_preload: bool,
        /// Activation gate for async preloads (ignored when `async_preload == false`).
        allow_activation: bool,
        /// When `true` and manifest configures `transition_scene`, routes `A -> Transition -> B`.
        use_transition_scene: bool,
    },
    /// Reloads the currently active scene from its recorded path.
    Reload {
        /// Operation ID tracking the reload.
        op_id: SceneOpId,
        /// Whether to preload asynchronously.
        async_preload: bool,
        /// Activation gate for async reloads.
        allow_activation: bool,
    },
    /// Unloads a loaded scene (or cancels an in-flight operation targeting it).
    Unload {
        /// Operation ID tracking the unload.
        op_id: SceneOpId,
        /// Target scene handle to unload.
        scene_handle: SceneHandle,
    },
    /// Promotes an already-loaded scene to `active_scene`, synchronizing environment and gravity.
    SetActiveScene {
        /// Target loaded scene handle.
        scene_handle: SceneHandle,
    },
    /// Updates `allow_activation` on an in-flight async scene operation.
    SetAllowActivation {
        /// Target operation ID.
        op_id: SceneOpId,
        /// New activation gate flag.
        allow: bool,
    },
    /// Cancels an active preload/upload operation, releasing staging pins immediately.
    CancelOp {
        /// Target operation ID.
        op_id: SceneOpId,
    },
    /// Attaches or clears `PersistAcrossScenes` across an entity's full `Children` subtree.
    SetPersistAcrossScenes {
        /// Root entity to promote or demote.
        entity: Entity,
        /// `true` to mark persistent, `false` to clear persistence across the subtree.
        persist: bool,
        /// Deduplication policy applied when `persist == true`.
        policy: PersistPolicy,
    },
    /// Moves an entity's full `Children` subtree into a loaded destination scene.
    MoveEntityToScene {
        /// Root entity of the subtree to relocate.
        entity: Entity,
        /// Loaded target scene handle (or `SceneHandle::PERSISTENT`).
        target_scene: SceneHandle,
    },
    /// Writes or overwrites a persistent session entry (flushed immediately at Gate 1 after `on_destroy`).
    SessionSet {
        /// Key string bounded by `MAX_SESSION_KEY_LEN`.
        key: String,
        /// Typed value bounded by `MAX_SESSION_BYTES`.
        value: SessionValue,
    },
    /// Deletes a persistent session key (flushed immediately at Gate 1 after `on_destroy`).
    SessionRemove {
        /// Key to remove.
        key: String,
    },
    /// Clears all entries in `SessionStore` (flushed immediately at Gate 1 after `on_destroy`).
    SessionClear,
    /// Writes a travel parameter into `pending_travel_params` (flushed immediately at Gate 1).
    SetTravelParam {
        /// Parameter key.
        key: String,
        /// Parameter value.
        value: SessionValue,
    },
}

impl SceneCommand {
    /// Returns `true` for session/travel-parameter mutations that execute at Intermediate Gate 1
    /// immediately after `on_destroy`, bypassing structural re-entrancy deferral.
    #[inline]
    #[must_use]
    pub const fn is_session_mutation(&self) -> bool {
        matches!(
            self,
            Self::SessionSet { .. }
                | Self::SessionRemove { .. }
                | Self::SessionClear
                | Self::SetTravelParam { .. }
        )
    }
}

/// Canonical ordered lifecycle notifications emitted during [`super::executor::flush_scene_transitions`].
///
/// Order during activation: `Unloading -> Destroy -> Unloaded -> Awake -> Loaded ->
/// ActiveSceneChanged -> Start`.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneLifecycleEvent {
    /// Fired immediately before despawning entities belonging to `handle`.
    Unloading {
        /// Scene being unloaded.
        handle: SceneHandle,
        /// Scene display name.
        name: String,
    },
    /// Fired for entities about to be despawned while their ECS components remain readable.
    Destroy {
        /// Exact list of non-persistent entities slated for teardown.
        entities: Vec<Entity>,
    },
    /// Fired immediately after teardown and selective subsystem pruning complete.
    Unloaded {
        /// Unloaded scene handle.
        handle: SceneHandle,
        /// Unloaded scene display name.
        name: String,
    },
    /// Fired on newly spawned entities right after `StagingAssetPins` release and Gate 2 cache sync.
    Awake {
        /// Entities spawned during this transition.
        entities: Vec<Entity>,
    },
    /// Broadcast after `Awake` so persistent managers can inspect the new scene prior to `Start`.
    Loaded {
        /// Newly loaded scene handle.
        handle: SceneHandle,
        /// Display name of the newly loaded scene.
        name: String,
        /// `Single` or `Additive` load mode.
        mode: SceneLoadMode,
    },
    /// Fired whenever the authoritative `active_scene` handle changes.
    ActiveSceneChanged {
        /// Previous active scene handle (`INVALID` on initial load).
        prev: SceneHandle,
        /// New active scene handle.
        next: SceneHandle,
    },
    /// Fired on newly spawned entities after `Loaded` and `ActiveSceneChanged`.
    Start {
        /// Entities spawned during this transition.
        entities: Vec<Entity>,
    },
    /// Fired when a scene load/unload operation fails safely without destroying the live scene.
    LoadFailed {
        /// Operation ID that failed.
        op_id: SceneOpId,
        /// Target path or query string.
        target: String,
        /// Typed error discriminator.
        error_code: SceneErrorCode,
    },
}

/// Compact read-only summary of one loaded scene mirrored inside [`SceneReadSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneSummarySnapshot {
    /// Runtime handle.
    pub handle: SceneHandle,
    /// Display name.
    pub name: String,
    /// Sanitized VFS-relative path.
    pub path: String,
    /// `true` for 2D scenes.
    pub is_2d: bool,
    /// `true` when active.
    pub is_active: bool,
    /// Non-persistent entity count.
    pub entity_count: usize,
}

/// Read-only snapshot synchronized at Intermediate Gate 2 (before `on_awake`/`on_scene_loaded`/
/// `on_start`) and again at end-of-flush so scripts always observe consistent state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneReadSnapshot {
    /// Active scene handle (`INVALID` when uninitialized).
    pub active_scene: SceneHandle,
    /// Active scene display name.
    pub active_name: String,
    /// Active scene VFS-relative path.
    pub active_path: String,
    /// All currently loaded scenes ordered by handle.
    pub loaded_scenes: Vec<SceneSummarySnapshot>,
    /// Operation progress snapshots keyed by [`SceneOpId`].
    pub ops: BTreeMap<SceneOpId, SceneOpRecord>,
    /// Read-only mirror of persistent `SessionStore` entries.
    pub session_entries: BTreeMap<String, SessionValue>,
    /// Read-only mirror of committed `active_travel_params`.
    pub active_travel_params: BTreeMap<String, SessionValue>,
}
