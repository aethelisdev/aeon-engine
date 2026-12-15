// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Winit Event to Iris UI Event Adapter
//!
//! Provides stateless translation from platform window events ([`winit::event::WindowEvent`])
//! into hardware-independent [`irisui_core::event::UiEvent`] primitives.

use irisui_core::event::{
    ImeEvent as IrisImeEvent, KeyCode as IrisKeyCode, MouseButton as IrisMouseButton, UiEvent,
};
use irisui_core::geometry::Point;
use winit::event::{ElementState, Ime as WinitIme, MouseButton as WinitMouseButton, WindowEvent};
use winit::keyboard::{Key, KeyCode as WinitKeyCode, NamedKey, PhysicalKey};

fn physical_key_to_ctrl_letter(physical_key: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical_key else {
        return None;
    };
    Some(match code {
        WinitKeyCode::KeyA => 'a',
        WinitKeyCode::KeyC => 'c',
        WinitKeyCode::KeyV => 'v',
        WinitKeyCode::KeyX => 'x',
        WinitKeyCode::KeyY => 'y',
        WinitKeyCode::KeyZ => 'z',
        _ => return None,
    })
}

fn resolve_keyboard_input(
    logical_key: &Key,
    physical_key: PhysicalKey,
    raw_text: Option<&str>,
    is_pressed: bool,
    ctrl_held: bool,
    shift_held: bool,
) -> UiEvent {
    let (mut key, mapped_text) = winit_key_to_iris(logical_key);
    if ctrl_held {
        if let IrisKeyCode::Character(c) = key
            && ('\x01'..='\x1a').contains(&c)
        {
            key = IrisKeyCode::Character(char::from((c as u8) - 1 + b'a'));
        } else if matches!(key, IrisKeyCode::Other)
            && let Some(ch) = physical_key_to_ctrl_letter(physical_key)
        {
            key = IrisKeyCode::Character(ch);
        }
    }
    let text = if is_pressed && !ctrl_held {
        if matches!(
            key,
            IrisKeyCode::Enter
                | IrisKeyCode::Escape
                | IrisKeyCode::Backspace
                | IrisKeyCode::Delete
                | IrisKeyCode::Tab
        ) {
            None
        } else {
            raw_text.map(str::to_owned).or(mapped_text)
        }
    } else {
        None
    };
    UiEvent::KeyboardInput {
        key,
        text,
        is_pressed,
        ctrl_held,
        shift_held,
    }
}

/// Translates a native Winit [`WindowEvent`] into an Iris UI [`UiEvent`] including keyboard modifier state.
#[must_use]
pub fn winit_to_ui_event_with_modifiers(
    event: &WindowEvent,
    cursor_pos: Point,
    scale_factor: f64,
    ctrl_held: bool,
    shift_held: bool,
) -> Option<UiEvent> {
    match event {
        WindowEvent::KeyboardInput { event: key_ev, .. } => Some(resolve_keyboard_input(
            &key_ev.logical_key,
            key_ev.physical_key,
            key_ev.text.as_deref(),
            key_ev.state == ElementState::Pressed,
            ctrl_held,
            shift_held,
        )),
        _ => winit_to_ui_event(event, cursor_pos, scale_factor),
    }
}

/// Translates a native Winit [`WindowEvent`] into an Iris UI [`UiEvent`].
///
/// Accepts the current cursor position in logical UI points and window HighDPI scale factor
/// to normalize mouse gestures, presses, and wheel motions.
///
/// Returns `Some(UiEvent)` if the platform event corresponds to an active UI gesture
/// (mouse motion, mouse button, mouse wheel, keyboard input, or IME composition).
///
/// # Arguments
///
/// * `event` - Reference to the active window event from the platform event loop.
/// * `cursor_pos` - Current mouse cursor position in logical screen points.
/// * `scale_factor` - Window HighDPI scale factor for normalizing physical pixel deltas.
#[must_use]
pub fn winit_to_ui_event(
    event: &WindowEvent,
    cursor_pos: Point,
    scale_factor: f64,
) -> Option<UiEvent> {
    match event {
        WindowEvent::CursorMoved { .. } => Some(UiEvent::MouseMove { point: cursor_pos }),
        WindowEvent::MouseInput { state, button, .. } => {
            let btn = winit_mouse_button_to_iris(*button);
            match state {
                ElementState::Pressed => Some(UiEvent::MouseDown {
                    button: btn,
                    point: cursor_pos,
                }),
                ElementState::Released => Some(UiEvent::MouseUp {
                    button: btn,
                    point: cursor_pos,
                }),
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let normalized = crate::events::normalize_scroll_delta(*delta, scale_factor);
            Some(UiEvent::MouseScroll {
                delta_x: normalized.x,
                delta_y: normalized.y,
                point: cursor_pos,
            })
        }
        WindowEvent::KeyboardInput { event: key_ev, .. } => Some(resolve_keyboard_input(
            &key_ev.logical_key,
            key_ev.physical_key,
            key_ev.text.as_deref(),
            key_ev.state == ElementState::Pressed,
            false,
            false,
        )),
        WindowEvent::Ime(ime) => Some(UiEvent::Ime(winit_ime_to_iris(ime))),
        WindowEvent::HoveredFile(path) => Some(UiEvent::FileHovered {
            path: path.clone(),
            point: Some(cursor_pos),
        }),
        WindowEvent::DroppedFile(path) => Some(UiEvent::FileDropped {
            paths: vec![path.clone()],
            point: Some(cursor_pos),
        }),
        WindowEvent::HoveredFileCancelled => Some(UiEvent::FileCancelled),
        _ => None,
    }
}

/// Converts a Winit mouse button into an Iris UI [`IrisMouseButton`].
#[must_use]
#[inline]
pub fn winit_mouse_button_to_iris(button: WinitMouseButton) -> IrisMouseButton {
    match button {
        WinitMouseButton::Left => IrisMouseButton::Left,
        WinitMouseButton::Right => IrisMouseButton::Right,
        WinitMouseButton::Middle => IrisMouseButton::Middle,
        WinitMouseButton::Other(b) => IrisMouseButton::Other(b),
        _ => IrisMouseButton::Left,
    }
}

/// Converts a Winit [`Key`] into an Iris UI [`IrisKeyCode`] and an optional text character representation.
#[must_use]
pub fn winit_key_to_iris(key: &Key) -> (IrisKeyCode, Option<String>) {
    match key {
        Key::Named(named) => {
            let (code, text) = match named {
                NamedKey::Backspace => (IrisKeyCode::Backspace, None),
                NamedKey::Delete => (IrisKeyCode::Delete, None),
                NamedKey::Enter => (IrisKeyCode::Enter, None),
                NamedKey::Escape => (IrisKeyCode::Escape, None),
                NamedKey::ArrowLeft => (IrisKeyCode::ArrowLeft, None),
                NamedKey::ArrowRight => (IrisKeyCode::ArrowRight, None),
                NamedKey::ArrowUp => (IrisKeyCode::ArrowUp, None),
                NamedKey::ArrowDown => (IrisKeyCode::ArrowDown, None),
                NamedKey::Home => (IrisKeyCode::Home, None),
                NamedKey::End => (IrisKeyCode::End, None),
                NamedKey::Tab => (IrisKeyCode::Tab, None),
                NamedKey::Space => (IrisKeyCode::Space, Some(" ".to_owned())),
                _ => (IrisKeyCode::Other, None),
            };
            (code, text)
        }
        Key::Character(s) => {
            let mut chars = s.chars();
            if let Some(c) = chars.next() {
                if chars.next().is_none() {
                    (IrisKeyCode::Character(c), Some(s.to_string()))
                } else {
                    (IrisKeyCode::Other, Some(s.to_string()))
                }
            } else {
                (IrisKeyCode::Other, None)
            }
        }
        _ => (IrisKeyCode::Other, None),
    }
}

/// Converts a Winit [`WinitIme`] composition/commit event into an Iris UI [`IrisImeEvent`].
#[must_use]
pub fn winit_ime_to_iris(ime: &WinitIme) -> IrisImeEvent {
    match ime {
        WinitIme::Enabled => IrisImeEvent::Enabled,
        WinitIme::Preedit(str, cursor) => IrisImeEvent::Preedit(str.clone(), *cursor),
        WinitIme::Commit(str) => IrisImeEvent::Commit(str.clone()),
        WinitIme::Disabled => IrisImeEvent::Disabled,
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_keyboard_input;
    use irisui_core::event::{KeyCode as IrisKeyCode, UiEvent};
    use winit::keyboard::{Key, KeyCode as WinitKeyCode, NativeKey, NativeKeyCode, PhysicalKey};

    #[test]
    fn ctrl_z_control_char_normalizes_to_lowercase_z_without_text() {
        let logical = Key::Character("\u{1a}".into());
        let ev = resolve_keyboard_input(
            &logical,
            PhysicalKey::Code(WinitKeyCode::KeyZ),
            Some("\u{1a}"),
            true,
            true,
            false,
        );
        assert!(matches!(
            ev,
            UiEvent::KeyboardInput {
                key: IrisKeyCode::Character('z'),
                text: None,
                is_pressed: true,
                ctrl_held: true,
                shift_held: false,
            }
        ));
    }

    #[test]
    fn ctrl_z_unidentified_logical_falls_back_to_physical_key() {
        let logical = Key::Unidentified(NativeKey::Unidentified);
        let ev = resolve_keyboard_input(
            &logical,
            PhysicalKey::Code(WinitKeyCode::KeyZ),
            None,
            true,
            true,
            false,
        );
        assert!(matches!(
            ev,
            UiEvent::KeyboardInput {
                key: IrisKeyCode::Character('z'),
                text: None,
                is_pressed: true,
                ctrl_held: true,
                shift_held: false,
            }
        ));
    }

    #[test]
    fn plain_typing_preserves_text_and_unidentified_key_stays_other() {
        let typed = Key::Character("5".into());
        assert!(matches!(
            resolve_keyboard_input(
                &typed,
                PhysicalKey::Code(WinitKeyCode::Digit5),
                Some("5"),
                true,
                false,
                false,
            ),
            UiEvent::KeyboardInput {
                key: IrisKeyCode::Character('5'),
                text: Some(ref t),
                ctrl_held: false,
                ..
            } if t == "5"
        ));

        let invalid = Key::Unidentified(NativeKey::Unidentified);
        assert!(matches!(
            resolve_keyboard_input(
                &invalid,
                PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
                None,
                true,
                true,
                false,
            ),
            UiEvent::KeyboardInput {
                key: IrisKeyCode::Other,
                text: None,
                ..
            }
        ));
    }
}
