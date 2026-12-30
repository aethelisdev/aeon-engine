// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` `LineRenderer` read cache registered in
//! [`crate::ExtensionReadRegistry`].

use super::types::LineSnapshot;
use crate::host_bridge::sorted_table::{sorted_get, sorted_upsert};

/// Lock-free `Sync` read-only cache of ECS `LineRenderer` metadata snapshots.
#[derive(Debug, Default)]
pub struct LineReadCache {
    lines: Vec<(u64, LineSnapshot)>,
}

impl LineReadCache {
    /// Creates an empty [`LineReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self { lines: Vec::new() }
    }

    /// Clears all cached entity snapshots while retaining backing `Vec` capacity.
    pub fn clear_lines(&mut self) {
        self.lines.clear();
    }

    /// Returns the number of cached `LineRenderer` entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Returns `true` when zero `LineRenderer` entities are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Appends one entity snapshot prior to calling [`Self::finish_populate`].
    pub fn push_snapshot_unsorted(&mut self, entity_bits: u64, snapshot: LineSnapshot) {
        self.lines.push((entity_bits, snapshot));
    }

    /// Sorts and deduplicates batch-populated entries for deterministic $O(\log N)$ lookups.
    pub fn finish_populate(&mut self) {
        self.lines.sort_unstable_by_key(|(k, _)| *k);
        self.lines.dedup_by_key(|(k, _)| *k);
    }

    /// Inserts or updates a single snapshot while keeping the table sorted by `entity_bits`.
    pub fn insert_snapshot(&mut self, entity_bits: u64, snapshot: LineSnapshot) {
        sorted_upsert(&mut self.lines, entity_bits, snapshot);
    }

    /// Looks up the frame-start [`LineSnapshot`] for `entity_bits` in $O(\log N)$ time.
    #[must_use]
    pub fn snapshot(&self, entity_bits: u64) -> Option<LineSnapshot> {
        sorted_get(&self.lines, &entity_bits)
    }
}
