// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Archetype-level chunk metadata and scoped contiguous component slice access.
//!
//! Isolates callers from third-party archetype and runtime borrow-guard types while enabling
//! zero-copy slice inspection and `O(1)` archetype-level tag filtering (such as `has::<Hidden>()`).

use crate::component::Component;
use crate::query::EcsQuery;

/// Read-only view over a single contiguous ECS archetype storage block.
///
/// Allows callers to check structural membership (`has`, `satisfies`) once per archetype instead
/// of per entity, and read contiguous component slices cleanly inside scoped callbacks.
pub struct ArchetypeChunk<'w> {
    inner: &'w hecs::Archetype,
}

impl<'w> ArchetypeChunk<'w> {
    #[inline]
    pub(crate) const fn from_raw(inner: &'w hecs::Archetype) -> Self {
        Self { inner }
    }

    /// Returns the number of live entities stored contiguously inside this archetype chunk.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len() as usize
    }

    /// Returns `true` when this archetype currently contains zero entities.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Returns `true` in `O(1)` if entities in this archetype carry component type `T`.
    #[must_use]
    #[inline]
    pub fn has<T: Component>(&self) -> bool {
        self.inner.has::<T>()
    }

    /// Returns `true` when this archetype satisfies query descriptor `Q`.
    #[must_use]
    #[inline]
    pub fn satisfies<Q: EcsQuery>(&self) -> bool {
        self.inner.satisfies::<Q::Raw>()
    }

    /// Returns the raw entity slot IDs aligned index-for-index with component slices in this chunk.
    #[must_use]
    #[inline]
    pub fn entity_ids(&self) -> &[u32] {
        self.inner.ids()
    }

    /// Inspects the contiguous `&[T]` component column for this archetype inside `visitor`,
    /// returning `None` if component `T` is absent from the archetype.
    ///
    /// Scopes storage borrows inside `visitor` so runtime column guards are never exposed.
    #[inline]
    pub fn inspect_column<T: Component, R>(&self, visitor: impl FnOnce(&[T]) -> R) -> Option<R> {
        let col = self.inner.get::<&T>()?;
        Some(visitor(&col))
    }
}
