// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven lookup tables mapping ergonomic string key/button names into `ae_input` enums.

use ae_input::{KeyCode, MouseButton};

const KEY_MAPPINGS: &[(&str, KeyCode)] = &[
    ("A", KeyCode::KeyA),
    ("KeyA", KeyCode::KeyA),
    ("B", KeyCode::KeyB),
    ("KeyB", KeyCode::KeyB),
    ("C", KeyCode::KeyC),
    ("KeyC", KeyCode::KeyC),
    ("D", KeyCode::KeyD),
    ("KeyD", KeyCode::KeyD),
    ("E", KeyCode::KeyE),
    ("KeyE", KeyCode::KeyE),
    ("F", KeyCode::KeyF),
    ("KeyF", KeyCode::KeyF),
    ("G", KeyCode::KeyG),
    ("KeyG", KeyCode::KeyG),
    ("H", KeyCode::KeyH),
    ("KeyH", KeyCode::KeyH),
    ("I", KeyCode::KeyI),
    ("KeyI", KeyCode::KeyI),
    ("J", KeyCode::KeyJ),
    ("KeyJ", KeyCode::KeyJ),
    ("K", KeyCode::KeyK),
    ("KeyK", KeyCode::KeyK),
    ("L", KeyCode::KeyL),
    ("KeyL", KeyCode::KeyL),
    ("M", KeyCode::KeyM),
    ("KeyM", KeyCode::KeyM),
    ("N", KeyCode::KeyN),
    ("KeyN", KeyCode::KeyN),
    ("O", KeyCode::KeyO),
    ("KeyO", KeyCode::KeyO),
    ("P", KeyCode::KeyP),
    ("KeyP", KeyCode::KeyP),
    ("Q", KeyCode::KeyQ),
    ("KeyQ", KeyCode::KeyQ),
    ("R", KeyCode::KeyR),
    ("KeyR", KeyCode::KeyR),
    ("S", KeyCode::KeyS),
    ("KeyS", KeyCode::KeyS),
    ("T", KeyCode::KeyT),
    ("KeyT", KeyCode::KeyT),
    ("U", KeyCode::KeyU),
    ("KeyU", KeyCode::KeyU),
    ("V", KeyCode::KeyV),
    ("KeyV", KeyCode::KeyV),
    ("W", KeyCode::KeyW),
    ("KeyW", KeyCode::KeyW),
    ("X", KeyCode::KeyX),
    ("KeyX", KeyCode::KeyX),
    ("Y", KeyCode::KeyY),
    ("KeyY", KeyCode::KeyY),
    ("Z", KeyCode::KeyZ),
    ("KeyZ", KeyCode::KeyZ),
    ("0", KeyCode::Digit0),
    ("Digit0", KeyCode::Digit0),
    ("1", KeyCode::Digit1),
    ("Digit1", KeyCode::Digit1),
    ("2", KeyCode::Digit2),
    ("Digit2", KeyCode::Digit2),
    ("3", KeyCode::Digit3),
    ("Digit3", KeyCode::Digit3),
    ("4", KeyCode::Digit4),
    ("Digit4", KeyCode::Digit4),
    ("5", KeyCode::Digit5),
    ("Digit5", KeyCode::Digit5),
    ("6", KeyCode::Digit6),
    ("Digit6", KeyCode::Digit6),
    ("7", KeyCode::Digit7),
    ("Digit7", KeyCode::Digit7),
    ("8", KeyCode::Digit8),
    ("Digit8", KeyCode::Digit8),
    ("9", KeyCode::Digit9),
    ("Digit9", KeyCode::Digit9),
    ("Space", KeyCode::Space),
    ("Enter", KeyCode::Enter),
    ("Escape", KeyCode::Escape),
    ("Tab", KeyCode::Tab),
    ("ShiftLeft", KeyCode::ShiftLeft),
    ("ShiftRight", KeyCode::ShiftRight),
    ("ControlLeft", KeyCode::ControlLeft),
    ("ControlRight", KeyCode::ControlRight),
    ("AltLeft", KeyCode::AltLeft),
    ("AltRight", KeyCode::AltRight),
    ("ArrowUp", KeyCode::ArrowUp),
    ("ArrowDown", KeyCode::ArrowDown),
    ("ArrowLeft", KeyCode::ArrowLeft),
    ("ArrowRight", KeyCode::ArrowRight),
];

const MOUSE_BUTTON_MAPPINGS: &[(&str, MouseButton)] = &[
    ("Left", MouseButton::Left),
    ("Right", MouseButton::Right),
    ("Middle", MouseButton::Middle),
    ("Back", MouseButton::Back),
    ("Forward", MouseButton::Forward),
];

/// Resolves a physical key identifier (`"W"`, `"KeyW"`, `"Space"`, `"ArrowUp"`) into [`KeyCode`].
#[must_use]
pub(super) fn parse_key_code(name: &str) -> Option<KeyCode> {
    KEY_MAPPINGS
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
}

/// Resolves a mouse button label (`"Left"`, `"Right"`, `"Middle"`) into [`MouseButton`].
#[must_use]
pub(super) fn parse_mouse_button(name: &str) -> Option<MouseButton> {
    MOUSE_BUTTON_MAPPINGS
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
        .map(|(_, btn)| *btn)
}
