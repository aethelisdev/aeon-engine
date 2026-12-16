// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless UI text editing state machine supporting `Ime::Preedit`/`Commit`, UTF-8-safe
//! `Shift`/pointer drag selection, injected [`UiClipboard`](crate::traits::UiClipboard)
//! copy/cut/paste, `is_password` masking/clipboard blocking, and soft-keyboard inset calculation
//! (`U3.2b`).

pub mod controller;
#[cfg(test)]
mod tests;
pub mod types;

pub use controller::{
    UiTextEditState, compute_soft_keyboard_viewport_shift, format_text_input_display,
    text_edit_config_from_input,
};
pub use types::{
    UiCaretMotion, UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextInputCommand,
    UiTextSelection, clamp_to_char_boundary,
};
