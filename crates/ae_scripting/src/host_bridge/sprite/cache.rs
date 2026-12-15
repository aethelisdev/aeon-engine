// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` `SpriteRenderer` read cache (`ExtensionReadRegistry`)
//! and intra-tick shadow composition helpers (`0` steady-state heap allocations).

use super::shadow::SpriteWriteShadow;
use super::types::{SpriteSnapshot, SpriteTextureResolver};
use crate::host_bridge::sorted_table::{sorted_get, sorted_upsert};
use std::fmt;
use std::sync::Arc;

/// Resolves an entity's effective [`SpriteSnapshot`] by layering optional per-lane `shadow`
/// over the shared [`SpriteReadCache`].
///
/// Returns `None` when `entity_bits` does not possess a `SpriteRenderer` entry in `cache`.
#[must_use]
pub fn resolve_sprite_snapshot(
    entity_bits: u64,
    cache: Option<&SpriteReadCache>,
    shadow: Option<&SpriteWriteShadow>,
) -> Option<SpriteSnapshot> {
    let base = cache.and_then(|c| c.snapshot(entity_bits))?;
    match shadow.and_then(|s| s.get(entity_bits)) {
        Some(overlay) => Some(overlay.merge_into(base)),
        None => Some(base),
    }
}

/// Lock-free `Sync` read-only cache of ECS `SpriteRenderer` components registered in
/// [`crate::ExtensionReadRegistry`].
///
/// Backed by a capacity-retaining sorted `Vec<(u64, SpriteSnapshot)>` (`0` `BTreeMap` node
/// allocations; deterministic binary-search access).
pub struct SpriteReadCache {
    sprites: Vec<(u64, SpriteSnapshot)>,
    texture_resolver: Option<Arc<dyn SpriteTextureResolver>>,
}

impl Default for SpriteReadCache {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SpriteReadCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpriteReadCache")
            .field("sprite_count", &self.sprites.len())
            .field("has_texture_resolver", &self.texture_resolver.is_some())
            .finish()
    }
}

impl SpriteReadCache {
    /// Creates an empty [`SpriteReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            sprites: Vec::new(),
            texture_resolver: None,
        }
    }

    /// Clears all cached entity snapshots while retaining backing `Vec` capacity.
    pub fn clear_sprites(&mut self) {
        self.sprites.clear();
    }

    /// Returns the number of cached sprite entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sprites.len()
    }

    /// Returns `true` when zero sprite entities are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    /// Appends one entity snapshot before calling [`Self::finish_populate`].
    pub fn push_snapshot_unsorted(&mut self, entity_bits: u64, snapshot: SpriteSnapshot) {
        self.sprites.push((entity_bits, snapshot));
    }

    /// Sorts and deduplicates batch-populated entries for deterministic binary-search lookups.
    pub fn finish_populate(&mut self) {
        self.sprites.sort_unstable_by_key(|(k, _)| *k);
        self.sprites.dedup_by_key(|(k, _)| *k);
    }

    /// Inserts or updates a single snapshot while keeping the table sorted by `entity_bits`.
    pub fn insert_snapshot(&mut self, entity_bits: u64, snapshot: SpriteSnapshot) {
        sorted_upsert(&mut self.sprites, entity_bits, snapshot);
    }

    /// Looks up the frame-start ECS [`SpriteSnapshot`] for `entity_bits` in $O(\log N)$ time.
    #[must_use]
    pub fn snapshot(&self, entity_bits: u64) -> Option<SpriteSnapshot> {
        sorted_get(&self.sprites, &entity_bits)
    }

    /// Attaches a non-blocking [`SpriteTextureResolver`] implementation for runtime asset paths.
    pub fn set_texture_resolver(&mut self, resolver: Arc<dyn SpriteTextureResolver>) {
        self.texture_resolver = Some(resolver);
    }

    /// Detaches any active texture resolver.
    pub fn clear_texture_resolver(&mut self) {
        self.texture_resolver = None;
    }

    /// Returns a shared reference to the attached texture resolver, if configured.
    #[must_use]
    pub fn texture_resolver(&self) -> Option<&Arc<dyn SpriteTextureResolver>> {
        self.texture_resolver.as_ref()
    }
}
