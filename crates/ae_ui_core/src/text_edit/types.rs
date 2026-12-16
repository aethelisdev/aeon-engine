// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data types, UTF-8 boundary helpers, IME composition events, selection ranges, password
//! configuration, and command/outcome definitions for [`UiTextEditState`](super::UiTextEditState).

use crate::traits::UiFeedbackEvent;
use serde::{Deserialize, Serialize};

/// Clamps `byte_index` down to a valid UTF-8 character boundary within `text`.
#[must_use]
pub fn clamp_to_char_boundary(text: &str, byte_index: usize) -> usize {
    let mut idx = byte_index.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// UTF-8 byte-indexed selection span (`anchor_byte..focus_byte`) supporting bidirectional dragging
/// and `Shift+Arrow` selection extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiTextSelection {
    /// Fixed selection anchor byte offset where selection originated.
    pub anchor_byte: usize,
    /// Moving active caret byte offset (`focus_byte`).
    pub focus_byte: usize,
}

impl UiTextSelection {
    /// Creates a collapsed caret selection at `caret_byte`.
    #[must_use]
    pub const fn collapsed(caret_byte: usize) -> Self {
        Self {
            anchor_byte: caret_byte,
            focus_byte: caret_byte,
        }
    }

    /// Returns `true` when zero characters are highlighted (`anchor_byte == focus_byte`).
    #[must_use]
    pub const fn is_collapsed(self) -> bool {
        self.anchor_byte == self.focus_byte
    }

    /// Returns `(start_byte, end_byte)` ordered with `start <= end`, clamped safely to `text`.
    #[must_use]
    pub fn ordered_in(self, text: &str) -> (usize, usize) {
        let a = clamp_to_char_boundary(text, self.anchor_byte);
        let b = clamp_to_char_boundary(text, self.focus_byte);
        if a <= b { (a, b) } else { (b, a) }
    }

    /// Returns the highlighted substring inside `text`, or `""` when collapsed.
    #[must_use]
    pub fn selected_slice(self, text: &str) -> &str {
        let (start, end) = self.ordered_in(text);
        &text[start..end]
    }
}

/// Caret directional movement primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiCaretMotion {
    /// Move left by one Unicode scalar.
    Left,
    /// Move right by one Unicode scalar.
    Right,
    /// Jump left to previous word boundary.
    WordLeft,
    /// Jump right past next word boundary.
    WordRight,
    /// Jump to start of buffer (`0`).
    Home,
    /// Jump to end of buffer (`text.len()`).
    End,
}

/// Platform-independent Input Method Editor (IME) composition lifecycle event mirroring `winit::event::Ime`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiImeEvent {
    /// IME composition became active on focused text input.
    Enabled,
    /// Transient underlined preedit string with optional byte-offset cursor highlight.
    Preedit {
        /// Composing string preview (not yet committed to underlying buffer).
        text: String,
        /// Optional highlighted byte span inside `text`.
        cursor_bytes: Option<(usize, usize)>,
    },
    /// Finalize composition by committing `text` into the editable buffer cleanly.
    Commit(String),
    /// Composition canceled or IME dismissed; clears active preedit without altering committed text.
    Disabled,
}

/// Editing behavior configuration for [`UiTextEditState`](super::UiTextEditState).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTextEditConfig {
    /// Masks rendered characters and blocks clipboard `Copy`/`Cut` extraction when `true`.
    pub is_password: bool,
    /// Mask glyph used when [`Self::is_password`] is enabled (default `'•'`).
    pub password_mask_char: char,
    /// Permits newline characters (`\n`) when `true`; strips line breaks in single-line mode.
    pub multiline: bool,
    /// Optional maximum Unicode scalar character count.
    pub max_length: Option<usize>,
    /// Permits selection/copy (unless `is_password`) while blocking buffer mutations.
    pub read_only: bool,
}

impl Default for UiTextEditConfig {
    fn default() -> Self {
        Self {
            is_password: false,
            password_mask_char: '•',
            multiline: false,
            max_length: None,
            read_only: false,
        }
    }
}

/// Discrete editing or clipboard command processed by [`UiTextEditState::step`](super::UiTextEditState::step).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiTextInputCommand {
    /// Insert committed UTF-8 characters at caret / replacing active selection.
    InsertText(String),
    /// Apply IME preedit, commit, or cancellation event.
    Ime(UiImeEvent),
    /// Move caret along text with optional `Shift` selection extension (`extend_selection`).
    MoveCaret {
        /// Movement direction/unit.
        motion: UiCaretMotion,
        /// Preserves `anchor_byte` while advancing `focus_byte` when `true`.
        extend_selection: bool,
    },
    /// Set or drag-extend selection via hit-tested byte index (`pointer_drag`).
    PointerSelect {
        /// Target UTF-8 byte index near pointer click/drag position.
        byte_index: usize,
        /// Preserves `anchor_byte` for drag-selection or `Shift+Click` when `true`.
        extend_selection: bool,
    },
    /// Highlight entire text buffer (`Ctrl+A`).
    SelectAll,
    /// Delete active selection or preceding Unicode scalar (`Backspace`).
    DeleteBackward,
    /// Delete active selection or following Unicode scalar (`Delete`).
    DeleteForward,
    /// Copy highlighted selection to injected [`UiClipboard`](crate::traits::UiClipboard) (`Ctrl+C`).
    Copy,
    /// Copy highlighted selection to clipboard and delete it (`Ctrl+X`).
    Cut,
    /// Paste text from injected [`UiClipboard`](crate::traits::UiClipboard) at caret (`Ctrl+V`).
    Paste,
    /// Submit current buffer (e.g., `Enter` in single-line fields).
    Submit,
}

/// Step result returned by [`UiTextEditState::step`](super::UiTextEditState::step).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UiTextEditOutcome {
    /// `true` when committed text buffer changed.
    pub changed: bool,
    /// `true` when [`UiTextInputCommand::Submit`] fired.
    pub submitted: bool,
    /// Optional audio/haptic interaction feedback emitted during this command.
    pub feedback: Option<UiFeedbackEvent>,
}
