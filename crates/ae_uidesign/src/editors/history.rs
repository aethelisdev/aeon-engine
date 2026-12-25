// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generic bounded snapshot Undo/Redo stack reused across UI Designer authoring editors and
//! outliner lock state (`0` `unsafe`, `0` interior mutability).

/// Maximum number of retained undo steps per authoring stack.
pub const MAX_EDITOR_HISTORY_STEPS: usize = 64;

/// Bounded value-snapshot Undo/Redo stack storing full prior/next states of type `T`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotHistory<T> {
    undo_stack: Vec<T>,
    redo_stack: Vec<T>,
    max_steps: usize,
}

impl<T> Default for SnapshotHistory<T> {
    fn default() -> Self {
        Self::new(MAX_EDITOR_HISTORY_STEPS)
    }
}

impl<T> SnapshotHistory<T> {
    /// Creates an empty history retaining up to `max_steps` undo snapshots.
    #[must_use]
    pub const fn new(max_steps: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_steps,
        }
    }

    /// Returns `true` when at least one undo snapshot is available.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` when at least one redo snapshot is available.
    #[must_use]
    pub const fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Records `prior` onto the undo stack (skipping duplicates against the top) and clears redo.
    pub fn record(&mut self, prior: T)
    where
        T: PartialEq,
    {
        if self.max_steps == 0 {
            return;
        }
        if self.undo_stack.last().is_some_and(|top| top == &prior) {
            return;
        }
        if self.undo_stack.len() >= self.max_steps {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(prior);
        self.redo_stack.clear();
    }

    /// Pops the latest undo snapshot, pushing `current` onto the redo stack.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    /// Pops the latest redo snapshot, pushing `current` back onto the undo stack.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
        Some(next)
    }

    /// Clears both undo and redo stacks.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_history_enforces_bounds_deduplicates_and_round_trips() {
        let mut h = SnapshotHistory::new(2);
        assert!(!h.can_undo());
        assert_eq!(h.undo(0), None);

        h.record(1);
        h.record(1); // duplicate ignored
        h.record(2);
        h.record(3); // evicts 1
        assert!(h.can_undo());

        let u1 = h.undo(4).expect("undo 3");
        assert_eq!(u1, 3);
        let u2 = h.undo(u1).expect("undo 2");
        assert_eq!(u2, 2);
        assert_eq!(h.undo(u2), None);
        assert!(h.can_redo());

        let r1 = h.redo(u2).expect("redo 3");
        assert_eq!(r1, 3);
        h.record(9); // clears redo
        assert!(!h.can_redo());

        // Zero-capacity history safely rejects all records.
        let mut zero = SnapshotHistory::new(0);
        zero.record(1);
        assert!(!zero.can_undo());
    }
}
