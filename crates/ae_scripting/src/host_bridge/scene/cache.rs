// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Lock-free `Sync` read cache mirroring active scene metadata, operation progress snapshots,
//! read-only session/travel entries, and a monotonic lossless `1..=i64::MAX` operation ID counter.

use super::session::SessionStore;
use super::types::{SceneOpSnapshot, SceneOpState, SceneSummary, SessionValue, SessionValueRef};
use crate::host_bridge::sorted_table::{sorted_get_ref, sorted_upsert};
use ae_plugin_api::{MAX_SAFE_I64_SCENE_ID, SceneHandle, SceneOpId};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Read-only scene and session snapshot stored inside [`crate::ExtensionReadRegistry`].
///
/// Refreshed by the runtime host at Intermediate Gate 2 (before `on_awake`, `on_scene_loaded`,
/// and `on_start`) and again at end-of-flush so scripts always observe consistent scene state.
pub struct SceneReadCache {
    active_scene: SceneHandle,
    active_name: String,
    active_path: String,
    loaded_scenes: Vec<SceneSummary>,
    ops: Vec<(SceneOpId, SceneOpSnapshot)>,
    session_entries: BTreeMap<String, SessionValue>,
    active_travel_params: BTreeMap<String, SessionValue>,
    next_op_id: AtomicU64,
}

impl Default for SceneReadCache {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SceneReadCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneReadCache")
            .field("active_scene", &self.active_scene)
            .field("active_name", &self.active_name)
            .field("loaded_count", &self.loaded_scenes.len())
            .field("op_count", &self.ops.len())
            .field("session_key_count", &self.session_entries.len())
            .field("travel_param_count", &self.active_travel_params.len())
            .field("next_op_id", &self.next_op_id.load(Ordering::Relaxed))
            .finish()
    }
}

impl SceneReadCache {
    /// Creates an empty [`SceneReadCache`] with its monotonic `op_id` counter initialized at `1`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_scene: SceneHandle::INVALID,
            active_name: String::new(),
            active_path: String::new(),
            loaded_scenes: Vec::new(),
            ops: Vec::new(),
            session_entries: BTreeMap::new(),
            active_travel_params: BTreeMap::new(),
            next_op_id: AtomicU64::new(1),
        }
    }

    /// Allocates the next strictly monotonic lossless [`SceneOpId`] (`1..=i64::MAX`) without locks.
    ///
    /// Safe for concurrent calls across parallel `std::thread::scope` script workers. Returns
    /// `None` if `i64::MAX` would be exceeded.
    pub fn allocate_op_id(&self) -> Option<SceneOpId> {
        let mut current = self.next_op_id.load(Ordering::Relaxed);
        loop {
            if current == 0 || current > MAX_SAFE_I64_SCENE_ID {
                return None;
            }
            let next = current.checked_add(1).unwrap_or(MAX_SAFE_I64_SCENE_ID + 1);
            match self.next_op_id.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(SceneOpId(current)),
                Err(observed) => current = observed,
            }
        }
    }

    /// Monotonically raises the internal `op_id` counter floor so script-allocated and
    /// host-allocated [`SceneOpId`] sequences never collide.
    pub fn raise_op_id_floor(&self, min_next: u64) {
        if min_next == 0 {
            return;
        }
        let clamped = min_next.min(MAX_SAFE_I64_SCENE_ID + 1);
        let mut current = self.next_op_id.load(Ordering::Relaxed);
        while current < clamped {
            match self.next_op_id.compare_exchange_weak(
                current,
                clamped,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(observed) => current = observed,
            }
        }
    }

    /// Clears mirrored scene, op, and session snapshots while preserving backing `Vec` capacity
    /// and leaving the monotonic `op_id` counter intact.
    pub fn clear_snapshot(&mut self) {
        self.active_scene = SceneHandle::INVALID;
        self.active_name.clear();
        self.active_path.clear();
        self.loaded_scenes.clear();
        self.ops.clear();
        self.session_entries.clear();
        self.active_travel_params.clear();
    }

    /// Updates active scene identity fields.
    pub fn set_active_scene(
        &mut self,
        handle: SceneHandle,
        name: impl Into<String>,
        path: impl Into<String>,
    ) {
        self.active_scene = handle;
        self.active_name = name.into();
        self.active_path = path.into();
    }

    /// Replaces the loaded scene list, sorting deterministically by [`SceneSummary::handle`].
    pub fn replace_loaded_scenes(&mut self, mut scenes: Vec<SceneSummary>) {
        scenes.sort_by_key(|s| s.handle);
        self.loaded_scenes = scenes;
    }

    /// Inserts or updates a single operation snapshot while keeping sorted lookup order.
    pub fn upsert_op(&mut self, snapshot: SceneOpSnapshot) {
        if snapshot.op_id.is_valid() {
            let next_floor = snapshot.op_id.0.saturating_add(1);
            self.raise_op_id_floor(next_floor);
            sorted_upsert(&mut self.ops, snapshot.op_id, snapshot);
        }
    }

    /// Replaces all tracked operation snapshots while preserving backing `Vec` capacity.
    pub fn replace_ops(&mut self, ops: impl IntoIterator<Item = SceneOpSnapshot>) {
        self.ops.clear();
        for op in ops {
            self.upsert_op(op);
        }
    }

    /// Mirrors persistent session entries and committed travel parameters from `store`.
    pub fn replace_session_from_store(&mut self, store: &SessionStore) {
        self.session_entries.clone_from(store.entries());
        self.active_travel_params
            .clone_from(store.active_travel_params());
    }

    /// Mirrors already-cloned session and travel-parameter maps directly into the cache.
    pub fn replace_session_maps(
        &mut self,
        session_entries: BTreeMap<String, SessionValue>,
        active_travel_params: BTreeMap<String, SessionValue>,
    ) {
        self.session_entries = session_entries;
        self.active_travel_params = active_travel_params;
    }

    /// Returns the currently active [`SceneHandle`] (`INVALID` when uninitialized).
    #[must_use]
    pub const fn active_scene(&self) -> SceneHandle {
        self.active_scene
    }

    /// Returns the active scene display alias.
    #[must_use]
    pub fn active_name(&self) -> &str {
        &self.active_name
    }

    /// Returns the active scene sanitized VFS-relative `.aeworld` path.
    #[must_use]
    pub fn active_path(&self) -> &str {
        &self.active_path
    }

    /// Returns all currently loaded scenes sorted deterministically by handle.
    #[must_use]
    pub fn loaded_scenes(&self) -> &[SceneSummary] {
        &self.loaded_scenes
    }

    /// Returns the number of currently loaded scenes.
    #[must_use]
    pub fn loaded_count(&self) -> usize {
        self.loaded_scenes.len()
    }

    /// Looks up a loaded scene summary by handle.
    #[must_use]
    pub fn find_scene_by_handle(&self, handle: SceneHandle) -> Option<&SceneSummary> {
        if !handle.is_valid() {
            return None;
        }
        self.loaded_scenes
            .binary_search_by_key(&handle, |s| s.handle)
            .ok()
            .map(|idx| &self.loaded_scenes[idx])
    }

    /// Returns `true` when any loaded scene matches `name_or_path` (case-insensitive alias or
    /// slash-normalized path).
    #[must_use]
    pub fn is_scene_loaded(&self, name_or_path: &str) -> bool {
        let needle = name_or_path.trim();
        if needle.is_empty() {
            return false;
        }
        let norm_needle = needle.replace('\\', "/");
        self.loaded_scenes.iter().any(|s| {
            s.name.eq_ignore_ascii_case(needle) || s.path.eq_ignore_ascii_case(&norm_needle)
        })
    }

    /// Looks up the snapshot for `op_id` via binary search.
    #[must_use]
    pub fn op_snapshot(&self, op_id: SceneOpId) -> Option<&SceneOpSnapshot> {
        if !op_id.is_valid() {
            return None;
        }
        sorted_get_ref(&self.ops, &op_id)
    }

    /// Returns normalized operation progress `[0.0, 1.0]` (`0.0` if unknown).
    #[must_use]
    pub fn op_progress(&self, op_id: SceneOpId) -> f32 {
        self.op_snapshot(op_id)
            .map_or(0.0, |snap| snap.progress.clamp(0.0, 1.0))
    }

    /// Returns current lifecycle state for `op_id`, if tracked.
    #[must_use]
    pub fn op_state(&self, op_id: SceneOpId) -> Option<SceneOpState> {
        self.op_snapshot(op_id).map(|snap| snap.state)
    }

    /// Returns `true` when `op_id` has completed background decode and awaits activation.
    #[must_use]
    pub fn op_is_ready(&self, op_id: SceneOpId) -> bool {
        self.op_state(op_id) == Some(SceneOpState::ReadyToActivate)
    }

    /// Looks up an owned-reference persistent session entry by key.
    #[must_use]
    pub fn session_value(&self, key: &str) -> Option<&SessionValue> {
        self.session_entries.get(key)
    }

    /// Looks up a zero-copy borrowed view of a persistent session entry by key.
    #[must_use]
    pub fn session_value_ref(&self, key: &str) -> Option<SessionValueRef<'_>> {
        self.session_entries.get(key).map(SessionValue::as_ref)
    }

    /// Returns `true` when persistent session storage contains `key`.
    #[must_use]
    pub fn has_session_key(&self, key: &str) -> bool {
        self.session_entries.contains_key(key)
    }

    /// Looks up a committed active travel parameter by key.
    #[must_use]
    pub fn travel_param(&self, key: &str) -> Option<&SessionValue> {
        self.active_travel_params.get(key)
    }

    /// Looks up a zero-copy borrowed view of a committed active travel parameter by key.
    #[must_use]
    pub fn travel_param_ref(&self, key: &str) -> Option<SessionValueRef<'_>> {
        self.active_travel_params.get(key).map(SessionValue::as_ref)
    }

    /// Borrows all mirrored persistent session entries.
    #[must_use]
    pub const fn session_entries(&self) -> &BTreeMap<String, SessionValue> {
        &self.session_entries
    }

    /// Borrows all mirrored committed travel parameters.
    #[must_use]
    pub const fn active_travel_params(&self) -> &BTreeMap<String, SessionValue> {
        &self.active_travel_params
    }
}
