// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Quota-bounded typed session store and double-buffered travel parameters surviving `Single`
//! scene transitions without leaking stale parameters into subsequent levels.

use super::types::{
    MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES, SceneErrorCode, SessionValue, sanitize_session_key,
    sanitize_session_value,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Persistent cross-scene key-value store paired with double-buffered `pending`/`active`
/// travel parameters.
///
/// `pending_travel_params` is intentionally preserved while entering an intermediate
/// `TransitionScene` so parameters set before `A -> Transition -> B` survive and merge with any
/// parameters written by the transition screen before committing into `active_travel_params` when
/// final target `B` activates.
///
/// Byte counters (`total_bytes`, `pending_travel_bytes`) are skipped during serialization so
/// untrusted payloads cannot spoof quota usage; call [`Self::validate_and_recompute`] (or
/// [`Self::recompute_byte_totals`]) immediately after deserializing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionStore {
    entries: BTreeMap<String, SessionValue>,
    #[serde(skip)]
    total_bytes: usize,
    pending_travel_params: BTreeMap<String, SessionValue>,
    #[serde(skip)]
    pending_travel_bytes: usize,
    active_travel_params: BTreeMap<String, SessionValue>,
}

fn validate_key_and_value(
    key: &str,
    value: SessionValue,
) -> Result<(String, SessionValue), SceneErrorCode> {
    let clean_key = sanitize_session_key(key).ok_or(SceneErrorCode::QuotaExceeded)?;
    let clean_val = sanitize_session_value(value).ok_or(SceneErrorCode::QuotaExceeded)?;
    Ok((clean_key, clean_val))
}

fn insert_with_quota(
    map: &mut BTreeMap<String, SessionValue>,
    tracked_bytes: &mut usize,
    key: String,
    value: SessionValue,
) -> Result<(), SceneErrorCode> {
    let (key, value) = validate_key_and_value(&key, value)?;
    let new_entry_bytes = key.len().saturating_add(value.byte_len());
    let (is_existing, old_entry_bytes) = match map.get(&key) {
        Some(existing) => (true, key.len().saturating_add(existing.byte_len())),
        None => (false, 0),
    };
    if !is_existing && map.len() >= MAX_SESSION_KEYS {
        return Err(SceneErrorCode::QuotaExceeded);
    }
    let next_total = tracked_bytes
        .saturating_sub(old_entry_bytes)
        .saturating_add(new_entry_bytes);
    if next_total > MAX_SESSION_STORE_BYTES {
        return Err(SceneErrorCode::QuotaExceeded);
    }
    *tracked_bytes = next_total;
    map.insert(key, value);
    Ok(())
}

fn map_byte_total(map: &BTreeMap<String, SessionValue>) -> usize {
    map.iter().fold(0usize, |acc, (k, v)| {
        acc.saturating_add(k.len()).saturating_add(v.byte_len())
    })
}

fn validate_map(map: &BTreeMap<String, SessionValue>) -> Result<usize, SceneErrorCode> {
    if map.len() > MAX_SESSION_KEYS {
        return Err(SceneErrorCode::QuotaExceeded);
    }
    let mut total = 0usize;
    for (k, v) in map {
        let clean_key = sanitize_session_key(k).ok_or(SceneErrorCode::QuotaExceeded)?;
        if clean_key != *k {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        if sanitize_session_value(v.clone()).is_none() {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        total = total.saturating_add(k.len()).saturating_add(v.byte_len());
        if total > MAX_SESSION_STORE_BYTES {
            return Err(SceneErrorCode::QuotaExceeded);
        }
    }
    Ok(total)
}

impl SessionStore {
    /// Creates an empty session store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a persistent session key-value entry, enforcing key trimming,
    /// whitespace-only rejection, finite-value checks, and per-store quotas.
    ///
    /// # Errors
    /// Returns [`SceneErrorCode::QuotaExceeded`] when key length, key count, control chars,
    /// whitespace-only keys, non-finite floats, single value size, or total store byte budget
    /// would be violated.
    pub fn set(&mut self, key: String, value: SessionValue) -> Result<(), SceneErrorCode> {
        insert_with_quota(&mut self.entries, &mut self.total_bytes, key, value)
    }

    /// Looks up a persistent session value by key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&SessionValue> {
        self.entries.get(key)
    }

    /// Returns `true` if `key` exists in persistent session storage.
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Removes a key from persistent session storage and frees its byte accounting.
    pub fn remove(&mut self, key: &str) -> Option<SessionValue> {
        let removed = self.entries.remove(key)?;
        let freed = key.len().saturating_add(removed.byte_len());
        self.total_bytes = self.total_bytes.saturating_sub(freed);
        Some(removed)
    }

    /// Clears all persistent session entries while preserving both `pending_travel_params` and
    /// `active_travel_params`.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    /// Returns the number of stored persistent session keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when persistent session storage holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the tracked cumulative byte footprint of persistent session entries.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Borrows all persistent session entries ordered deterministically by key.
    #[must_use]
    pub const fn entries(&self) -> &BTreeMap<String, SessionValue> {
        &self.entries
    }

    /// Recomputes tracked byte totals from the stored maps (used after trusted deserialization).
    pub fn recompute_byte_totals(&mut self) {
        self.total_bytes = map_byte_total(&self.entries);
        self.pending_travel_bytes = map_byte_total(&self.pending_travel_params);
    }

    /// Validates all keys, finite values, key counts, and byte budgets across `entries`,
    /// `pending_travel_params`, and `active_travel_params`, updating cached byte totals on success.
    ///
    /// # Errors
    /// Returns [`SceneErrorCode::QuotaExceeded`] if any stored map violates sanitization or quota
    /// invariants.
    pub fn validate_and_recompute(&mut self) -> Result<(), SceneErrorCode> {
        let entries_bytes = validate_map(&self.entries)?;
        let pending_bytes = validate_map(&self.pending_travel_params)?;
        let _active_bytes = validate_map(&self.active_travel_params)?;
        self.total_bytes = entries_bytes;
        self.pending_travel_bytes = pending_bytes;
        Ok(())
    }

    /// Stages a travel parameter for the next final `Single` scene transition.
    ///
    /// # Errors
    /// Returns [`SceneErrorCode::QuotaExceeded`] when key/value size, key count, control chars,
    /// whitespace-only keys, non-finite floats, or cumulative [`MAX_SESSION_STORE_BYTES`] limits
    /// would be violated.
    pub fn set_travel_param(
        &mut self,
        key: String,
        value: SessionValue,
    ) -> Result<(), SceneErrorCode> {
        insert_with_quota(
            &mut self.pending_travel_params,
            &mut self.pending_travel_bytes,
            key,
            value,
        )
    }

    /// Swaps `pending_travel_params` into `active_travel_params` and clears `pending`.
    ///
    /// Called only on direct `Single` transitions or final target activation (`B`) — never when
    /// entering an intermediate `TransitionScene`.
    pub fn commit_travel_params(&mut self) {
        self.active_travel_params = std::mem::take(&mut self.pending_travel_params);
        self.pending_travel_bytes = 0;
    }

    /// Returns the tracked cumulative byte footprint of `pending_travel_params`.
    #[must_use]
    pub const fn pending_travel_bytes(&self) -> usize {
        self.pending_travel_bytes
    }

    /// Looks up a committed travel parameter visible to the currently active scene.
    #[must_use]
    pub fn active_travel_param(&self, key: &str) -> Option<&SessionValue> {
        self.active_travel_params.get(key)
    }

    /// Borrows pending travel parameters staged for the upcoming target scene.
    #[must_use]
    pub const fn pending_travel_params(&self) -> &BTreeMap<String, SessionValue> {
        &self.pending_travel_params
    }

    /// Borrows committed travel parameters active for the current scene.
    #[must_use]
    pub const fn active_travel_params(&self) -> &BTreeMap<String, SessionValue> {
        &self.active_travel_params
    }

    #[cfg(test)]
    pub(super) fn inject_raw_entry_for_test(&mut self, key: String, value: SessionValue) {
        self.entries.insert(key, value);
    }
}
