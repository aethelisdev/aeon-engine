// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic integer symbol interning eliminating heap allocations and string comparisons
//! inside per-frame script update loops.

use std::collections::HashMap;

/// High bit marking temporary shard-local [`SymbolId`] tokens created by worker threads
/// before deterministic Phase 2 main-thread interning merges them into [`SymbolInterner`].
pub const SHARD_LOCAL_SYMBOL_BIT: u32 = 1 << 31;

/// Compact non-zero integer token representing an interned action, signal, tag, property,
/// timer, or asset path string across the script host boundary.
///
/// Zero (`0`) is reserved by [`Self::INVALID`] for FFI/WASM null sentinels. Bit 31
/// (`SHARD_LOCAL_SYMBOL_BIT`) is reserved for thread-local staging inside `WorkerOutputShard`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub u32);

impl SymbolId {
    /// Sentinel representing an empty, invalid, or un-interned symbol.
    pub const INVALID: Self = Self(0);

    /// Returns `true` when this token equals [`Self::INVALID`].
    #[inline]
    #[must_use]
    pub const fn is_invalid(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when this token is a temporary shard-local staging symbol pending Phase 2 merge.
    #[inline]
    #[must_use]
    pub const fn is_shard_local(self) -> bool {
        (self.0 & SHARD_LOCAL_SYMBOL_BIT) != 0
    }

    /// Constructs a shard-local symbol token for `local_index`, or `None` if `local_index` overflows.
    #[inline]
    #[must_use]
    pub const fn from_shard_local(local_index: usize) -> Option<Self> {
        if local_index >= SHARD_LOCAL_SYMBOL_BIT as usize {
            return None;
        }
        Some(Self(SHARD_LOCAL_SYMBOL_BIT | (local_index as u32)))
    }

    /// Extracts the zero-based local table index if [`Self::is_shard_local`] is `true`.
    #[inline]
    #[must_use]
    pub const fn shard_local_index(self) -> Option<usize> {
        if !self.is_shard_local() {
            return None;
        }
        Some((self.0 & !SHARD_LOCAL_SYMBOL_BIT) as usize)
    }
}

/// Bidirectional `String <-> SymbolId` table owned by the scripting host.
///
/// Assigns monotonically increasing `u32` IDs starting at `1` so valid symbols are always
/// non-zero and deterministic in registration order. Empty strings map safely to [`SymbolId::INVALID`].
#[derive(Debug, Default)]
pub struct SymbolInterner {
    to_id: HashMap<String, SymbolId>,
    strings: Vec<String>,
}

impl SymbolInterner {
    /// Creates an empty [`SymbolInterner`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Interns `text` and returns its stable [`SymbolId`], or [`SymbolId::INVALID`] if `text`
    /// is empty.
    ///
    /// Reuses existing IDs without allocating if `text` has already been interned.
    pub fn intern(&mut self, text: &str) -> SymbolId {
        if text.is_empty() {
            return SymbolId::INVALID;
        }
        if let Some(&id) = self.to_id.get(text) {
            return id;
        }
        let next_raw = u32::try_from(self.strings.len() + 1).unwrap_or(SHARD_LOCAL_SYMBOL_BIT);
        if next_raw >= SHARD_LOCAL_SYMBOL_BIT {
            return SymbolId::INVALID;
        }
        let id = SymbolId(next_raw);
        let owned = text.to_owned();
        self.strings.push(owned.clone());
        self.to_id.insert(owned, id);
        id
    }

    /// Looks up the [`SymbolId`] for `text` without inserting or allocating if absent.
    #[must_use]
    pub fn get(&self, text: &str) -> Option<SymbolId> {
        if text.is_empty() {
            return None;
        }
        self.to_id.get(text).copied()
    }

    /// Resolves `id` back to its string slice, or `None` for [`SymbolId::INVALID`] or unknown IDs.
    #[must_use]
    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        if id.is_invalid() || id.is_shard_local() {
            return None;
        }
        let idx = id.0.checked_sub(1)? as usize;
        self.strings.get(idx).map(String::as_str)
    }

    /// Returns the total count of distinct non-empty symbols interned so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// Returns `true` when no symbols have been interned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// Clears all interned symbols (typically only on hard engine reset).
    pub fn clear(&mut self) {
        self.to_id.clear();
        self.strings.clear();
    }
}
