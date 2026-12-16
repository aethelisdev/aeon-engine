// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    UiCaretMotion, UiImeEvent, UiTextEditConfig, UiTextEditState, UiTextInputCommand,
    compute_soft_keyboard_viewport_shift,
};
use crate::traits::{MemoryClipboard, UiClipboard, UiFeedbackQueue};
use ae_plugin_api::UiRect;

#[test]
fn exit_gate_ime_preedit_commit_utf8_selection_clipboard_and_password_masking() {
    let mut state = UiTextEditState::with_text("Hello Aeon");
    let cfg = UiTextEditConfig::default();
    let mut clipboard = MemoryClipboard::default();
    let mut feedback = UiFeedbackQueue::new();

    // 1. Shift-select "Aeon" and Copy + Cut + Paste roundtrip via injected UiClipboard.
    state.step(
        UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::WordLeft,
            extend_selection: true,
        },
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(state.selection.selected_slice(&state.text), "Aeon");

    state.step(
        UiTextInputCommand::Copy,
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(clipboard.get_text().as_deref(), Some("Aeon"));

    let cut = state.step(UiTextInputCommand::Cut, &cfg, &mut clipboard, &mut feedback);
    assert!(cut.changed);
    assert_eq!(state.text, "Hello ");

    // Move to start and paste via clipboard + multiline strip check.
    clipboard.set_text("World\n!");
    state.step(
        UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::End,
            extend_selection: false,
        },
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    let pasted = state.step(
        UiTextInputCommand::Paste,
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert!(pasted.changed);
    assert_eq!(state.text, "Hello World!");

    // 2. IME Preedit displays transient composition without mutating buffer; Commit writes UTF-8 cleanly.
    state.step(
        UiTextInputCommand::Ime(UiImeEvent::Enabled),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    state.step(
        UiTextInputCommand::Ime(UiImeEvent::Preedit {
            text: "にほん".to_string(),
            cursor_bytes: Some((0, 9)),
        }),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(state.text, "Hello World!");
    assert_eq!(state.render_display_text(&cfg), "Hello World!にほん");

    let commit = state.step(
        UiTextInputCommand::Ime(UiImeEvent::Commit("日本".to_string())),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert!(commit.changed);
    assert_eq!(state.text, "Hello World!日本");
    assert_eq!(state.preedit, None);

    // IME Disabled clears dangling preedit without modifying committed text.
    state.step(
        UiTextInputCommand::Ime(UiImeEvent::Preedit {
            text: "çş".to_string(),
            cursor_bytes: None,
        }),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    state.step(
        UiTextInputCommand::Ime(UiImeEvent::Disabled),
        &cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(state.render_display_text(&cfg), "Hello World!日本");

    // 3. Password mode masks display text and blocks Copy/Cut clipboard leakage.
    let pw_cfg = UiTextEditConfig {
        is_password: true,
        max_length: Some(8),
        ..Default::default()
    };
    let mut pw = UiTextEditState::with_text("s3cr3t");
    assert_eq!(pw.render_display_text(&pw_cfg), "••••••");
    pw.step(
        UiTextInputCommand::SelectAll,
        &pw_cfg,
        &mut clipboard,
        &mut feedback,
    );
    clipboard.set_text("prior");
    let blocked_copy = pw.step(
        UiTextInputCommand::Copy,
        &pw_cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(clipboard.get_text().as_deref(), Some("prior"));
    assert!(blocked_copy.feedback.is_some());

    // max_length truncates oversized insert safely on Unicode boundaries.
    pw.step(
        UiTextInputCommand::InsertText("1234567890".to_string()),
        &pw_cfg,
        &mut clipboard,
        &mut feedback,
    );
    assert_eq!(pw.text, "12345678");
}

#[test]
fn soft_keyboard_viewport_shift_and_mid_char_negative_pointer_guards() {
    let shift = compute_soft_keyboard_viewport_shift(
        800.0,
        UiRect::new(20.0, 560.0, 300.0, 600.0),
        300.0,
        16.0,
    );
    // visible_bottom = 500.0, desired_bottom = 616.0 => shift = 116.0
    assert!((shift - 116.0).abs() < 1e-4);

    assert_eq!(
        compute_soft_keyboard_viewport_shift(
            800.0,
            UiRect::new(0.0, 0.0, 100.0, 40.0),
            f32::NAN,
            8.0
        ),
        0.0
    );

    // Selecting a mid-UTF-8 byte offset safely clamps to valid char boundary without panicking.
    let mut utf8 = UiTextEditState::with_text("AğB");
    let cfg = UiTextEditConfig::default();
    let mut clip = MemoryClipboard::default();
    let mut q = UiFeedbackQueue::new();
    utf8.step(
        UiTextInputCommand::PointerSelect {
            byte_index: 2, // inside 2-byte 'ğ'
            extend_selection: false,
        },
        &cfg,
        &mut clip,
        &mut q,
    );
    assert!(utf8.text.is_char_boundary(utf8.selection.focus_byte));
}
