// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Automatic active input-device detection (`KeyboardMouse`, 4 standard gamepad profiles,
//! `Touch`) and hardware pointer cursor auto-hide policy when switching to controller input
//! (`U3.2c`).

use serde::{Deserialize, Serialize};

/// Active hardware input device class used for `[action:...]` glyph switching and cursor hiding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum InputDeviceKind {
    /// Desktop keyboard and mouse pointer.
    #[default]
    KeyboardMouse,
    /// Microsoft Xbox / XInput controller glyph layout (`A/B/X/Y`, `LB/RB`).
    Xbox,
    /// Sony PlayStation DualSense / DualShock layout (`Cross/Circle/Square/Triangle`, `L1/R1`).
    PlayStation,
    /// Nintendo Switch Pro / Joy-Con layout (`B/A/Y/X`, `L/R`).
    Switch,
    /// Valve Steam Deck / generic HID controller layout (`A/B/X/Y`, `L1/R1`, `View/Menu`).
    SteamDeck,
    /// Touchscreen / mobile finger pointer input.
    Touch,
}

impl InputDeviceKind {
    /// Returns `true` when this device uses gamepad controller prompts instead of pointer cursors.
    #[must_use]
    pub const fn is_gamepad(self) -> bool {
        matches!(
            self,
            Self::Xbox | Self::PlayStation | Self::Switch | Self::SteamDeck
        )
    }

    /// Infers standard controller layout cleanly from an OS HID controller vendor/product string
    /// (defaults to [`Self::Xbox`] for unrecognized standard XInput pads).
    #[must_use]
    pub fn from_vendor_product_ids(vendor_id: u16, product_id: u16) -> Self {
        match vendor_id {
            // Sony Interactive Entertainment
            0x054C => Self::PlayStation,
            // Nintendo Co., Ltd
            0x057E => Self::Switch,
            // Valve Corporation (Steam Deck / Steam Controller)
            0x28DE if product_id == 0x1205 || product_id == 0x1204 => Self::SteamDeck,
            _ => Self::Xbox,
        }
    }
}

/// Tracks the most recently active input hardware and computes automatic OS pointer visibility.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputDeviceTracker {
    active_device: InputDeviceKind,
    /// Automatically hides the hardware mouse cursor whenever a gamepad becomes active.
    pub hide_cursor_on_gamepad: bool,
    /// Minimum physical cursor delta (px) needed to switch back from gamepad/touch to mouse,
    /// ignoring sub-pixel sensor vibration jitter.
    pub mouse_wakeup_threshold_px: f64,
    pending_mouse_travel_px: f64,
}

impl Default for InputDeviceTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl InputDeviceTracker {
    /// Creates a new tracker defaulting to [`InputDeviceKind::KeyboardMouse`] with auto-hide enabled.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            active_device: InputDeviceKind::KeyboardMouse,
            hide_cursor_on_gamepad: true,
            mouse_wakeup_threshold_px: 4.0,
            pending_mouse_travel_px: 0.0,
        }
    }

    /// Returns the most recently engaged hardware device classification.
    #[must_use]
    pub const fn active_device(&self) -> InputDeviceKind {
        self.active_device
    }

    /// Returns `true` when the OS mouse cursor should stay visible on screen.
    #[must_use]
    pub const fn should_show_cursor(&self) -> bool {
        match self.active_device {
            InputDeviceKind::KeyboardMouse => true,
            InputDeviceKind::Touch => false,
            InputDeviceKind::Xbox
            | InputDeviceKind::PlayStation
            | InputDeviceKind::Switch
            | InputDeviceKind::SteamDeck => !self.hide_cursor_on_gamepad,
        }
    }

    /// Transitions immediately to [`InputDeviceKind::KeyboardMouse`] on key or mouse button press.
    ///
    /// Returns `true` when active device changed.
    pub fn notify_keyboard_or_mouse_button(&mut self) -> bool {
        self.pending_mouse_travel_px = 0.0;
        let changed = self.active_device != InputDeviceKind::KeyboardMouse;
        self.active_device = InputDeviceKind::KeyboardMouse;
        changed
    }

    /// Accumulates mouse pointer delta `(dx, dy)` and switches back to `KeyboardMouse` once total
    /// movement exceeds [`Self::mouse_wakeup_threshold_px`].
    pub fn notify_mouse_motion(&mut self, dx: f64, dy: f64) -> bool {
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        if self.active_device == InputDeviceKind::KeyboardMouse {
            return false;
        }
        let step = (dx * dx + dy * dy).sqrt();
        self.pending_mouse_travel_px += step;
        let threshold = if self.mouse_wakeup_threshold_px.is_finite() {
            self.mouse_wakeup_threshold_px.max(0.0)
        } else {
            4.0
        };
        if self.pending_mouse_travel_px >= threshold {
            self.pending_mouse_travel_px = 0.0;
            self.active_device = InputDeviceKind::KeyboardMouse;
            return true;
        }
        false
    }

    /// Switches active device to `profile` when a gamepad button/stick exceeds deadzone.
    ///
    /// Returns `true` when active device changed.
    pub fn notify_gamepad_input(&mut self, profile: InputDeviceKind) -> bool {
        let resolved = if profile.is_gamepad() {
            profile
        } else {
            InputDeviceKind::Xbox
        };
        self.pending_mouse_travel_px = 0.0;
        let changed = self.active_device != resolved;
        self.active_device = resolved;
        changed
    }

    /// Switches active device cleanly to [`InputDeviceKind::Touch`].
    ///
    /// Returns `true` when active device changed.
    pub fn notify_touch(&mut self) -> bool {
        self.pending_mouse_travel_px = 0.0;
        let changed = self.active_device != InputDeviceKind::Touch;
        self.active_device = InputDeviceKind::Touch;
        changed
    }
}
