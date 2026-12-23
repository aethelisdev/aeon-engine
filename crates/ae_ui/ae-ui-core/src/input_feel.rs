// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, zero-allocation input feel primitives: inertial/rubber-band/snap/pull-to-refresh
//! scrolling, stylus/pen pressure telemetry, custom cursor descriptors, and conflict-checked
//! keyboard shortcut chords.

pub mod pointer_cursor;
pub mod scroll;
pub mod shortcuts;

pub use pointer_cursor::{StylusInputState, StylusPointerKind, UiCursorShape, UiCustomCursorSpec};
pub use scroll::{ScrollAxisState, ScrollFeelConfig, ScrollRefreshState, ScrollStepOutcome};
pub use shortcuts::{
    UiShortcutBinding, UiShortcutChord, UiShortcutConflict, UiShortcutManager, UiShortcutModifiers,
};
