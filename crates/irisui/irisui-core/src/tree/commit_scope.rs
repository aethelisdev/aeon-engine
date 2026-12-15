// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Change and commit observation scopes plus type-erased baseline storage on [`UiTree`].

use std::any::Any;
use std::sync::Arc;

use super::arena::UiTree;

/// Type-erased, cloneable baseline snapshot captured at the start of an active continuous
/// gesture or un-submitted text edit for declarative `edit_snapshot_committed` scopes.
#[derive(Clone)]
pub(super) struct SnapshotOriginSlot {
    pub(super) tag: u64,
    pub(super) value: Arc<dyn Any + Send + Sync>,
}

impl std::fmt::Debug for SnapshotOriginSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapshotOriginSlot")
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

#[inline]
fn clear_scope_bit(mask: &mut u64, depth: u32) {
    if depth < 64 {
        *mask &= !(1_u64 << depth);
    }
}

#[inline]
fn set_active_scope_bits(mask: &mut u64, depth: u32) {
    let active = depth.min(64);
    if active == 64 {
        *mask = u64::MAX;
    } else if active > 0 {
        *mask |= (1_u64 << active) - 1;
    }
}

#[inline]
fn take_scope_bit(mask: &mut u64, depth: u32) -> bool {
    if depth < 64 {
        let bit = 1_u64 << depth;
        let hit = (*mask & bit) != 0;
        *mask &= !bit;
        hit
    } else {
        false
    }
}

impl UiTree {
    /// Pushes a nested reactive change-tracking scope onto [`Self`].
    #[inline]
    pub fn push_change_scope(&mut self) {
        clear_scope_bit(&mut self.change_scope_mask, self.change_scope_depth);
        self.change_scope_depth = self.change_scope_depth.saturating_add(1);
    }

    /// Signals to all active enclosing change scopes that an interactive widget modified its value.
    #[inline]
    pub fn mark_scope_changed(&mut self) {
        set_active_scope_bits(&mut self.change_scope_mask, self.change_scope_depth);
    }

    /// Pops the innermost change-tracking scope and returns `true` if any widget within it changed.
    #[inline]
    pub fn pop_change_scope(&mut self) -> bool {
        if self.change_scope_depth == 0 {
            return false;
        }
        self.change_scope_depth -= 1;
        take_scope_bit(&mut self.change_scope_mask, self.change_scope_depth)
    }

    /// Pushes a nested commit-tracking scope differentiating live continuous drags or typing from final commits.
    #[inline]
    pub fn push_commit_scope(&mut self) {
        clear_scope_bit(&mut self.commit_scope_mask, self.commit_scope_depth);
        clear_scope_bit(&mut self.live_drag_scope_mask, self.commit_scope_depth);
        self.commit_scope_depth = self.commit_scope_depth.saturating_add(1);
    }

    /// Signals to active enclosing commit scopes that a discrete edit was finalized
    /// (Enter submit, blur commit, pointer drag release, reset button, checkbox, or combobox).
    #[inline]
    pub fn mark_scope_committed(&mut self) {
        set_active_scope_bits(&mut self.commit_scope_mask, self.commit_scope_depth);
    }

    /// Signals to active enclosing commit scopes that a widget is currently undergoing
    /// continuous pointer dragging or un-submitted text typing.
    #[inline]
    pub fn mark_scope_live_drag(&mut self) {
        set_active_scope_bits(&mut self.live_drag_scope_mask, self.commit_scope_depth);
    }

    /// Pops the innermost commit-tracking scope and returns `(committed, live_drag)`.
    #[inline]
    pub fn pop_commit_scope(&mut self) -> (bool, bool) {
        if self.commit_scope_depth == 0 {
            return (false, false);
        }
        self.commit_scope_depth -= 1;
        (
            take_scope_bit(&mut self.commit_scope_mask, self.commit_scope_depth),
            take_scope_bit(&mut self.live_drag_scope_mask, self.commit_scope_depth),
        )
    }

    /// Stores `origin` for `tag` if no baseline for that tag is currently active, preserving the pre-gesture value.
    pub fn record_snapshot_origin<T: Clone + Send + Sync + 'static>(
        &mut self,
        tag: u64,
        origin: &T,
    ) {
        if tag == 0 {
            return;
        }
        if self
            .snapshot_edit_origin
            .as_ref()
            .is_some_and(|slot| slot.tag == tag)
        {
            return;
        }
        self.snapshot_edit_origin = Some(SnapshotOriginSlot {
            tag,
            value: Arc::new(origin.clone()),
        });
    }

    /// Consumes and downcasts the stored pre-gesture baseline for `tag`, if present and type-matching.
    pub fn take_snapshot_origin<T: Clone + Send + Sync + 'static>(
        &mut self,
        tag: u64,
    ) -> Option<T> {
        if tag == 0 {
            return None;
        }
        let matches = self
            .snapshot_edit_origin
            .as_ref()
            .is_some_and(|slot| slot.tag == tag);
        if !matches {
            return None;
        }
        let slot = self.snapshot_edit_origin.take()?;
        slot.value.downcast_ref::<T>().cloned()
    }
}
