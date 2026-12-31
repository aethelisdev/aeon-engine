// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Authoritative multi-scene runtime state container ([`SceneRuntimeManager`]) managing loaded
//! scenes, per-scene chunk streaming, in-flight preload jobs, staging asset pins, re-entrancy
//! deferral, and `last-Single-wins` cancellation.

use super::session_store::SessionStore;
use super::types::{
    LoadedSceneInfo, SceneCommand, SceneErrorCode, SceneOpRecord, SceneOpState, SceneReadSnapshot,
    SceneSummarySnapshot,
};
use ae_assets::{DecodedScenePayload, ScenePreloadHandle};
use ae_plugin_api::{
    EntityGuid, SceneEnvironmentSettings, SceneHandle, SceneIdAllocator, SceneLoadMode, SceneOpId,
};
use ae_renderer::asset::AssetManager;
use ae_scene::{RuntimeStreamingManager, StagedGpuUploadQueue, StagingAssetPins};
use ae_world::{ProjectSceneManifest, SceneTarget, VfsProvider, sanitize_virtual_path};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

/// Active asynchronous preload, staging pin set, and sliced GPU upload queue for one [`SceneOpId`].
pub struct InFlightSceneOp {
    /// Background `rayon` VFS preload handle (`None` once payload arrived or failed).
    pub preload: Option<ScenePreloadHandle>,
    /// `true` while `AssetManager::begin_preload_guard()` is held by this operation.
    pub holds_preload_guard: bool,
    /// Decoded CPU payload awaiting GPU upload / activation.
    pub payload: Option<DecodedScenePayload>,
    /// Temporary `+1` refcount pins protecting shared GPU assets until activation or cancel.
    pub staging_pins: StagingAssetPins,
    /// Sliced main-thread buffer/texture/shader upload queue.
    pub upload_queue: Option<StagedGpuUploadQueue>,
    /// Final target `B` when this operation is executing the intermediate `TransitionScene` stage.
    pub transition_final_target: Option<SceneTarget>,
    /// Whether final target `B` should use background async preloading.
    pub transition_final_async_preload: bool,
    /// Activation gate passed forward from `TransitionScene` stage to final target `B`.
    pub transition_final_allow_activation: bool,
}

impl InFlightSceneOp {
    pub(super) fn new(
        preload: ScenePreloadHandle,
        transition_final_target: Option<SceneTarget>,
        transition_final_async_preload: bool,
        transition_final_allow_activation: bool,
    ) -> Self {
        Self {
            preload: Some(preload),
            holds_preload_guard: true,
            payload: None,
            staging_pins: StagingAssetPins::new(),
            upload_queue: None,
            transition_final_target,
            transition_final_async_preload,
            transition_final_allow_activation,
        }
    }

    /// Cancels background work, clears upload queues, and releases any guard/staging pins safely.
    pub fn abort(&mut self, assets: &mut AssetManager) {
        if let Some(preload) = self.preload.take() {
            preload.cancel();
        }
        if let Some(ref mut queue) = self.upload_queue {
            queue.cancel();
        }
        self.upload_queue = None;
        self.payload = None;
        self.staging_pins.release_all(assets);
        if self.holds_preload_guard {
            self.holds_preload_guard = false;
            let _ = assets.end_preload_guard();
        }
    }
}

/// Top-level scene lifecycle orchestrator owned by [`crate::SimulationHost`].
pub struct SceneRuntimeManager {
    pub(super) allocator: SceneIdAllocator,
    pub(super) vfs: Option<Arc<dyn VfsProvider>>,
    pub(super) manifest: Option<ProjectSceneManifest>,
    pub(super) known_component_hashes: Option<HashSet<u64>>,
    pub(super) loaded_scenes: BTreeMap<SceneHandle, LoadedSceneInfo>,
    pub(super) active_scene: SceneHandle,
    /// Per-scene chunk streaming managers (`is_partitioned == true` scenes only).
    pub streaming_managers: BTreeMap<SceneHandle, RuntimeStreamingManager>,
    /// Quota-bounded cross-scene session store and double-buffered travel parameters.
    pub session: SessionStore,
    pub(super) ops: BTreeMap<SceneOpId, SceneOpRecord>,
    pub(super) in_flight_jobs: BTreeMap<SceneOpId, InFlightSceneOp>,
    pub(super) pending_commands: VecDeque<SceneCommand>,
    pub(super) deferred_commands: VecDeque<SceneCommand>,
    pub(super) in_transition_hooks: bool,
    /// Signals `play_step` to clamp the very first frame `dt <= 1/60s` and reset the fixed accumulator.
    pub post_transition_dt_clamp: bool,
    pub(super) buffer_texture_budget_ms: f32,
    pub(super) max_pipelines_per_frame: usize,
    pub(super) snapshot_revision: u64,
    pub(super) last_snapshot: SceneReadSnapshot,
}

impl Default for SceneRuntimeManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Descriptor configuring [`SceneRuntimeManager::init_from_active_world`].
pub struct InitialActiveWorldDesc<'a> {
    /// Active VFS backend (`DiskVFS`, `.aepak`, or Android APK bundle).
    pub vfs: Option<Arc<dyn VfsProvider>>,
    /// Optional project scene manifest from `aeon_project.json`.
    pub manifest: Option<ProjectSceneManifest>,
    /// Sanitized VFS-relative path to the active `.aeworld` archive.
    pub world_path: &'a str,
    /// Persistent GUID from the loaded `.aeworld` header.
    pub world_guid: EntityGuid,
    /// `true` when the active world runs in 2D mode.
    pub is_2d: bool,
    /// Cubic spatial cell size in world units.
    pub cell_size: f32,
    /// `true` when the active world uses chunk streaming.
    pub is_partitioned: bool,
    /// Initial count of non-persistent entities in the active world.
    pub entity_count: usize,
    /// Initial atmosphere, lighting, post-process, and gravity snapshot.
    pub environment: SceneEnvironmentSettings,
}

impl SceneRuntimeManager {
    /// Creates an empty uninitialized scene runtime manager.
    #[must_use]
    pub fn new() -> Self {
        Self {
            allocator: SceneIdAllocator::new(),
            vfs: None,
            manifest: None,
            known_component_hashes: None,
            loaded_scenes: BTreeMap::new(),
            active_scene: SceneHandle::INVALID,
            streaming_managers: BTreeMap::new(),
            session: SessionStore::new(),
            ops: BTreeMap::new(),
            in_flight_jobs: BTreeMap::new(),
            pending_commands: VecDeque::new(),
            deferred_commands: VecDeque::new(),
            in_transition_hooks: false,
            post_transition_dt_clamp: false,
            buffer_texture_budget_ms: ae_scene::DEFAULT_BUFFER_TEXTURE_BUDGET_MS,
            max_pipelines_per_frame: ae_scene::DEFAULT_MAX_PIPELINES_PER_FRAME,
            snapshot_revision: 0,
            last_snapshot: SceneReadSnapshot::default(),
        }
    }

    /// Initializes the manager around an already-loaded active world (used on Play start and
    /// standalone runtime bootstrap).
    pub fn init_from_active_world(
        &mut self,
        desc: InitialActiveWorldDesc<'_>,
    ) -> Option<SceneHandle> {
        self.vfs = desc.vfs;
        self.manifest = desc.manifest;
        self.loaded_scenes.clear();
        self.streaming_managers.clear();
        self.ops.clear();
        self.in_flight_jobs.clear();
        self.pending_commands.clear();
        self.deferred_commands.clear();
        self.in_transition_hooks = false;
        self.post_transition_dt_clamp = false;

        let handle = self.allocator.allocate_scene_handle()?;
        let normalized_path = sanitize_virtual_path(desc.world_path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let name = display_name_from_path(&normalized_path);
        self.loaded_scenes.insert(
            handle,
            LoadedSceneInfo {
                handle,
                name,
                path: normalized_path,
                world_guid: desc.world_guid,
                is_2d: desc.is_2d,
                is_active: true,
                is_partitioned: desc.is_partitioned,
                cell_size: if desc.cell_size.is_finite() && desc.cell_size > 0.0 {
                    desc.cell_size
                } else {
                    128.0
                },
                entity_count: desc.entity_count,
                environment: desc.environment.sanitized(),
            },
        );
        self.active_scene = handle;
        self.refresh_snapshot();
        Some(handle)
    }

    /// Configures an optional component type-hash allowlist forwarded to binary `.aeworld` decoding.
    pub fn set_known_component_hashes(&mut self, hashes: Option<HashSet<u64>>) {
        self.known_component_hashes = hashes;
    }

    /// Overrides the active VFS backend (used by tests and project switches).
    pub fn set_vfs(&mut self, vfs: Option<Arc<dyn VfsProvider>>) {
        self.vfs = vfs;
    }

    /// Overrides the active project scene manifest.
    pub fn set_manifest(&mut self, manifest: Option<ProjectSceneManifest>) {
        self.manifest = manifest;
    }

    /// Configures sliced GPU upload budgets for async scene transitions.
    pub fn set_upload_budgets(
        &mut self,
        buffer_texture_budget_ms: f32,
        max_pipelines_per_frame: usize,
    ) {
        self.buffer_texture_budget_ms = buffer_texture_budget_ms;
        self.max_pipelines_per_frame = max_pipelines_per_frame.max(1);
    }

    /// Allocates a lossless [`SceneOpId`] strictly within `1..=i64::MAX`.
    pub fn allocate_op_id(&mut self) -> Option<SceneOpId> {
        self.allocator.allocate_op_id()
    }

    /// Returns `true` when there are pending commands, deferred commands, or active preload jobs.
    #[inline]
    #[must_use]
    pub fn has_pending_work(&self) -> bool {
        !self.pending_commands.is_empty()
            || !self.deferred_commands.is_empty()
            || !self.in_flight_jobs.is_empty()
    }

    /// Queues `cmd`, deferring structural commands to the next frame if invoked re-entrantly from
    /// inside lifecycle hooks.
    pub fn enqueue_command(&mut self, cmd: SceneCommand) {
        if self.in_transition_hooks && !cmd.is_session_mutation() {
            self.deferred_commands.push_back(cmd);
        } else {
            self.pending_commands.push_back(cmd);
        }
    }

    /// Consumes and clears [`Self::post_transition_dt_clamp`] if set by a completed activation.
    pub fn take_post_transition_dt_clamp(&mut self) -> bool {
        std::mem::take(&mut self.post_transition_dt_clamp)
    }

    /// Returns the authoritative currently active [`SceneHandle`].
    #[inline]
    #[must_use]
    pub const fn active_scene(&self) -> SceneHandle {
        self.active_scene
    }

    /// Returns metadata for `handle`, if currently loaded.
    #[must_use]
    pub fn scene_info(&self, handle: SceneHandle) -> Option<&LoadedSceneInfo> {
        self.loaded_scenes.get(&handle)
    }

    /// Borrows all currently loaded scenes ordered deterministically by [`SceneHandle`].
    #[must_use]
    pub const fn loaded_scenes(&self) -> &BTreeMap<SceneHandle, LoadedSceneInfo> {
        &self.loaded_scenes
    }

    /// Returns the tracked record for `op_id`, if present.
    #[must_use]
    pub fn op_record(&self, op_id: SceneOpId) -> Option<&SceneOpRecord> {
        self.ops.get(&op_id)
    }

    /// Borrows the most recently synchronized [`SceneReadSnapshot`].
    #[must_use]
    pub const fn read_snapshot(&self) -> &SceneReadSnapshot {
        &self.last_snapshot
    }

    /// Returns the monotonic revision incremented whenever [`Self::last_snapshot`] changes
    /// (including `SetActiveScene` updates that do not spawn or despawn scenes).
    #[inline]
    #[must_use]
    pub const fn snapshot_revision(&self) -> u64 {
        self.snapshot_revision
    }

    /// Resolves a [`SceneTarget`] against the manifest or falls back to sanitized VFS path lookup.
    pub fn resolve_target(&self, target: &SceneTarget) -> Result<(String, String), SceneErrorCode> {
        if let Some(ref manifest) = self.manifest {
            if let Ok(resolved) = manifest.resolve_target(target) {
                return Ok((resolved.name, resolved.path));
            }
            if !matches!(target, SceneTarget::ByPath(_)) {
                return Err(SceneErrorCode::NotFound);
            }
        }
        match target {
            SceneTarget::ByPath(raw) => {
                let clean = sanitize_virtual_path(raw).map_err(|_| SceneErrorCode::InvalidPath)?;
                let path = clean.to_string_lossy().replace('\\', "/");
                if !path.to_ascii_lowercase().ends_with(".aeworld") {
                    return Err(SceneErrorCode::InvalidPath);
                }
                Ok((display_name_from_path(&path), path))
            }
            SceneTarget::ByName(_) | SceneTarget::ByBuildIndex(_) => Err(SceneErrorCode::NotFound),
        }
    }

    /// Cancels all other active `Single` operations (`last-Single-wins`), releasing staging pins
    /// and preload guards immediately.
    pub(super) fn cancel_other_single_ops(
        &mut self,
        keep_op: SceneOpId,
        assets: &mut AssetManager,
    ) {
        let to_cancel: Vec<SceneOpId> = self
            .in_flight_jobs
            .keys()
            .copied()
            .filter(|&id| {
                id != keep_op
                    && self
                        .ops
                        .get(&id)
                        .is_some_and(|rec| rec.mode == SceneLoadMode::Single)
            })
            .collect();
        for id in to_cancel {
            self.cancel_op(id, assets);
        }
    }

    /// Cancels an active operation by ID, clearing upload queues and releasing guards/pins.
    pub(super) fn cancel_op(&mut self, op_id: SceneOpId, assets: &mut AssetManager) {
        if let Some(mut job) = self.in_flight_jobs.remove(&op_id) {
            job.abort(assets);
        }
        if let Some(rec) = self.ops.get_mut(&op_id)
            && rec.state.is_active()
        {
            rec.state = SceneOpState::Cancelled;
            rec.error_code = Some(SceneErrorCode::Cancelled);
        }
    }

    /// Records a queued command as [`SceneOpState::Cancelled`] even if it was preempted before
    /// entering `manager.ops`.
    pub(super) fn record_cancelled_op(&mut self, op_id: SceneOpId, mode: SceneLoadMode) {
        if let Some(rec) = self.ops.get_mut(&op_id) {
            if rec.state.is_active() {
                rec.state = SceneOpState::Cancelled;
                rec.error_code = Some(SceneErrorCode::Cancelled);
            }
            return;
        }
        self.ops.insert(
            op_id,
            SceneOpRecord {
                op_id,
                state: SceneOpState::Cancelled,
                progress: 0.0,
                allow_activation: false,
                mode,
                target_path: String::new(),
                target_name: String::new(),
                scene_handle: SceneHandle::INVALID,
                is_transition_stage: false,
                error_code: Some(SceneErrorCode::Cancelled),
            },
        );
    }

    fn prune_finished_ops(&mut self) {
        let inactive_count = self.ops.values().filter(|r| !r.state.is_active()).count();
        if inactive_count <= ae_scripting::MAX_TRACKED_SCENE_OPS {
            return;
        }
        let mut to_drop = inactive_count - ae_scripting::MAX_TRACKED_SCENE_OPS;
        let stale_ids: Vec<SceneOpId> = self
            .ops
            .iter()
            .filter_map(|(&id, rec)| {
                if to_drop > 0 && !rec.state.is_active() {
                    to_drop -= 1;
                    Some(id)
                } else {
                    None
                }
            })
            .collect();
        for id in stale_ids {
            self.ops.remove(&id);
        }
    }

    /// Advances the host operation ID allocator floor to match any IDs already allocated by
    /// scripts through [`ae_scripting::SceneReadCache`].
    pub fn absorb_script_op_id_floor(&mut self, cache: &ae_scripting::SceneReadCache) {
        self.allocator.raise_op_id_floor(cache.next_op_id_value());
    }

    /// Recomputes [`Self::last_snapshot`] from authoritative manager and session state, bounding
    /// inactive operation history to [`ae_scripting::MAX_TRACKED_SCENE_OPS`].
    pub fn refresh_snapshot(&mut self) {
        self.prune_finished_ops();
        let active_info = self.loaded_scenes.get(&self.active_scene);
        let loaded_scenes = self
            .loaded_scenes
            .values()
            .map(|info| SceneSummarySnapshot {
                handle: info.handle,
                name: info.name.clone(),
                path: info.path.clone(),
                is_2d: info.is_2d,
                is_active: info.handle == self.active_scene,
                entity_count: info.entity_count,
            })
            .collect();
        self.last_snapshot = SceneReadSnapshot {
            active_scene: self.active_scene,
            active_name: active_info.map_or_else(String::new, |i| i.name.clone()),
            active_path: active_info.map_or_else(String::new, |i| i.path.clone()),
            loaded_scenes,
            ops: self.ops.clone(),
            session_entries: self.session.entries().clone(),
            active_travel_params: self.session.active_travel_params().clone(),
        };
        self.snapshot_revision = self.snapshot_revision.wrapping_add(1).max(1);
    }

    /// Synchronizes [`ae_scripting::SceneReadCache`] with [`Self::last_snapshot`] using
    /// bidirectional monotonic `op_id` floor alignment, skipping map/vec cloning when
    /// `snapshot_revision` already matches.
    pub fn sync_to_read_cache(&mut self, cache: &mut ae_scripting::SceneReadCache) {
        self.allocator.raise_op_id_floor(cache.next_op_id_value());
        cache.raise_op_id_floor(self.allocator.next_op_id());
        if cache.synced_revision() == self.snapshot_revision && self.snapshot_revision != 0 {
            return;
        }
        let snap = &self.last_snapshot;
        cache.set_active_scene(
            snap.active_scene,
            snap.active_name.as_str(),
            snap.active_path.as_str(),
        );
        cache.replace_loaded_scenes(snap.loaded_scenes.clone());
        cache.replace_ops(snap.ops.values().map(|rec| ae_scripting::SceneOpSnapshot {
            op_id: rec.op_id,
            state: rec.state,
            progress: rec.progress,
            allow_activation: rec.allow_activation,
            error_code: rec.error_code,
            target_path: rec.target_path.clone(),
            scene_handle: rec.scene_handle,
        }));
        cache.replace_session_maps(
            snap.session_entries.clone(),
            snap.active_travel_params.clone(),
        );
        cache.set_synced_revision(self.snapshot_revision);
    }

    /// Clears all runtime scene state and releases any in-flight preload guards/pins on mode reset.
    pub fn reset(&mut self, assets: &mut AssetManager) {
        let job_ids: Vec<SceneOpId> = self.in_flight_jobs.keys().copied().collect();
        for id in job_ids {
            if let Some(mut job) = self.in_flight_jobs.remove(&id) {
                job.abort(assets);
            }
        }
        self.loaded_scenes.clear();
        self.streaming_managers.clear();
        self.ops.clear();
        self.pending_commands.clear();
        self.deferred_commands.clear();
        self.session = SessionStore::new();
        self.active_scene = SceneHandle::INVALID;
        self.in_transition_hooks = false;
        self.post_transition_dt_clamp = false;
        self.refresh_snapshot();
    }
}

pub(super) fn display_name_from_path(path: &str) -> String {
    if path.trim().is_empty() {
        "Untitled".to_string()
    } else {
        ae_world::derive_scene_name_from_path(path)
    }
}
