// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless text buffer editor (`UiTextEditState`) orchestrating UTF-8 caret/selection moves,
//! IME composition (`Preedit`/`Commit`), `UiClipboard` copy/cut/paste, `is_password` security
//! masking, and soft-keyboard viewport inset calculation.

use super::types::{
    UiCaretMotion, UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextInputCommand,
    UiTextSelection, clamp_to_char_boundary,
};
use crate::traits::{UiClipboard, UiFeedbackEvent, UiFeedbackQueue};
use ae_plugin_api::{UiRect, UiTextInput};
use serde::{Deserialize, Serialize};

/// Editable text widget buffer state supporting IME preedit, selection, clipboard, and password mode.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiTextEditState {
    /// Committed UTF-8 text content.
    pub text: String,
    /// Current anchor/focus caret selection in byte offsets inside [`Self::text`].
    pub selection: UiTextSelection,
    /// Active uncommitted IME composition preview inserted visually at [`Self::selection`].
    pub preedit: Option<String>,
    /// Optional byte highlight span inside [`Self::preedit`].
    pub preedit_cursor_bytes: Option<(usize, usize)>,
    /// Whether IME input session is currently enabled on this widget.
    pub ime_active: bool,
}

impl UiTextEditState {
    /// Creates an editor initialized with `initial_text` and caret positioned at the end.
    #[must_use]
    pub fn with_text(initial_text: impl Into<String>) -> Self {
        let text = initial_text.into();
        let end = text.len();
        Self {
            text,
            selection: UiTextSelection::collapsed(end),
            preedit: None,
            preedit_cursor_bytes: None,
            ime_active: false,
        }
    }

    /// Produces the visual display string accounting for `is_password` masking and active IME
    /// `preedit` insertion without mutating [`Self::text`].
    #[must_use]
    pub fn render_display_text(&self, config: &UiTextEditConfig) -> String {
        let caret = clamp_to_char_boundary(&self.text, self.selection.focus_byte);
        let pre = self.preedit.as_deref().unwrap_or("");

        if config.is_password {
            let committed_chars = self.text.chars().count();
            let pre_chars = pre.chars().count();
            let total = committed_chars.saturating_add(pre_chars);
            let mut masked = String::with_capacity(total * config.password_mask_char.len_utf8());
            for _ in 0..total {
                masked.push(config.password_mask_char);
            }
            return masked;
        }

        if pre.is_empty() {
            return self.text.clone();
        }
        let mut out = String::with_capacity(self.text.len() + pre.len());
        out.push_str(&self.text[..caret]);
        out.push_str(pre);
        out.push_str(&self.text[caret..]);
        out
    }

    /// Executes one editing command, invoking injected `clipboard` on `Copy`/`Cut`/`Paste` and
    /// pushing interaction cues into `feedback`.
    pub fn step(
        &mut self,
        cmd: UiTextInputCommand,
        config: &UiTextEditConfig,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        self.sanitize_selection();
        match cmd {
            UiTextInputCommand::InsertText(raw) => {
                self.preedit = None;
                self.preedit_cursor_bytes = None;
                let changed = self.insert_filtered(&raw, config);
                let ev = changed.then(|| sound_cue("ui.text.type", 0.35));
                enqueue_optional(feedback, &ev);
                UiTextEditOutcome {
                    changed,
                    submitted: false,
                    feedback: ev,
                }
            }
            UiTextInputCommand::Ime(ime) => self.handle_ime(ime, config, feedback),
            UiTextInputCommand::MoveCaret {
                motion,
                extend_selection,
            } => {
                self.move_caret(motion, extend_selection);
                UiTextEditOutcome::default()
            }
            UiTextInputCommand::PointerSelect {
                byte_index,
                extend_selection,
            } => {
                let clamped = clamp_to_char_boundary(&self.text, byte_index);
                if extend_selection {
                    self.selection.focus_byte = clamped;
                } else {
                    self.selection = UiTextSelection::collapsed(clamped);
                }
                UiTextEditOutcome::default()
            }
            UiTextInputCommand::SelectAll => {
                self.selection = UiTextSelection {
                    anchor_byte: 0,
                    focus_byte: self.text.len(),
                };
                UiTextEditOutcome::default()
            }
            UiTextInputCommand::DeleteBackward => {
                let changed = !config.read_only && self.delete_backward();
                UiTextEditOutcome {
                    changed,
                    ..Default::default()
                }
            }
            UiTextInputCommand::DeleteForward => {
                let changed = !config.read_only && self.delete_forward();
                UiTextEditOutcome {
                    changed,
                    ..Default::default()
                }
            }
            UiTextInputCommand::Copy => self.handle_copy(config, clipboard, feedback),
            UiTextInputCommand::Cut => self.handle_cut(config, clipboard, feedback),
            UiTextInputCommand::Paste => self.handle_paste(config, clipboard, feedback),
            UiTextInputCommand::Submit => {
                let ev = Some(sound_cue("ui.text.submit", 0.6));
                enqueue_optional(feedback, &ev);
                UiTextEditOutcome {
                    changed: false,
                    submitted: true,
                    feedback: ev,
                }
            }
        }
    }

    fn handle_ime(
        &mut self,
        ime: UiImeEvent,
        config: &UiTextEditConfig,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        match ime {
            UiImeEvent::Enabled => {
                self.ime_active = true;
                UiTextEditOutcome::default()
            }
            UiImeEvent::Preedit { text, cursor_bytes } => {
                if config.read_only {
                    return UiTextEditOutcome::default();
                }
                if text.is_empty() {
                    self.preedit = None;
                    self.preedit_cursor_bytes = None;
                } else {
                    self.preedit = Some(text);
                    self.preedit_cursor_bytes = cursor_bytes;
                }
                UiTextEditOutcome::default()
            }
            UiImeEvent::Commit(committed) => {
                self.preedit = None;
                self.preedit_cursor_bytes = None;
                let changed = self.insert_filtered(&committed, config);
                let ev = changed.then(|| sound_cue("ui.text.type", 0.35));
                enqueue_optional(feedback, &ev);
                UiTextEditOutcome {
                    changed,
                    submitted: false,
                    feedback: ev,
                }
            }
            UiImeEvent::Disabled => {
                self.ime_active = false;
                self.preedit = None;
                self.preedit_cursor_bytes = None;
                UiTextEditOutcome::default()
            }
        }
    }

    fn handle_copy(
        &self,
        config: &UiTextEditConfig,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        if config.is_password || self.selection.is_collapsed() {
            let ev = config.is_password.then(|| sound_cue("ui.error", 0.5));
            enqueue_optional(feedback, &ev);
            return UiTextEditOutcome {
                changed: false,
                submitted: false,
                feedback: ev,
            };
        }
        let slice = self.selection.selected_slice(&self.text);
        let ok = clipboard.set_text(slice);
        let ev = ok.then(|| sound_cue("ui.clipboard.copy", 0.4));
        enqueue_optional(feedback, &ev);
        UiTextEditOutcome {
            changed: false,
            submitted: false,
            feedback: ev,
        }
    }

    fn handle_cut(
        &mut self,
        config: &UiTextEditConfig,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        if config.is_password || config.read_only || self.selection.is_collapsed() {
            let ev = (config.is_password || config.read_only).then(|| sound_cue("ui.error", 0.5));
            enqueue_optional(feedback, &ev);
            return UiTextEditOutcome {
                changed: false,
                submitted: false,
                feedback: ev,
            };
        }
        let slice = self.selection.selected_slice(&self.text).to_string();
        if !clipboard.set_text(&slice) {
            return UiTextEditOutcome::default();
        }
        let changed = self.remove_selected_range();
        let ev = changed.then(|| sound_cue("ui.clipboard.cut", 0.4));
        enqueue_optional(feedback, &ev);
        UiTextEditOutcome {
            changed,
            submitted: false,
            feedback: ev,
        }
    }

    fn handle_paste(
        &mut self,
        config: &UiTextEditConfig,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        if config.read_only {
            let ev = Some(sound_cue("ui.error", 0.5));
            enqueue_optional(feedback, &ev);
            return UiTextEditOutcome {
                changed: false,
                submitted: false,
                feedback: ev,
            };
        }
        let Some(pasted) = clipboard.get_text() else {
            return UiTextEditOutcome::default();
        };
        self.preedit = None;
        self.preedit_cursor_bytes = None;
        let changed = self.insert_filtered(&pasted, config);
        let ev = changed.then(|| sound_cue("ui.clipboard.paste", 0.4));
        enqueue_optional(feedback, &ev);
        UiTextEditOutcome {
            changed,
            submitted: false,
            feedback: ev,
        }
    }

    fn insert_filtered(&mut self, raw: &str, config: &UiTextEditConfig) -> bool {
        if config.read_only {
            return false;
        }
        let mut sanitized = String::with_capacity(raw.len());
        for ch in raw.chars() {
            if !config.multiline && (ch == '\n' || ch == '\r') {
                continue;
            }
            if ch.is_control() && ch != '\n' {
                continue;
            }
            sanitized.push(ch);
        }

        let (start, end) = self.selection.ordered_in(&self.text);
        let had_selection = start < end;
        if sanitized.is_empty() && !had_selection {
            return false;
        }

        let existing_chars = self.text.chars().count();
        let selected_chars = self.text[start..end].chars().count();
        let remaining_cap = config
            .max_length
            .map(|cap| cap.saturating_sub(existing_chars.saturating_sub(selected_chars)));

        let accepted: String = match remaining_cap {
            Some(cap) => sanitized.chars().take(cap).collect(),
            None => sanitized,
        };

        if !had_selection && accepted.is_empty() {
            return false;
        }

        self.text.replace_range(start..end, &accepted);
        let next_caret = start + accepted.len();
        self.selection = UiTextSelection::collapsed(next_caret);
        true
    }

    fn delete_backward(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            return self.remove_selected_range();
        }
        let caret = clamp_to_char_boundary(&self.text, self.selection.focus_byte);
        if caret == 0 {
            return false;
        }
        let prev = prev_char_boundary(&self.text, caret);
        self.text.replace_range(prev..caret, "");
        self.selection = UiTextSelection::collapsed(prev);
        true
    }

    fn delete_forward(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            return self.remove_selected_range();
        }
        let caret = clamp_to_char_boundary(&self.text, self.selection.focus_byte);
        if caret >= self.text.len() {
            return false;
        }
        let next = next_char_boundary(&self.text, caret);
        self.text.replace_range(caret..next, "");
        self.selection = UiTextSelection::collapsed(caret);
        true
    }

    fn remove_selected_range(&mut self) -> bool {
        let (start, end) = self.selection.ordered_in(&self.text);
        if start >= end {
            return false;
        }
        self.text.replace_range(start..end, "");
        self.selection = UiTextSelection::collapsed(start);
        true
    }

    fn move_caret(&mut self, motion: UiCaretMotion, extend_selection: bool) {
        let cur = clamp_to_char_boundary(&self.text, self.selection.focus_byte);
        let next = match motion {
            UiCaretMotion::Left => {
                if !extend_selection && !self.selection.is_collapsed() {
                    self.selection.ordered_in(&self.text).0
                } else {
                    prev_char_boundary(&self.text, cur)
                }
            }
            UiCaretMotion::Right => {
                if !extend_selection && !self.selection.is_collapsed() {
                    self.selection.ordered_in(&self.text).1
                } else {
                    next_char_boundary(&self.text, cur)
                }
            }
            UiCaretMotion::WordLeft => prev_word_boundary(&self.text, cur),
            UiCaretMotion::WordRight => next_word_boundary(&self.text, cur),
            UiCaretMotion::Home => 0,
            UiCaretMotion::End => self.text.len(),
        };
        if extend_selection {
            self.selection.focus_byte = next;
        } else {
            self.selection = UiTextSelection::collapsed(next);
        }
    }

    fn sanitize_selection(&mut self) {
        self.selection.anchor_byte = clamp_to_char_boundary(&self.text, self.selection.anchor_byte);
        self.selection.focus_byte = clamp_to_char_boundary(&self.text, self.selection.focus_byte);
    }
}

/// Computes the vertical upward pixel shift needed so a focused text field clears an on-screen
/// mobile soft keyboard covering the bottom `keyboard_height_px` of `viewport_height`.
///
/// Returns `0.0` cleanly on desktop (`keyboard_height_px <= 0.0`), non-finite inputs, or when the
/// focused field is already visible above the keyboard top edge plus `margin_px`.
#[must_use]
pub fn compute_soft_keyboard_viewport_shift(
    viewport_height: f32,
    focused_rect: UiRect,
    keyboard_height_px: f32,
    margin_px: f32,
) -> f32 {
    if !viewport_height.is_finite()
        || !focused_rect.max_y.is_finite()
        || !keyboard_height_px.is_finite()
        || !margin_px.is_finite()
        || viewport_height <= 0.0
        || keyboard_height_px <= 0.0
    {
        return 0.0;
    }
    let visible_bottom = viewport_height - keyboard_height_px.min(viewport_height);
    let desired_bottom = focused_rect.max_y + margin_px.max(0.0);
    (desired_bottom - visible_bottom).max(0.0)
}

fn sound_cue(cue: &str, volume: f32) -> UiFeedbackEvent {
    UiFeedbackEvent::PlaySound {
        asset_guid: None,
        cue: cue.to_string(),
        volume,
    }
}

fn enqueue_optional(queue: &mut UiFeedbackQueue, ev: &Option<UiFeedbackEvent>) {
    if let Some(event) = ev {
        queue.push(event.clone());
    }
}

fn prev_char_boundary(text: &str, byte_idx: usize) -> usize {
    let clamped = clamp_to_char_boundary(text, byte_idx);
    text[..clamped]
        .char_indices()
        .next_back()
        .map_or(0, |(idx, _)| idx)
}

fn next_char_boundary(text: &str, byte_idx: usize) -> usize {
    let clamped = clamp_to_char_boundary(text, byte_idx);
    if clamped >= text.len() {
        return text.len();
    }
    text[clamped..]
        .chars()
        .next()
        .map_or(text.len(), |ch| clamped + ch.len_utf8())
}

fn prev_word_boundary(text: &str, byte_idx: usize) -> usize {
    let clamped = clamp_to_char_boundary(text, byte_idx);
    let mut iter = text[..clamped].char_indices().rev().peekable();
    while let Some(&(_, ch)) = iter.peek() {
        if !ch.is_whitespace() {
            break;
        }
        iter.next();
    }
    let mut last_idx = 0;
    for (idx, ch) in iter {
        if ch.is_whitespace() {
            return last_idx;
        }
        last_idx = idx;
    }
    0
}

fn next_word_boundary(text: &str, byte_idx: usize) -> usize {
    let clamped = clamp_to_char_boundary(text, byte_idx);
    let mut iter = text[clamped..].char_indices().peekable();
    while let Some(&(_, ch)) = iter.peek() {
        if !ch.is_whitespace() {
            break;
        }
        iter.next();
    }
    for (rel, ch) in iter {
        if ch.is_whitespace() {
            return clamped + rel;
        }
    }
    text.len()
}

/// Converts [`UiTextInput`] component settings into headless [`UiTextEditConfig`].
#[must_use]
pub const fn text_edit_config_from_input(input: &UiTextInput) -> UiTextEditConfig {
    UiTextEditConfig {
        is_password: input.is_password,
        password_mask_char: input.password_mask_char,
        multiline: input.multiline,
        max_length: input.max_length,
        read_only: input.read_only,
    }
}

/// Returns the rendered/layout string for `input` respecting password masking and optional preedit.
#[must_use]
pub fn format_text_input_display(
    input: &UiTextInput,
    edit_state: Option<&UiTextEditState>,
) -> String {
    let cfg = text_edit_config_from_input(input);
    if let Some(state) = edit_state
        && state.text == input.text
    {
        return state.render_display_text(&cfg);
    }
    if input.is_password {
        input
            .password_mask_char
            .to_string()
            .repeat(input.text.chars().count())
    } else {
        input.text.clone()
    }
}
