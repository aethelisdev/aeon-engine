// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame keyboard, mouse button, pointer, raw motion, and scroll wheel
//! input tracking paired with [`ActionMap`].

use crate::action_map::ActionMap;
use crate::device::{InputDeviceKind, InputDeviceTracker};
use std::collections::HashSet;
use winit::event::{ElementState, MouseButton, Touch, TouchPhase};
use winit::keyboard::KeyCode;

/// Virtual screen-half role assigned when a touch contact begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TouchRole {
    /// Left screen half acts as a virtual analog movement stick (`MoveForward` / `MoveRight`).
    MoveStick,
    /// Right screen half acts as relative look/aim drag (`mouse_delta`).
    AimLook,
}

/// Active finger contact tracked across frames for mobile touch gameplay input.
#[derive(Debug, Clone, Copy)]
struct ActiveTouch {
    id: u64,
    start_pos: (f64, f64),
    pos: (f64, f64),
    role: TouchRole,
}

/// Logical virtual thumbstick travel radius in device-independent pixels.
const TOUCH_STICK_LOGICAL_RADIUS: f64 = 56.0;

/// Read-only multi-touch pointer contact snapshot exported for UI gesture recognition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchContactSnapshot {
    /// OS-assigned multi-touch finger/pointer identifier.
    pub pointer_id: u64,
    /// Contact start coordinates `[x, y]` in physical screen pixels.
    pub start_pos: [f64; 2],
    /// Latest contact coordinates `[x, y]` in physical screen pixels.
    pub pos: [f64; 2],
}

/// Unified input state manager acting as the Single Source of Truth for physical
/// keyboard keys, mouse buttons, cursor coordinates, raw relative mouse motion,
/// scroll wheel deltas, touch contacts, and virtual action/axis bindings.
pub struct InputManager {
    keys_pressed: HashSet<KeyCode>,
    keys_just_pressed: HashSet<KeyCode>,
    keys_just_released: HashSet<KeyCode>,
    mouse_buttons_pressed: HashSet<MouseButton>,
    mouse_buttons_just_pressed: HashSet<MouseButton>,
    mouse_buttons_just_released: HashSet<MouseButton>,
    cursor_pos: (f64, f64),
    cursor_delta: (f64, f64),
    has_cursor_pos: bool,
    mouse_delta: (f32, f32),
    scroll_delta: (f32, f32),
    active_touches: Vec<ActiveTouch>,
    ui_captured_touches: Vec<u64>,
    touch_viewport: (f64, f64, f64),
    touch_move_axes: (f32, f32),
    /// High-level virtual action and analog axis mapping table.
    pub action_map: ActionMap,
    /// Tracks active input hardware (`KeyboardMouse`, Gamepad, `Touch`) and cursor auto-hide policy.
    pub device_tracker: InputDeviceTracker,
}

impl InputManager {
    /// Creates an empty `InputManager` initialized with [`ActionMap::default_gameplay`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            keys_pressed: HashSet::new(),
            keys_just_pressed: HashSet::new(),
            keys_just_released: HashSet::new(),
            mouse_buttons_pressed: HashSet::new(),
            mouse_buttons_just_pressed: HashSet::new(),
            mouse_buttons_just_released: HashSet::new(),
            cursor_pos: (0.0, 0.0),
            cursor_delta: (0.0, 0.0),
            has_cursor_pos: false,
            mouse_delta: (0.0, 0.0),
            scroll_delta: (0.0, 0.0),
            active_touches: Vec::new(),
            ui_captured_touches: Vec::new(),
            touch_viewport: (1280.0, 720.0, 1.0),
            touch_move_axes: (0.0, 0.0),
            action_map: ActionMap::default(),
            device_tracker: InputDeviceTracker::new(),
        }
    }

    /// Processes a keyboard transition into the three-state key tracking sets.
    ///
    /// OS key-repeat `Pressed` events do not re-trigger `just_pressed` while held.
    pub fn process_key_event(&mut self, keycode: KeyCode, state: ElementState) {
        if state == ElementState::Pressed {
            self.device_tracker.notify_keyboard_or_mouse_button();
            if self.keys_pressed.insert(keycode) {
                self.keys_just_pressed.insert(keycode);
            }
        } else {
            self.keys_pressed.remove(&keycode);
            self.keys_just_released.insert(keycode);
        }
    }

    /// Processes a mouse button transition into the three-state button tracking sets.
    pub fn process_mouse_button_event(&mut self, button: MouseButton, state: ElementState) {
        if state == ElementState::Pressed {
            self.device_tracker.notify_keyboard_or_mouse_button();
            if self.mouse_buttons_pressed.insert(button) {
                self.mouse_buttons_just_pressed.insert(button);
            }
        } else {
            self.mouse_buttons_pressed.remove(&button);
            self.mouse_buttons_just_released.insert(button);
        }
    }

    /// Updates cursor coordinates in physical pixels and accumulates per-frame `cursor_delta`.
    ///
    /// The very first sample initializes `cursor_pos` without producing a synthetic delta spike.
    /// Non-finite coordinates are ignored.
    pub fn process_cursor_moved(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if self.has_cursor_pos {
            let dx = x - self.cursor_pos.0;
            let dy = y - self.cursor_pos.1;
            self.cursor_delta.0 += dx;
            self.cursor_delta.1 += dy;
            self.device_tracker.notify_mouse_motion(dx, dy);
        } else {
            self.has_cursor_pos = true;
        }
        self.cursor_pos = (x, y);
    }

    /// Updates cursor coordinates without modifying `cursor_delta` (used when warping cursor).
    ///
    /// Non-finite coordinates are ignored.
    pub fn set_cursor_pos(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.cursor_pos = (x, y);
        self.has_cursor_pos = true;
    }

    /// Accumulates un-clamped relative hardware mouse motion deltas for the current frame.
    ///
    /// Non-finite deltas are ignored.
    pub fn add_mouse_delta(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.mouse_delta.0 += dx;
        self.mouse_delta.1 += dy;
    }

    /// Accumulates scroll wheel deltas (`x`, `y`) for the current frame.
    ///
    /// Non-finite deltas are ignored.
    pub fn process_mouse_wheel(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.scroll_delta.0 += dx;
        self.scroll_delta.1 += dy;
    }

    /// Clears single-frame transitions (`just_pressed`, `just_released`) and per-frame
    /// relative deltas (`cursor_delta`, `mouse_delta`, `scroll_delta`) at frame end.
    pub fn end_frame(&mut self) {
        self.keys_just_pressed.clear();
        self.keys_just_released.clear();
        self.mouse_buttons_just_pressed.clear();
        self.mouse_buttons_just_released.clear();
        self.cursor_delta = (0.0, 0.0);
        self.mouse_delta = (0.0, 0.0);
        self.scroll_delta = (0.0, 0.0);
    }

    /// Returns current physical cursor coordinates `(x, y)`.
    #[must_use]
    pub fn cursor_pos(&self) -> (f64, f64) {
        self.cursor_pos
    }

    /// Returns accumulated per-frame cursor pixel movement `(dx, dy)`.
    #[must_use]
    pub fn cursor_delta(&self) -> (f64, f64) {
        self.cursor_delta
    }

    /// Returns accumulated relative hardware mouse motion `(dx, dy)` for the current frame.
    #[must_use]
    pub fn mouse_delta(&self) -> (f32, f32) {
        self.mouse_delta
    }

    /// Returns a mutable reference to `mouse_delta` for controllers that consume and reset it.
    pub fn mouse_delta_mut(&mut self) -> &mut (f32, f32) {
        &mut self.mouse_delta
    }

    /// Resets accumulated hardware `mouse_delta` to `(0.0, 0.0)`.
    pub fn clear_mouse_delta(&mut self) {
        self.mouse_delta = (0.0, 0.0);
    }

    /// Returns accumulated scroll wheel delta `(dx, dy)` for the current frame.
    #[must_use]
    pub fn scroll_delta(&self) -> (f32, f32) {
        self.scroll_delta
    }

    /// Returns `true` while `keycode` is held down.
    #[must_use]
    pub fn is_key_pressed(&self, keycode: KeyCode) -> bool {
        self.keys_pressed.contains(&keycode)
    }

    /// Returns `true` only on the frame `keycode` transitioned to pressed.
    #[must_use]
    pub fn is_key_just_pressed(&self, keycode: KeyCode) -> bool {
        self.keys_just_pressed.contains(&keycode)
    }

    /// Returns `true` only on the frame `keycode` transitioned to released.
    #[must_use]
    pub fn is_key_just_released(&self, keycode: KeyCode) -> bool {
        self.keys_just_released.contains(&keycode)
    }

    /// Returns `true` if either left or right Control modifier key is held down.
    #[must_use]
    pub fn is_ctrl_pressed(&self) -> bool {
        self.is_key_pressed(KeyCode::ControlLeft) || self.is_key_pressed(KeyCode::ControlRight)
    }

    /// Returns `true` if either left or right Shift modifier key is held down.
    #[must_use]
    pub fn is_shift_pressed(&self) -> bool {
        self.is_key_pressed(KeyCode::ShiftLeft) || self.is_key_pressed(KeyCode::ShiftRight)
    }

    /// Returns `true` if either left or right Alt modifier key is held down.
    #[must_use]
    pub fn is_alt_pressed(&self) -> bool {
        self.is_key_pressed(KeyCode::AltLeft) || self.is_key_pressed(KeyCode::AltRight)
    }

    /// Returns `true` while `button` is held down.
    #[must_use]
    pub fn is_mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.mouse_buttons_pressed.contains(&button)
    }

    /// Returns `true` only on the frame `button` transitioned to pressed.
    #[must_use]
    pub fn is_mouse_button_just_pressed(&self, button: MouseButton) -> bool {
        self.mouse_buttons_just_pressed.contains(&button)
    }

    /// Returns `true` only on the frame `button` transitioned to released.
    #[must_use]
    pub fn is_mouse_button_just_released(&self, button: MouseButton) -> bool {
        self.mouse_buttons_just_released.contains(&button)
    }

    /// Clears all held and transient key/mouse states, active touches, and motion deltas
    /// (used on focus loss or pause transitions).
    pub fn clear_pressed_keys(&mut self) {
        self.keys_pressed.clear();
        self.keys_just_pressed.clear();
        self.keys_just_released.clear();
        self.mouse_buttons_pressed.clear();
        self.mouse_buttons_just_pressed.clear();
        self.mouse_buttons_just_released.clear();
        self.active_touches.clear();
        self.ui_captured_touches.clear();
        self.touch_move_axes = (0.0, 0.0);
        self.cursor_delta = (0.0, 0.0);
        self.mouse_delta = (0.0, 0.0);
        self.scroll_delta = (0.0, 0.0);
    }

    /// Updates target surface dimensions in physical pixels and DPI scale factor for touch
    /// split-screen deadzone and sensitivity scaling.
    ///
    /// Non-finite or non-positive values are clamped safely to minimum valid defaults.
    pub fn set_touch_viewport(&mut self, width: u32, height: u32, scale_factor: f64) {
        let w = f64::from(width.max(1));
        let h = f64::from(height.max(1));
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor.clamp(0.5, 8.0)
        } else {
            1.0
        };
        self.touch_viewport = (w, h, scale);
    }

    /// Processes a [`winit::event::Touch`] contact while suppressing virtual dual-thumb stick/aim
    /// motion for any finger that began on an interactive UI control (`ui_hit == true`).
    ///
    /// Always switches [`Self::device_tracker`] to `Touch` so dynamic input prompts stay accurate.
    pub fn process_touch_event_with_ui_hit(&mut self, touch: Touch, ui_hit: bool) {
        self.process_touch_sample_with_ui_hit(
            touch.phase,
            touch.id,
            touch.location.x,
            touch.location.y,
            ui_hit,
        );
    }

    /// Primitive numeric counterpart of [`Self::process_touch_event_with_ui_hit`] for deterministic
    /// testing and headless callers.
    pub fn process_touch_sample_with_ui_hit(
        &mut self,
        phase: TouchPhase,
        finger_id: u64,
        physical_x: f64,
        physical_y: f64,
        ui_hit: bool,
    ) {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return;
        }
        match phase {
            TouchPhase::Started => {
                if ui_hit {
                    if !self.ui_captured_touches.contains(&finger_id) {
                        self.ui_captured_touches.push(finger_id);
                    }
                    self.device_tracker.notify_touch();
                    return;
                }
                self.ui_captured_touches.retain(|&id| id != finger_id);
            }
            TouchPhase::Moved => {
                if self.ui_captured_touches.contains(&finger_id) {
                    self.device_tracker.notify_touch();
                    return;
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let prev_len = self.ui_captured_touches.len();
                self.ui_captured_touches.retain(|&id| id != finger_id);
                if self.ui_captured_touches.len() != prev_len {
                    self.device_tracker.notify_touch();
                    return;
                }
            }
        }
        self.process_touch_sample(phase, finger_id, physical_x, physical_y);
    }

    /// Processes a [`winit::event::Touch`] contact into virtual dual-thumb movement/aim inputs.
    ///
    /// Left-half touches drive virtual movement stick axes (`MoveForward` / `MoveRight`) using a
    /// DPI-scaled logical radius; right-half touches drive relative aim look deltas (`mouse_delta`).
    /// Non-finite coordinates are safely ignored.
    pub fn process_touch_event(&mut self, touch: Touch) {
        self.process_touch_sample(touch.phase, touch.id, touch.location.x, touch.location.y);
    }

    /// Primitive numeric counterpart of [`Self::process_touch_event`] for deterministic testing
    /// and headless callers.
    pub fn process_touch_sample(
        &mut self,
        phase: TouchPhase,
        finger_id: u64,
        physical_x: f64,
        physical_y: f64,
    ) {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return;
        }
        self.device_tracker.notify_touch();
        match phase {
            TouchPhase::Started => {
                let role = if physical_x < self.touch_viewport.0 * 0.5 {
                    TouchRole::MoveStick
                } else {
                    TouchRole::AimLook
                };
                if let Some(existing) = self.active_touches.iter_mut().find(|t| t.id == finger_id) {
                    existing.start_pos = (physical_x, physical_y);
                    existing.pos = (physical_x, physical_y);
                    existing.role = role;
                } else {
                    self.active_touches.push(ActiveTouch {
                        id: finger_id,
                        start_pos: (physical_x, physical_y),
                        pos: (physical_x, physical_y),
                        role,
                    });
                }
                if self.active_touches.len() == 1 {
                    self.set_cursor_pos(physical_x, physical_y);
                }
                self.recompute_touch_move_axes();
            }
            TouchPhase::Moved => {
                let inv_scale = 1.0 / self.touch_viewport.2.max(0.5);
                let is_primary = self
                    .active_touches
                    .first()
                    .is_some_and(|t| t.id == finger_id);
                let mut aim_delta: Option<(f32, f32)> = None;
                let mut cursor_delta_sample: Option<(f64, f64)> = None;

                if let Some(touch) = self.active_touches.iter_mut().find(|t| t.id == finger_id) {
                    let dx = physical_x - touch.pos.0;
                    let dy = physical_y - touch.pos.1;
                    touch.pos = (physical_x, physical_y);
                    if touch.role == TouchRole::AimLook {
                        aim_delta = Some(((dx * inv_scale) as f32, (dy * inv_scale) as f32));
                    }
                    if is_primary {
                        cursor_delta_sample = Some((dx, dy));
                    }
                }

                if let Some((adx, ady)) = aim_delta {
                    self.add_mouse_delta(adx, ady);
                }
                if let Some((cdx, cdy)) = cursor_delta_sample {
                    self.cursor_delta.0 += cdx;
                    self.cursor_delta.1 += cdy;
                    self.cursor_pos = (physical_x, physical_y);
                    self.has_cursor_pos = true;
                }
                self.recompute_touch_move_axes();
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.active_touches.retain(|t| t.id != finger_id);
                self.recompute_touch_move_axes();
            }
        }
    }

    fn recompute_touch_move_axes(&mut self) {
        let radius_px = (TOUCH_STICK_LOGICAL_RADIUS * self.touch_viewport.2).max(16.0);
        let Some(stick) = self
            .active_touches
            .iter()
            .find(|t| t.role == TouchRole::MoveStick)
        else {
            self.touch_move_axes = (0.0, 0.0);
            return;
        };
        let dx = ((stick.pos.0 - stick.start_pos.0) / radius_px).clamp(-1.0, 1.0) as f32;
        let dy = ((stick.start_pos.1 - stick.pos.1) / radius_px).clamp(-1.0, 1.0) as f32;
        self.touch_move_axes = (dx, dy);
    }

    /// Returns additional analog axis contribution synthesized by the active virtual touch stick.
    #[must_use]
    pub fn touch_axis_contribution(&self, axis_name: &str) -> f32 {
        match axis_name {
            "MoveRight" => self.touch_move_axes.0,
            "MoveForward" => self.touch_move_axes.1,
            _ => 0.0,
        }
    }

    /// Returns the number of currently active tracked touch contacts.
    #[must_use]
    pub fn active_touch_count(&self) -> usize {
        self.active_touches.len()
    }

    /// Invokes `visitor` for each active multi-touch pointer contact without allocating heap memory.
    pub fn for_each_touch_contact(&self, mut visitor: impl FnMut(TouchContactSnapshot)) {
        for t in &self.active_touches {
            visitor(TouchContactSnapshot {
                pointer_id: t.id,
                start_pos: [t.start_pos.0, t.start_pos.1],
                pos: [t.pos.0, t.pos.1],
            });
        }
    }

    /// Returns `true` if any key bound to logical `action_name` is currently held down.
    #[must_use]
    pub fn is_action_pressed(&self, action_name: &str) -> bool {
        self.action_map.is_action_pressed(self, action_name)
    }

    /// Returns `true` if any key bound to logical `action_name` was pressed this frame.
    #[must_use]
    pub fn is_action_just_pressed(&self, action_name: &str) -> bool {
        self.action_map.is_action_just_pressed(self, action_name)
    }

    /// Returns `true` if any key bound to logical `action_name` was released this frame.
    #[must_use]
    pub fn is_action_just_released(&self, action_name: &str) -> bool {
        self.action_map.is_action_just_released(self, action_name)
    }

    /// Records hardware gamepad activity for `[action:...]` glyph switching and cursor auto-hide.
    pub fn report_gamepad_activity(&mut self, profile: InputDeviceKind) -> bool {
        self.device_tracker.notify_gamepad_input(profile)
    }

    /// Returns currently active input device classification.
    #[must_use]
    pub const fn active_device(&self) -> InputDeviceKind {
        self.device_tracker.active_device()
    }

    /// Returns `true` when OS cursor should stay visible (auto-hidden when gamepad/touch is active).
    #[must_use]
    pub const fn should_show_pointer_cursor(&self) -> bool {
        self.device_tracker.should_show_cursor()
    }

    /// Returns the combined clamped analog axis value in `[-1.0, 1.0]` for `axis_name`.
    #[must_use]
    pub fn get_axis(&self, axis_name: &str) -> f32 {
        self.action_map.get_axis(self, axis_name)
    }
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new()
    }
}
