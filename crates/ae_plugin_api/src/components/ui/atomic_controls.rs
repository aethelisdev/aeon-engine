// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Atomic UI selection group and numeric stepper components (`UiToggleGroup`, `UiRadioOption`,
//! `UiSpinBox`) extending `widgets.rs` with zero-dependency ECS schemas.

use crate::identity::EntityGuid;
use serde::{Deserialize, Serialize};

/// Coordinator component grouping mutually exclusive radio options or toggle controls.
///
/// Serves both strict radio groups (`allow_switch_off = false`, `multi_select = false`) and
/// toggle groups (`allow_switch_off = true` or `multi_select = true`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiToggleGroup {
    /// Accessible name describing the option group.
    pub label: String,
    /// When `true`, clicking the currently selected option unchecks it (`ToggleGroup` mode).
    /// When `false`, at least one option stays selected (`RadioGroup` mode).
    pub allow_switch_off: bool,
    /// When `true`, sibling options toggle independently instead of mutually excluding each other.
    pub multi_select: bool,
    /// GUID of the currently active option entity (last activated in multi-select mode).
    #[serde(default)]
    pub active_option: Option<EntityGuid>,
    /// Interactive enable flag inherited by child options.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiToggleGroup {
    fn default() -> Self {
        Self::radio("Options")
    }
}

impl UiToggleGroup {
    /// Creates a strict mutually exclusive radio group (`allow_switch_off = false`).
    #[must_use]
    pub fn radio(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            allow_switch_off: false,
            multi_select: false,
            active_option: None,
            is_enabled: true,
        }
    }

    /// Creates a single-selection toggle group allowing zero selected items.
    #[must_use]
    pub fn toggle_group(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            allow_switch_off: true,
            multi_select: false,
            active_option: None,
            is_enabled: true,
        }
    }

    /// Creates an independent multi-selection toggle group.
    #[must_use]
    pub fn multi_toggle_group(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            allow_switch_off: true,
            multi_select: true,
            active_option: None,
            is_enabled: true,
        }
    }
}

/// Interactive option item controlled either by an ancestor or GUID-linked [`UiToggleGroup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiRadioOption {
    /// Explicit [`UiToggleGroup`] host entity GUID; `None` resolves nearest ancestor `UiToggleGroup`.
    #[serde(default)]
    pub group_guid: Option<EntityGuid>,
    /// Machine-readable value identifier emitted when this option is selected.
    pub value: String,
    /// Display caption and accessibility name.
    pub label: String,
    /// Active checked/selected state.
    pub is_selected: bool,
    /// Local interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    /// Linear RGBA background color when unselected.
    pub normal_color: [f32; 4],
    /// Linear RGBA background color when selected.
    pub selected_color: [f32; 4],
    /// Linear RGBA inner radio/check dot color.
    pub check_color: [f32; 4],
}

impl Default for UiRadioOption {
    fn default() -> Self {
        Self::new("Option", "option")
    }
}

impl UiRadioOption {
    /// Creates an unselected option item with readable defaults.
    #[must_use]
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            group_guid: None,
            value: value.into(),
            label: label.into(),
            is_selected: false,
            is_enabled: true,
            normal_color: [0.15, 0.18, 0.24, 1.0],
            selected_color: [0.20, 0.34, 0.52, 1.0],
            check_color: [0.35, 0.72, 0.98, 1.0],
        }
    }

    /// Links this option explicitly to an external [`UiToggleGroup`] entity GUID.
    #[must_use]
    pub const fn with_group(mut self, group_guid: EntityGuid) -> Self {
        self.group_guid = Some(group_guid);
        self
    }

    /// Sets the initial selected state cleanly via builder pattern.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.is_selected = selected;
        self
    }
}

/// Numeric stepper input field supporting finite bounds, precision formatting, and wrap-around.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSpinBox {
    /// Minimum inclusive numeric value.
    pub min: f32,
    /// Maximum inclusive numeric value.
    pub max: f32,
    /// Current finite numeric value clamped within `[min, max]`.
    pub value: f32,
    /// Discrete increment magnitude per step (`> 0.0`).
    pub step: f32,
    /// Fractional decimal precision for string formatting (`0..=6`).
    pub decimal_places: u8,
    /// When `true`, stepping past `max` wraps to `min` and vice versa.
    pub wrap: bool,
    /// Optional prefix string displayed before the formatted number (e.g. `"$"`).
    #[serde(default)]
    pub prefix: String,
    /// Optional unit suffix string displayed after the formatted number (e.g. `" px"`).
    #[serde(default)]
    pub suffix: String,
    /// Linear RGBA value text color.
    pub text_color: [f32; 4],
    /// Linear RGBA field fill color.
    pub background_color: [f32; 4],
    /// Linear RGBA outline stroke color.
    pub border_color: [f32; 4],
    /// Whether stepper buttons and keyboard stepping accept input.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiSpinBox {
    fn default() -> Self {
        Self::new(0.0, 100.0, 0.0, 1.0)
    }
}

impl UiSpinBox {
    /// Constructs a numeric spin box with normalized bounds and positive step fallback.
    #[must_use]
    pub fn new(min: f32, max: f32, value: f32, step: f32) -> Self {
        let lo = if min.is_finite() { min } else { 0.0 };
        let hi_raw = if max.is_finite() { max } else { lo };
        let (safe_min, safe_max) = if lo <= hi_raw {
            (lo, hi_raw)
        } else {
            (hi_raw, lo)
        };
        let safe_step = if step.is_finite() && step > 0.0 {
            step
        } else {
            1.0
        };
        let safe_val = if value.is_finite() {
            value.clamp(safe_min, safe_max)
        } else {
            safe_min
        };
        Self {
            min: safe_min,
            max: safe_max,
            value: safe_val,
            step: safe_step,
            decimal_places: 0,
            wrap: false,
            prefix: String::new(),
            suffix: String::new(),
            text_color: [1.0, 1.0, 1.0, 1.0],
            background_color: [0.10, 0.12, 0.17, 1.0],
            border_color: [0.25, 0.35, 0.45, 0.90],
            is_enabled: true,
        }
    }

    /// Formats [`Self::value`] with `prefix`, [`Self::decimal_places`], and `suffix`.
    #[must_use]
    pub fn formatted_value(&self) -> String {
        let precision = usize::from(self.decimal_places.min(6));
        let clean = if self.value.is_finite() {
            if self.value.abs() < 1e-6 {
                0.0
            } else {
                self.value
            }
        } else {
            self.min
        };
        format!("{}{clean:.precision$}{}", self.prefix, self.suffix)
    }

    /// Updates [`Self::value`] clamped within `[min, max]`, ignoring `NaN`/infinite inputs.
    ///
    /// Returns `true` when [`Self::value`] actually changed.
    pub fn set_value_clamped(&mut self, next: f32) -> bool {
        if !next.is_finite() {
            return false;
        }
        let (lo, hi) = normalized_bounds(self.min, self.max);
        let clamped = next.clamp(lo, hi);
        if (self.value - clamped).abs() <= f32::EPSILON {
            return false;
        }
        self.value = clamped;
        true
    }

    /// Steps [`Self::value`] by `delta_steps * self.step`, clamping or wrapping within `[min, max]`.
    ///
    /// Returns `false` if disabled, `delta_steps == 0`, or the clamped result equals the prior value.
    pub fn step_by(&mut self, delta_steps: i32) -> bool {
        if !self.is_enabled || delta_steps == 0 {
            return false;
        }
        let (lo, hi) = normalized_bounds(self.min, self.max);
        let safe_step = if self.step.is_finite() && self.step > 0.0 {
            self.step
        } else {
            1.0
        };
        let raw = self.value + (delta_steps as f32) * safe_step;
        let resolved = if !raw.is_finite() {
            return false;
        } else if self.wrap && (hi - lo) > f32::EPSILON {
            let span = hi - lo;
            lo + (raw - lo).rem_euclid(span + safe_step).min(span)
        } else {
            raw.clamp(lo, hi)
        };
        if (self.value - resolved).abs() <= f32::EPSILON {
            return false;
        }
        self.value = resolved;
        true
    }
}

fn normalized_bounds(min: f32, max: f32) -> (f32, f32) {
    let lo = if min.is_finite() { min } else { 0.0 };
    let hi = if max.is_finite() { max } else { lo };
    if lo <= hi { (lo, hi) } else { (hi, lo) }
}

const fn default_true() -> bool {
    true
}
