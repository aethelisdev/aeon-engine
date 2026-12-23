// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stylus/pen pressure & tilt input state and sanitized custom cursor descriptors.

use serde::{Deserialize, Serialize};

/// Pointer hardware category reported alongside pressure and tilt telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StylusPointerKind {
    /// Standard desktop mouse pointer.
    #[default]
    Mouse,
    /// Finger touch contact.
    Touch,
    /// Pressure-sensitive stylus / pen tip.
    PenTip,
    /// Inverted stylus eraser end.
    PenEraser,
}

/// Sanitized stylus/pen sample (`Copy`, zero allocations).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StylusInputState {
    /// Active pointer hardware kind.
    pub kind: StylusPointerKind,
    /// Normalized tip pressure in `[0.0, 1.0]`.
    pub pressure: f32,
    /// X-axis tilt angle in degrees clamped to `[-90.0, 90.0]`.
    pub tilt_x_deg: f32,
    /// Y-axis tilt angle in degrees clamped to `[-90.0, 90.0]`.
    pub tilt_y_deg: f32,
    /// Barrel rotation angle in degrees wrapped to `[0.0, 360.0)`.
    pub twist_deg: f32,
}

impl Default for StylusInputState {
    fn default() -> Self {
        Self {
            kind: StylusPointerKind::Mouse,
            pressure: 1.0,
            tilt_x_deg: 0.0,
            tilt_y_deg: 0.0,
            twist_deg: 0.0,
        }
    }
}

impl StylusInputState {
    /// Constructs a sanitized stylus sample clamping non-finite or out-of-range telemetry.
    #[must_use]
    pub fn sanitized(
        kind: StylusPointerKind,
        pressure: f32,
        tilt_x_deg: f32,
        tilt_y_deg: f32,
        twist_deg: f32,
    ) -> Self {
        let p = if pressure.is_finite() {
            pressure.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tx = if tilt_x_deg.is_finite() {
            tilt_x_deg.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        let ty = if tilt_y_deg.is_finite() {
            tilt_y_deg.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        let tw = if twist_deg.is_finite() {
            twist_deg.rem_euclid(360.0)
        } else {
            0.0
        };
        Self {
            kind,
            pressure: p,
            tilt_x_deg: tx,
            tilt_y_deg: ty,
            twist_deg: tw,
        }
    }

    /// Evaluates a gamma-shaped pressure response in `[0.0, 1.0]`.
    ///
    /// Falls back cleanly to linear (`gamma = 1.0`) when `gamma` is non-finite or `<= 0.0`.
    #[must_use]
    pub fn pressure_curve(self, gamma: f32) -> f32 {
        let g = if gamma.is_finite() && gamma > 0.0 {
            gamma
        } else {
            1.0
        };
        let p = if self.pressure.is_finite() {
            self.pressure.clamp(0.0, 1.0)
        } else {
            0.0
        };
        p.powf(g)
    }
}

/// Logical cursor shape requested by UI widgets without binding directly to `winit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiCursorShape {
    /// Standard arrow cursor.
    #[default]
    Default,
    /// Interactive pointing hand cursor.
    Pointer,
    /// Text selection I-beam cursor.
    Text,
    /// Horizontal resize cursor.
    ResizeHorizontal,
    /// Vertical resize cursor.
    ResizeVertical,
    /// Diagonal resize cursor.
    ResizeDiagonal,
    /// Open grab hand.
    Grab,
    /// Closed grabbing hand.
    Grabbing,
    /// Precision crosshair.
    Crosshair,
    /// Blocked / disabled indicator.
    NotAllowed,
    /// Custom texture-backed cursor identified by runtime slot ID.
    Custom(u64),
}

/// Cursor presentation descriptor including hotspot offset for custom texture cursors.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct UiCustomCursorSpec {
    /// Desired logical cursor shape or custom asset ID.
    pub shape: UiCursorShape,
    /// Logical pixel hotspot offset `[x, y]` relative to top-left of custom cursor image.
    pub hotspot_px: [f32; 2],
    /// Visibility override (`false` hides OS cursor while focused inside viewport).
    pub visible: bool,
}

impl UiCustomCursorSpec {
    /// Creates a visible cursor specification with sanitized non-negative finite hotspot.
    #[must_use]
    pub fn new(shape: UiCursorShape, hotspot_px: [f32; 2]) -> Self {
        let hx = if hotspot_px[0].is_finite() {
            hotspot_px[0].max(0.0)
        } else {
            0.0
        };
        let hy = if hotspot_px[1].is_finite() {
            hotspot_px[1].max(0.0)
        } else {
            0.0
        };
        Self {
            shape,
            hotspot_px: [hx, hy],
            visible: true,
        }
    }
}
