// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Conflict-checked, type-safe keyboard shortcut chord registry decoupled from OS key names.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Bit-flag modifier mask packed into a single byte (`Copy`, order-independent equality).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct UiShortcutModifiers(pub u8);

impl UiShortcutModifiers {
    /// Control modifier bit.
    pub const CTRL: Self = Self(1 << 0);
    /// Shift modifier bit.
    pub const SHIFT: Self = Self(1 << 1);
    /// Alt / Option modifier bit.
    pub const ALT: Self = Self(1 << 2);
    /// Super / Command / Meta modifier bit.
    pub const META: Self = Self(1 << 3);

    /// Combines two modifier masks.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Platform-agnostic keyboard shortcut chord `(context_id, modifiers, key_code)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UiShortcutChord {
    /// Active UI scope/context ID (`0` represents global scope).
    pub context_id: u32,
    /// Required modifier mask.
    pub modifiers: UiShortcutModifiers,
    /// Engine-defined numeric key identifier (avoids string heuristics).
    pub key_code: u32,
}

/// Registered shortcut entry mapping a [`UiShortcutChord`] to an application `action_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiShortcutBinding {
    /// Triggering keyboard chord.
    pub chord: UiShortcutChord,
    /// Numeric action identifier dispatched on match.
    pub action_id: u32,
}

/// Diagnostic returned when registering a chord already bound to a different action in the same
/// context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiShortcutConflict {
    /// Conflicting keyboard chord.
    pub chord: UiShortcutChord,
    /// Action ID already owning this chord.
    pub existing_action_id: u32,
    /// Action ID that attempted to claim the chord.
    pub requested_action_id: u32,
}

/// Deterministic conflict-checked keyboard shortcut registry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiShortcutManager {
    bindings: BTreeMap<UiShortcutChord, u32>,
}

impl UiShortcutManager {
    /// Creates an empty shortcut manager.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bindings: BTreeMap::new(),
        }
    }

    /// Registers `chord -> action_id`, returning [`UiShortcutConflict`] if another action
    /// already occupies the exact same chord within the same context.
    pub fn register(
        &mut self,
        chord: UiShortcutChord,
        action_id: u32,
    ) -> Result<(), UiShortcutConflict> {
        if let Some(&existing) = self.bindings.get(&chord)
            && existing != action_id
        {
            return Err(UiShortcutConflict {
                chord,
                existing_action_id: existing,
                requested_action_id: action_id,
            });
        }
        self.bindings.insert(chord, action_id);
        Ok(())
    }

    /// Removes any binding attached to `chord`, returning the removed action ID.
    pub fn unregister(&mut self, chord: UiShortcutChord) -> Option<u32> {
        self.bindings.remove(&chord)
    }

    /// Resolves `(active_context, modifiers, key_code)` checking the active context first and
    /// falling back to global context `0`.
    ///
    /// Performs zero heap allocations.
    #[must_use]
    pub fn dispatch(
        &self,
        active_context: u32,
        modifiers: UiShortcutModifiers,
        key_code: u32,
    ) -> Option<u32> {
        let scoped = UiShortcutChord {
            context_id: active_context,
            modifiers,
            key_code,
        };
        if let Some(&action) = self.bindings.get(&scoped) {
            return Some(action);
        }
        if active_context != 0 {
            let global = UiShortcutChord {
                context_id: 0,
                modifiers,
                key_code,
            };
            return self.bindings.get(&global).copied();
        }
        None
    }

    /// Returns total count of registered chords.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Returns `true` when no shortcuts are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
}
