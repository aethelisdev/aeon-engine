// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted `Vec<(K, V)>` associative helpers backed by binary search.
//!
//! Eliminates per-tick node allocations from `BTreeMap` while preserving deterministic ordering
//! and buffer capacity across `clear()` cycles.

/// Looks up a copyable value by `key` via binary search in a sorted `(K, V)` slice.
#[must_use]
pub(crate) fn sorted_get<K: Ord, V: Copy>(entries: &[(K, V)], key: &K) -> Option<V> {
    entries
        .binary_search_by(|(k, _)| k.cmp(key))
        .ok()
        .map(|idx| entries[idx].1)
}

/// Returns a shared reference to the value associated with `key`, if present.
#[must_use]
pub(crate) fn sorted_get_ref<'a, K: Ord, V>(entries: &'a [(K, V)], key: &K) -> Option<&'a V> {
    entries
        .binary_search_by(|(k, _)| k.cmp(key))
        .ok()
        .map(|idx| &entries[idx].1)
}

/// Inserts or overwrites `(key, value)` while keeping `entries` sorted by `K`.
pub(crate) fn sorted_upsert<K: Ord, V>(entries: &mut Vec<(K, V)>, key: K, value: V) {
    match entries.binary_search_by(|(k, _)| k.cmp(&key)) {
        Ok(idx) => entries[idx].1 = value,
        Err(idx) => entries.insert(idx, (key, value)),
    }
}

/// Returns a mutable reference to `key`'s entry, inserting `V::default()` in sorted position if absent.
pub(crate) fn sorted_entry_or_default<K: Ord, V: Default>(
    entries: &mut Vec<(K, V)>,
    key: K,
) -> &mut V {
    match entries.binary_search_by(|(k, _)| k.cmp(&key)) {
        Ok(idx) => &mut entries[idx].1,
        Err(idx) => {
            entries.insert(idx, (key, V::default()));
            &mut entries[idx].1
        }
    }
}

/// Removes `key` from `entries` in sorted order if present.
pub(crate) fn sorted_remove<K: Ord, V>(entries: &mut Vec<(K, V)>, key: &K) {
    if let Ok(idx) = entries.binary_search_by(|(k, _)| k.cmp(key)) {
        entries.remove(idx);
    }
}
