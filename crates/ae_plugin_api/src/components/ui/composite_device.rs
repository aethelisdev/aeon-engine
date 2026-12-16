// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin ECS state components for device & action widgets (`UiVirtualJoystick`, `UiActionBar`,
//! `UiKeybindWidget`).

use serde::{Deserialize, Serialize};

/// Thin ECS state component driving an analog touch/pointer [`UiVirtualJoystick`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiVirtualJoystick {
    /// Accessible control name.
    pub label: String,
    /// Outer movement ring radius in logical pixels (`> 0.0`).
    pub base_radius_px: f32,
    /// Radial deadzone fraction in `[0.0..0.9]` suppressing micro-jitter near center.
    pub deadzone_ratio: f32,
    /// Automatically zeroes [`Self::normalized_axis`] when released when `true`.
    #[serde(default = "default_true")]
    pub recenter_on_release: bool,
    /// Resulting normalized unit-disk axis `[-1..=1; 2]`.
    #[serde(default)]
    pub normalized_axis: [f32; 2],
    /// Currently captured multi-touch `pointer_id` (prevents cross-finger hijacking).
    #[serde(default)]
    pub active_pointer_id: Option<u64>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiVirtualJoystick {
    fn default() -> Self {
        Self::new("Move Stick", 64.0)
    }
}

impl UiVirtualJoystick {
    /// Creates a centered virtual thumbstick with `deadzone_ratio = 0.15`.
    #[must_use]
    pub fn new(label: impl Into<String>, base_radius_px: f32) -> Self {
        Self {
            label: label.into(),
            base_radius_px: if base_radius_px.is_finite() && base_radius_px > 0.0 {
                base_radius_px
            } else {
                64.0
            },
            deadzone_ratio: 0.15,
            recenter_on_release: true,
            normalized_axis: [0.0, 0.0],
            active_pointer_id: None,
            is_enabled: true,
        }
    }

    /// Updates [`Self::normalized_axis`] from raw pixel delta `[dx, dy]` relative to stick center,
    /// clamping to unit disk and applying smooth radial deadzone rescaling.
    pub fn update_from_delta(&mut self, delta_px: [f32; 2]) -> bool {
        if !self.is_enabled || !delta_px[0].is_finite() || !delta_px[1].is_finite() {
            return false;
        }
        let radius = if self.base_radius_px.is_finite() && self.base_radius_px > 1.0 {
            self.base_radius_px
        } else {
            64.0
        };
        let dz = if self.deadzone_ratio.is_finite() {
            self.deadzone_ratio.clamp(0.0, 0.9)
        } else {
            0.15
        };

        let len = delta_px[0].hypot(delta_px[1]);
        let norm_mag = (len / radius).clamp(0.0, 1.0);
        let next = if norm_mag <= dz || len <= 1e-6 {
            [0.0, 0.0]
        } else {
            let scaled = ((norm_mag - dz) / (1.0 - dz)).clamp(0.0, 1.0);
            [(delta_px[0] / len) * scaled, (delta_px[1] / len) * scaled]
        };

        let changed = (next[0] - self.normalized_axis[0]).abs() > 1e-4
            || (next[1] - self.normalized_axis[1]).abs() > 1e-4;
        self.normalized_axis = next;
        changed
    }

    /// Releases active touch capture and zeroes [`Self::normalized_axis`] when `recenter_on_release`.
    pub fn release(&mut self) -> bool {
        self.active_pointer_id = None;
        if self.recenter_on_release
            && (self.normalized_axis[0].abs() > 1e-4 || self.normalized_axis[1].abs() > 1e-4)
        {
            self.normalized_axis = [0.0, 0.0];
            return true;
        }
        false
    }
}

/// One action binding entry rendered on a [`UiActionBar`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiActionBarSlot {
    /// Logical action name looked up inside `UiInputGlyphSet` (`[action:{action_name}]`).
    pub action_name: String,
    /// Human-readable caption displayed beside the prompt glyph.
    pub label: String,
    /// Current resolved or fallback prompt label displayed in the slot.
    #[serde(default)]
    pub resolved_prompt: String,
    /// Total cooldown duration in seconds (`0.0` = ready immediately).
    #[serde(default)]
    pub cooldown_sec: f32,
    /// Remaining active cooldown in seconds.
    #[serde(default)]
    pub cooldown_remaining_sec: f32,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl UiActionBarSlot {
    /// Creates an enabled action bar slot referencing `action_name`.
    #[must_use]
    pub fn new(action_name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_name: action_name.into(),
            label: label.into(),
            resolved_prompt: String::new(),
            cooldown_sec: 0.0,
            cooldown_remaining_sec: 0.0,
            is_enabled: true,
        }
    }
}

/// Thin ECS state component driving a dynamic device-aware input prompt action bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiActionBar {
    /// Accessible bar landmark label.
    pub label: String,
    /// Ordered action prompt slots displayed left-to-right.
    pub slots: Vec<UiActionBarSlot>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiActionBar {
    fn default() -> Self {
        Self::new(
            "Action Bar",
            vec![
                UiActionBarSlot::new("confirm", "Confirm"),
                UiActionBarSlot::new("cancel", "Back"),
            ],
        )
    }
}

impl UiActionBar {
    /// Creates an action bar populated with `slots`.
    #[must_use]
    pub fn new(label: impl Into<String>, slots: Vec<UiActionBarSlot>) -> Self {
        Self {
            label: label.into(),
            slots,
            is_enabled: true,
        }
    }

    /// Advances active cooldown timers by `dt_sec`.
    pub fn step_cooldowns(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        for slot in &mut self.slots {
            if slot.cooldown_remaining_sec > 0.0 {
                slot.cooldown_remaining_sec = (slot.cooldown_remaining_sec - dt_sec).max(0.0);
            }
        }
    }
}

/// Thin ECS state component representing an interactive key/gamepad rebinding control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiKeybindWidget {
    /// Logical action name bound cleanly into `ActionMap` & `UiInputGlyphSet`.
    pub action_name: String,
    /// Human-readable control label (e.g. `"Interact"`, `"Jump"`).
    pub display_label: String,
    /// Current human-readable keyboard/mouse binding badge (e.g. `"E"`, `"MouseLeft"`).
    pub bound_keyboard_label: String,
    /// Current human-readable gamepad binding badge (e.g. `"A"`, `"Cross"`).
    pub bound_gamepad_label: String,
    /// `true` while awaiting next key or gamepad button press from user.
    #[serde(default)]
    pub is_listening: bool,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiKeybindWidget {
    fn default() -> Self {
        Self::new("confirm", "Confirm", "Enter", "A")
    }
}

impl UiKeybindWidget {
    /// Constructs a keybind widget displaying initial keyboard and gamepad bindings.
    #[must_use]
    pub fn new(
        action_name: impl Into<String>,
        display_label: impl Into<String>,
        keyboard_label: impl Into<String>,
        gamepad_label: impl Into<String>,
    ) -> Self {
        Self {
            action_name: action_name.into(),
            display_label: display_label.into(),
            bound_keyboard_label: keyboard_label.into(),
            bound_gamepad_label: gamepad_label.into(),
            is_listening: false,
            is_enabled: true,
        }
    }

    /// Enters key-capture listening state when enabled, returning `true` when entered.
    pub fn begin_listening(&mut self) -> bool {
        if !self.is_enabled || self.is_listening {
            return false;
        }
        self.is_listening = true;
        true
    }

    /// Commits a captured `label` into keyboard or gamepad slot and exits listening mode.
    pub fn apply_binding(&mut self, is_gamepad: bool, key_label: impl Into<String>) -> bool {
        let next = key_label.into();
        if !self.is_enabled || next.trim().is_empty() {
            return false;
        }
        self.is_listening = false;
        if is_gamepad {
            self.bound_gamepad_label = next;
        } else {
            self.bound_keyboard_label = next;
        }
        true
    }
}

const fn default_true() -> bool {
    true
}
