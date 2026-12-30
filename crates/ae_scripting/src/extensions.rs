// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Type-erased extension channels decoupling subsystem caches, deferred worker-sharded commands,
//! and hook payloads from core `ae_scripting` execution, command flushing, and shard merging.

use crate::symbols::{SymbolId, SymbolInterner};
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;

/// Deferred subsystem command capable of traveling through lock-free parallel [`crate::WorkerOutputShard`]
/// buffers, resolving shard-local [`SymbolId`] tokens in Phase 2, and inserting typed outputs into
/// [`ExtensionCommandQueue`].
///
/// Subsystems implement this trait for domain command packets so new engine features can queue
/// parallel-safe script mutations without adding variants to [`crate::ScriptCommand`].
pub trait ExtensionCommand: Any + Send + Sync {
    /// Remaps any embedded [`SymbolId`] tokens using `resolve` during deterministic shard merging.
    fn remap_symbols(&mut self, resolve: &mut dyn FnMut(SymbolId) -> SymbolId);

    /// Resolves symbol tokens against global `symbols` and appends the typed command into `queue`.
    fn push_resolved(self: Box<Self>, symbols: &SymbolInterner, queue: &mut ExtensionCommandQueue);
}

/// Heterogeneous `Sync` read-cache registry exposed through [`crate::ScriptReadView::extensions`].
///
/// Subsystems (such as animation read caches, quest trackers, or vehicle state tables) populate
/// typed caches before script execution waves without hardcoding subsystem trait objects into
/// core scripting structs.
#[derive(Default)]
pub struct ExtensionReadRegistry {
    entries: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl fmt::Debug for ExtensionReadRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionReadRegistry")
            .field("entry_count", &self.entries.len())
            .finish()
    }
}

impl ExtensionReadRegistry {
    /// Creates an empty [`ExtensionReadRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a typed read cache `value` keyed by `T`.
    pub fn insert<T: Any + Send + Sync>(&mut self, value: T) {
        self.entries.insert(TypeId::of::<T>(), Box::new(value));
    }

    /// Returns an immutable reference to the registered cache of type `T`, if present.
    #[must_use]
    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.entries
            .get(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast_ref::<T>())
    }

    /// Returns a mutable reference to the registered cache of type `T`, if present.
    pub fn get_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.entries
            .get_mut(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast_mut::<T>())
    }

    /// Returns mutable access to `T`, inserting `T::default()` if absent.
    pub fn get_or_default_mut<T: Any + Send + Sync + Default>(&mut self) -> &mut T {
        let entry = self
            .entries
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()));
        if !entry.is::<T>() {
            *entry = Box::new(T::default());
        }
        entry
            .downcast_mut::<T>()
            .unwrap_or_else(|| unreachable!("ExtensionReadRegistry entry verified to hold T"))
    }

    /// Removes and returns the registered cache of type `T`, if present.
    pub fn remove<T: Any + Send + Sync>(&mut self) -> Option<T> {
        self.entries
            .remove(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast::<T>().ok())
            .map(|boxed| *boxed)
    }

    /// Clears all registered extension caches.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Type-bucketed FIFO queue storing resolved subsystem extension commands (`Vec<T>`) drained by
/// owning systems after script execution phases.
///
/// Reuses per-type backing `Vec<T>` allocations across frames via [`Self::drain`].
#[derive(Default)]
pub struct ExtensionCommandQueue {
    queues: HashMap<TypeId, Box<dyn Any + Send>>,
    pools: HashMap<TypeId, Box<dyn Any + Send>>,
}

impl fmt::Debug for ExtensionCommandQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionCommandQueue")
            .field("queue_count", &self.queues.len())
            .field("pool_count", &self.pools.len())
            .finish()
    }
}

impl ExtensionCommandQueue {
    /// Creates an empty [`ExtensionCommandQueue`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `cmd` into the FIFO queue bucket for `T` without cloning or trait-object dispatch.
    pub fn push<T: Any + Send>(&mut self, cmd: T) {
        let slot = self
            .queues
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(Vec::<T>::new()));
        if let Some(vec) = slot.downcast_mut::<Vec<T>>() {
            vec.push(cmd);
        }
    }

    /// Borrows queued commands of type `T` without draining them from the bucket.
    #[must_use]
    pub fn slice<T: Any + Send>(&self) -> Option<&[T]> {
        self.queues
            .get(&TypeId::of::<T>())
            .and_then(|slot| slot.downcast_ref::<Vec<T>>())
            .map(Vec::as_slice)
    }

    /// Drains all queued commands of type `T` in exact FIFO emission order while preserving the
    /// type bucket entry for subsequent frames.
    pub fn drain<T: Any + Send>(&mut self) -> Vec<T> {
        self.queues
            .get_mut(&TypeId::of::<T>())
            .and_then(|slot| slot.downcast_mut::<Vec<T>>())
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Pops a recycled buffer `T` from the type-keyed pool, or returns `T::default()` if empty.
    pub fn take_buffer<T: Any + Send + Default>(&mut self) -> T {
        self.pools
            .get_mut(&TypeId::of::<T>())
            .and_then(|slot| slot.downcast_mut::<Vec<T>>())
            .and_then(Vec::pop)
            .unwrap_or_default()
    }

    /// Returns a caller-cleared backing buffer `T` to the type-keyed pool when retained count is
    /// strictly below `max_retained`. Passing `max_retained == 0` drops `buf` immediately without
    /// allocating a pool bucket.
    pub fn recycle_buffer<T: Any + Send>(&mut self, buf: T, max_retained: usize) {
        if max_retained == 0 {
            return;
        }
        let slot = self
            .pools
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(Vec::<T>::new()));
        if let Some(vec) = slot.downcast_mut::<Vec<T>>()
            && vec.len() < max_retained
        {
            vec.push(buf);
        }
    }

    /// Returns the number of recycled buffers of type `T` currently retained in the pool.
    #[must_use]
    pub fn buffer_pool_len<T: Any + Send>(&self) -> usize {
        self.pools
            .get(&TypeId::of::<T>())
            .and_then(|slot| slot.downcast_ref::<Vec<T>>())
            .map_or(0, Vec::len)
    }

    /// Clears all queued extension buckets and recycled buffer pools (typically only on Play-session stop/reset).
    pub fn clear(&mut self) {
        self.queues.clear();
        self.pools.clear();
    }
}
