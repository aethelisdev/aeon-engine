// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Quota-bounded typed session store and double-buffered travel parameters surviving `Single`
//! scene transitions without leaking stale parameters into subsequent levels.

use super::types::SceneErrorCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum number of distinct keys stored inside [`SessionStore`].
pub const MAX_SESSION_KEYS: usize = 4_096;

/// Maximum cumulative serialized byte footprint permitted in [`SessionStore`] (`4 MiB`).
pub const MAX_SESSION_BYTES: usize = 4 * 1024 * 1024;

/// Maximum UTF-8 byte length for a single session or travel-parameter key.
pub const MAX_SESSION_KEY_LEN: usize = 128;

/// Maximum byte length allowed for a single `Bytes` or `String` session value (`64 KiB`).
pub const MAX_SESSION_VALUE_BYTES: usize = 65_536;

/// Typed cross-scene value retained inside [`SessionStore`] and travel parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionValue {
    /// Boolean flag.
    Bool(bool),
    /// Lossless signed 64-bit integer.
    Int(i64),
    /// IEEE-754 double-precision float.
    Float(f64),
    /// UTF-8 string value (bounded by [`MAX_SESSION_VALUE_BYTES`]).
    String(String),
    /// 3D float vector value.
    Vec3([f32; 3]),
    /// Raw opaque byte slice (bounded by [`MAX_SESSION_VALUE_BYTES`]).
    Bytes(Vec<u8>),
}

impl SessionValue {
    /// Returns the approximate byte footprint accounted against [`MAX_SESSION_BYTES`].
    #[must_use]
    pub fn byte_len(&self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::Int(_) | Self::Float(_) => 8,
            Self::Vec3(_) => 12,
            Self::String(s) => s.len(),
            Self::Bytes(b) => b.len(),
        }
    }

    /// Validates that variable-length payloads stay within [`MAX_SESSION_VALUE_BYTES`].
    #[must_use]
    pub fn is_within_value_limit(&self) -> bool {
        self.byte_len() <= MAX_SESSION_VALUE_BYTES
    }
}

/// Persistent cross-scene key-value store paired with double-buffered `pending`/`active`
/// travel parameters.
///
/// `pending_travel_params` is intentionally **preserved** while entering an intermediate
/// `TransitionScene` so parameters set before `A -> Transition -> B` survive and merge with any
/// parameters written by the transition screen before committing into `active_travel_params` when
/// final target `B` activates.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionStore {
    entries: BTreeMap<String, SessionValue>,
    total_bytes: usize,
    pending_travel_params: BTreeMap<String, SessionValue>,
    pending_travel_bytes: usize,
    active_travel_params: BTreeMap<String, SessionValue>,
}

fn validate_key_and_value(key: &str, value: &SessionValue) -> Result<(), SceneErrorCode> {
    if key.is_empty() || key.len() > MAX_SESSION_KEY_LEN || !value.is_within_value_limit() {
        return Err(SceneErrorCode::QuotaExceeded);
    }
    Ok(())
}

impl SessionStore {
    /// Creates an empty session store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a persistent session key-value entry, enforcing key and byte quotas.
    ///
    /// # Errors
    /// Returns [`SceneErrorCode::QuotaExceeded`] when key length, key count, single value size,
    /// or total byte budget would be exceeded.
    pub fn set(&mut self, key: String, value: SessionValue) -> Result<(), SceneErrorCode> {
        validate_key_and_value(&key, &value)?;
        let new_entry_bytes = key.len().saturating_add(value.byte_len());
        let (is_existing, old_entry_bytes) = match self.entries.get(&key) {
            Some(existing) => (true, key.len().saturating_add(existing.byte_len())),
            None => (false, 0),
        };
        if !is_existing && self.entries.len() >= MAX_SESSION_KEYS {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        let next_total = self
            .total_bytes
            .saturating_sub(old_entry_bytes)
            .saturating_add(new_entry_bytes);
        if next_total > MAX_SESSION_BYTES {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        self.total_bytes = next_total;
        self.entries.insert(key, value);
        Ok(())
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

    /// Clears all persistent session entries (leaving committed travel parameters intact).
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

    /// Recomputes tracked byte totals from the stored maps (used after deserialization).
    pub fn recompute_byte_totals(&mut self) {
        self.total_bytes = self.entries.iter().fold(0usize, |acc, (k, v)| {
            acc.saturating_add(k.len()).saturating_add(v.byte_len())
        });
        self.pending_travel_bytes = self
            .pending_travel_params
            .iter()
            .fold(0usize, |acc, (k, v)| {
                acc.saturating_add(k.len()).saturating_add(v.byte_len())
            });
    }

    /// Stages a travel parameter for the next final `Single` scene transition.
    ///
    /// # Errors
    /// Returns [`SceneErrorCode::QuotaExceeded`] when key/value size, key count, or cumulative
    /// [`MAX_SESSION_BYTES`] limits would be exceeded.
    pub fn set_travel_param(
        &mut self,
        key: String,
        value: SessionValue,
    ) -> Result<(), SceneErrorCode> {
        validate_key_and_value(&key, &value)?;
        let new_entry_bytes = key.len().saturating_add(value.byte_len());
        let (is_existing, old_entry_bytes) = match self.pending_travel_params.get(&key) {
            Some(existing) => (true, key.len().saturating_add(existing.byte_len())),
            None => (false, 0),
        };
        if !is_existing && self.pending_travel_params.len() >= MAX_SESSION_KEYS {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        let next_total = self
            .pending_travel_bytes
            .saturating_sub(old_entry_bytes)
            .saturating_add(new_entry_bytes);
        if next_total > MAX_SESSION_BYTES {
            return Err(SceneErrorCode::QuotaExceeded);
        }
        self.pending_travel_bytes = next_total;
        self.pending_travel_params.insert(key, value);
        Ok(())
    }

    /// Swaps `pending_travel_params` into `active_travel_params` and clears `pending`.
    ///
    /// Called ONLY on direct `Single` transitions or final target activation (`B`) — never when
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
}
