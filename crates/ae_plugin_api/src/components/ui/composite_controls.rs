// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin ECS state components for composite controls (`U3.3b–d`), beginning with
//! [`UiColorPicker`] (canonical RGBA state + deterministic HSV/RGB/Hex conversion utilities).

use serde::{Deserialize, Serialize};
use std::fmt;

/// Active interactive picker tab/slider projection mode on [`UiColorPicker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiColorPickerMode {
    /// Cylindrical Hue (`0..360`), Saturation (`0..1`), and Value (`0..1`) controls.
    #[default]
    Hsv,
    /// Cartesian Red, Green, and Blue (`0..1`) channel controls.
    Rgb,
}

/// Errors returned when parsing hex color strings (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiColorParseError {
    /// Input did not match supported hex nibble lengths (`3`, `4`, `6`, or `8`).
    InvalidLength(usize),
    /// Input contained a non-hexadecimal character.
    InvalidHexDigit,
}

impl fmt::Display for UiColorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength(len) => {
                write!(
                    f,
                    "invalid hex color length ({len}); expected 3, 4, 6, or 8 digits"
                )
            }
            Self::InvalidHexDigit => f.write_str("hex color contains non-hexadecimal characters"),
        }
    }
}

impl std::error::Error for UiColorParseError {}

/// Thin ECS state component driving the composite `ColorPicker` sub-template (`HSV` + `RGB` +
/// `Alpha` sliders + `Hex` text input + preview swatch).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiColorPicker {
    /// Accessible name describing the edited color property.
    pub label: String,
    /// Canonical color value in normalized `[r, g, b, a]` `[0.0..=1.0]`.
    pub rgba: [f32; 4],
    /// Enables the opacity (`A`) channel slider and `#RRGGBBAA` hex formatting when `true`.
    #[serde(default = "default_true")]
    pub show_alpha: bool,
    /// Displays the interactive hex text input field (`#RRGGBB` / `#RRGGBBAA`) when `true`.
    #[serde(default = "default_true")]
    pub show_hex: bool,
    /// Active primary slider channel presentation (`Hsv` or `Rgb`).
    #[serde(default)]
    pub mode: UiColorPickerMode,
    /// Interactive enable flag propagated onto the composite picker tree.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiColorPicker {
    fn default() -> Self {
        Self::new("Color", [1.0, 1.0, 1.0, 1.0])
    }
}

impl UiColorPicker {
    /// Creates a color picker initialized with sanitized `rgba` bounds in `[0.0, 1.0]`.
    #[must_use]
    pub fn new(label: impl Into<String>, rgba: [f32; 4]) -> Self {
        Self {
            label: label.into(),
            rgba: sanitize_rgba(rgba),
            show_alpha: true,
            show_hex: true,
            mode: UiColorPickerMode::Hsv,
            is_enabled: true,
        }
    }

    /// Formats [`Self::rgba`] as uppercase hexadecimal (`#RRGGBBAA` if `show_alpha`, else `#RRGGBB`).
    #[must_use]
    pub fn to_hex(&self) -> String {
        let [r, g, b, a] = sanitize_rgba(self.rgba);
        let rb = (r * 255.0).round() as u8;
        let gb = (g * 255.0).round() as u8;
        let bb = (b * 255.0).round() as u8;
        if self.show_alpha {
            let ab = (a * 255.0).round() as u8;
            format!("#{rb:02X}{gb:02X}{bb:02X}{ab:02X}")
        } else {
            format!("#{rb:02X}{gb:02X}{bb:02X}")
        }
    }

    /// Parses `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` and updates [`Self::rgba`].
    ///
    /// Returns `Ok(true)` when color changed, `Ok(false)` when unchanged within tolerance.
    pub fn set_from_hex(&mut self, input: &str) -> Result<bool, UiColorParseError> {
        let parsed = parse_hex_rgba(input, self.rgba[3])?;
        Ok(self.set_rgba_clamped(parsed))
    }

    /// Assigns sanitized `[r, g, b, a]` in `[0.0, 1.0]`, returning `true` when changed.
    pub fn set_rgba_clamped(&mut self, rgba: [f32; 4]) -> bool {
        if !rgba.iter().all(|c| c.is_finite()) {
            return false;
        }
        let next = sanitize_rgba(rgba);
        if rgba_approx_eq(self.rgba, next) {
            return false;
        }
        self.rgba = next;
        true
    }

    /// Computes `[hue_deg (0..360), saturation (0..1), value (0..1), alpha (0..1)]` from [`Self::rgba`].
    #[must_use]
    pub fn to_hsva(&self) -> [f32; 4] {
        rgba_to_hsva(self.rgba)
    }

    /// Updates [`Self::rgba`] from `[hue_deg, saturation, value, alpha]` and returns whether it changed.
    pub fn set_hsva(&mut self, hsva: [f32; 4]) -> bool {
        if !hsva.iter().all(|c| c.is_finite()) {
            return false;
        }
        self.set_rgba_clamped(hsva_to_rgba(hsva))
    }
}

/// Converts normalized RGBA `[0..1; 4]` into `[hue_deg (0..360), sat (0..1), val (0..1), alpha]`.
#[must_use]
pub fn rgba_to_hsva(rgba: [f32; 4]) -> [f32; 4] {
    let [r, g, b, a] = sanitize_rgba(rgba);
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let delta = max_c - min_c;

    let hue_deg = if delta <= 1e-6 {
        0.0
    } else if (max_c - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max_c - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };

    let sat = if max_c <= 1e-6 { 0.0 } else { delta / max_c };
    [hue_deg.rem_euclid(360.0), sat.clamp(0.0, 1.0), max_c, a]
}

/// Converts `[hue_deg, sat, val, alpha]` back into normalized linear/sRGB RGBA `[0..1; 4]`.
#[must_use]
pub fn hsva_to_rgba(hsva: [f32; 4]) -> [f32; 4] {
    let h = if hsva[0].is_finite() {
        hsva[0].rem_euclid(360.0)
    } else {
        0.0
    };
    let s = if hsva[1].is_finite() {
        hsva[1].clamp(0.0, 1.0)
    } else {
        0.0
    };
    let v = if hsva[2].is_finite() {
        hsva[2].clamp(0.0, 1.0)
    } else {
        0.0
    };
    let a = if hsva[3].is_finite() {
        hsva[3].clamp(0.0, 1.0)
    } else {
        1.0
    };

    let c = v * s;
    let sector = h / 60.0;
    let x = c * (1.0 - ((sector % 2.0) - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = if sector < 1.0 {
        (c, x, 0.0)
    } else if sector < 2.0 {
        (x, c, 0.0)
    } else if sector < 3.0 {
        (0.0, c, x)
    } else if sector < 4.0 {
        (0.0, x, c)
    } else if sector < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
        a,
    ]
}

fn parse_hex_rgba(raw: &str, fallback_alpha: f32) -> Result<[f32; 4], UiColorParseError> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UiColorParseError::InvalidHexDigit);
    }

    let (r, g, b, a) = match hex.len() {
        3 => (
            expand_nibble(hex, 0)?,
            expand_nibble(hex, 1)?,
            expand_nibble(hex, 2)?,
            fallback_alpha.clamp(0.0, 1.0),
        ),
        4 => (
            expand_nibble(hex, 0)?,
            expand_nibble(hex, 1)?,
            expand_nibble(hex, 2)?,
            expand_nibble(hex, 3)?,
        ),
        6 => (
            parse_byte(hex, 0)?,
            parse_byte(hex, 2)?,
            parse_byte(hex, 4)?,
            fallback_alpha.clamp(0.0, 1.0),
        ),
        8 => (
            parse_byte(hex, 0)?,
            parse_byte(hex, 2)?,
            parse_byte(hex, 4)?,
            parse_byte(hex, 6)?,
        ),
        other => return Err(UiColorParseError::InvalidLength(other)),
    };

    Ok([r, g, b, a])
}

fn expand_nibble(hex: &str, idx: usize) -> Result<f32, UiColorParseError> {
    let s = &hex[idx..idx + 1];
    let val = u8::from_str_radix(s, 16).map_err(|_| UiColorParseError::InvalidHexDigit)?;
    Ok(f32::from(val * 17) / 255.0)
}

fn parse_byte(hex: &str, offset: usize) -> Result<f32, UiColorParseError> {
    let s = &hex[offset..offset + 2];
    let val = u8::from_str_radix(s, 16).map_err(|_| UiColorParseError::InvalidHexDigit)?;
    Ok(f32::from(val) / 255.0)
}

fn sanitize_rgba(rgba: [f32; 4]) -> [f32; 4] {
    [
        if rgba[0].is_finite() {
            rgba[0].clamp(0.0, 1.0)
        } else {
            1.0
        },
        if rgba[1].is_finite() {
            rgba[1].clamp(0.0, 1.0)
        } else {
            1.0
        },
        if rgba[2].is_finite() {
            rgba[2].clamp(0.0, 1.0)
        } else {
            1.0
        },
        if rgba[3].is_finite() {
            rgba[3].clamp(0.0, 1.0)
        } else {
            1.0
        },
    ]
}

fn rgba_approx_eq(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-5)
}

const fn default_true() -> bool {
    true
}
