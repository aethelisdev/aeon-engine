// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Accessibility preferences (`UiAccessibilitySettings`), color-vision deficiency simulation and
//! daltonization matrices (`UiColorBlindMode`), and text-scaling helpers shared across headless
//! `ae-ui-core`, `ae-ui-reactive`, `ae_ui` GPU uniforms, and desktop/runtime hosts (`U4.3`).

use serde::{Deserialize, Serialize};

/// Minimum allowed accessibility text scale multiplier.
pub const MIN_TEXT_SCALE: f32 = 0.5;

/// Maximum allowed accessibility text scale multiplier.
pub const MAX_TEXT_SCALE: f32 = 3.0;

/// Color-vision deficiency correction/simulation filter applied linearly in UI output shaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiColorBlindMode {
    /// No color transformation (identity matrix).
    #[default]
    None,
    /// Red-cone deficiency compensation/simulation (Machado 2009 linear approximation).
    Protanopia,
    /// Green-cone deficiency compensation/simulation (Machado 2009 linear approximation).
    Deuteranopia,
    /// Blue-cone deficiency compensation/simulation (Machado 2009 linear approximation).
    Tritanopia,
    /// Achromatopsia / luminance-only Rec.709 grayscale output.
    Monochromacy,
}

impl UiColorBlindMode {
    /// Returns the row-major 3x3 linear RGB transformation matrix for this mode.
    ///
    /// Neutral gray `[x, x, x]` maps to `[x, x, x]` across all modes.
    #[must_use]
    pub const fn matrix_rows(self) -> [[f32; 3]; 3] {
        match self {
            Self::None => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            // Machado et al. (2009) severity=1.0 linear RGB simulation matrices (row sums == 1.0).
            Self::Protanopia => [
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ],
            Self::Deuteranopia => [
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ],
            Self::Tritanopia => [
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ],
            Self::Monochromacy => [
                [0.212_6, 0.715_2, 0.072_2],
                [0.212_6, 0.715_2, 0.072_2],
                [0.212_6, 0.715_2, 0.072_2],
            ],
        }
    }
}

/// Global user accessibility configuration consumed by layout, animation, styling, AccessKit
/// semantic tree projection, and unified GPU rendering (`U4.3`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiAccessibilitySettings {
    /// Active color-vision deficiency filter mode.
    pub color_blind_mode: UiColorBlindMode,
    /// Requests high-contrast theme palette selection and crisp border emphasis.
    pub high_contrast: bool,
    /// Global multiplicative text scaling factor clamped to `[0.5, 3.0]`.
    pub text_scale: f32,
    /// Snaps springs, tweens, and screen transitions to their final target immediately.
    pub reduce_motion: bool,
    /// Enables incremental `AccessKit` semantic tree updates for assistive technologies.
    pub screen_reader_enabled: bool,
    /// Expands UI localized/display text by `1.5x` with pseudolocalization markers globally.
    pub pseudo_localization: bool,
}

impl Default for UiAccessibilitySettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl UiAccessibilitySettings {
    /// Baseline accessibility settings with zero visual modification (`text_scale = 1.0`).
    pub const DEFAULT: Self = Self {
        color_blind_mode: UiColorBlindMode::None,
        high_contrast: false,
        text_scale: 1.0,
        reduce_motion: false,
        screen_reader_enabled: false,
        pseudo_localization: false,
    };

    /// Returns a sanitized copy with finite, clamped `text_scale`.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let scale = if self.text_scale.is_finite() {
            self.text_scale.clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE)
        } else {
            1.0
        };
        Self {
            text_scale: scale,
            ..*self
        }
    }

    /// Computes effective pixel font size after applying sanitized [`Self::text_scale`].
    #[must_use]
    pub fn effective_font_size(&self, base_px: f32) -> f32 {
        if !base_px.is_finite() || base_px <= 0.0 {
            return 0.0;
        }
        base_px * self.sanitized().text_scale
    }

    /// Returns `true` when an active color-vision matrix must be folded into output shaders.
    #[must_use]
    pub const fn has_color_blind_filter(&self) -> bool {
        !matches!(self.color_blind_mode, UiColorBlindMode::None)
    }

    /// Returns the row-major 3x3 linear matrix for [`Self::color_blind_mode`].
    #[must_use]
    pub const fn color_blind_matrix_rows(&self) -> [[f32; 3]; 3] {
        self.color_blind_mode.matrix_rows()
    }
}

/// Semantic heading rank (`H1`–`H6`) announced by assistive technologies for screen structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UiHeadingLevel {
    /// Primary page or screen title (`level = 1`).
    H1 = 1,
    /// Major section heading (`level = 2`).
    H2 = 2,
    /// Subsection heading (`level = 3`).
    H3 = 3,
    /// Fourth-level heading (`level = 4`).
    H4 = 4,
    /// Fifth-level heading (`level = 5`).
    H5 = 5,
    /// Minor heading (`level = 6`).
    H6 = 6,
}

impl UiHeadingLevel {
    /// Converts a raw numeric heading rank in `1..=6` into a typed [`UiHeadingLevel`].
    #[must_use]
    pub const fn from_u8(level: u8) -> Option<Self> {
        match level {
            1 => Some(Self::H1),
            2 => Some(Self::H2),
            3 => Some(Self::H3),
            4 => Some(Self::H4),
            5 => Some(Self::H5),
            6 => Some(Self::H6),
            _ => None,
        }
    }

    /// Returns the numeric heading level in `1..=6`.
    #[must_use]
    pub const fn level(self) -> u8 {
        self as u8
    }
}

/// Readability-oriented typography profile for dyslexia-friendly font rendering.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiDyslexiaFontProfile {
    /// Enables dyslexia-friendly spacing and preferred font substitution.
    pub enabled: bool,
    /// Extra tracking between characters in `em` units (`[0.0, 0.5]`).
    pub letter_spacing_em: f32,
    /// Extra spacing between words in `em` units (`[0.0, 1.0]`).
    pub word_spacing_em: f32,
    /// Line-height multiplier (`[1.0, 3.0]`).
    pub line_height_multiplier: f32,
    /// Optional registered font asset slot ID used when `enabled` is `true`.
    pub preferred_font_id: Option<u64>,
}

impl Default for UiDyslexiaFontProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            letter_spacing_em: 0.12,
            word_spacing_em: 0.16,
            line_height_multiplier: 1.5,
            preferred_font_id: None,
        }
    }
}

impl UiDyslexiaFontProfile {
    /// Returns a sanitized copy with finite, readability-bounded spacing values.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        Self {
            letter_spacing_em: if self.letter_spacing_em.is_finite() {
                self.letter_spacing_em.clamp(0.0, 0.5)
            } else {
                0.0
            },
            word_spacing_em: if self.word_spacing_em.is_finite() {
                self.word_spacing_em.clamp(0.0, 1.0)
            } else {
                0.0
            },
            line_height_multiplier: if self.line_height_multiplier.is_finite() {
                self.line_height_multiplier.clamp(1.0, 3.0)
            } else {
                1.0
            },
            ..*self
        }
    }
}

/// Multiplies two row-major 3x3 linear color matrices (`a * b`).
#[must_use]
pub const fn mul_mat3_mat3_rows(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    let mut r = 0;
    while r < 3 {
        let mut c = 0;
        while c < 3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
            c += 1;
        }
        r += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color_management::mul_mat3_rows;

    #[test]
    fn color_blind_matrices_preserve_neutral_white_and_sanitize_text_scale() {
        for mode in [
            UiColorBlindMode::None,
            UiColorBlindMode::Protanopia,
            UiColorBlindMode::Deuteranopia,
            UiColorBlindMode::Tritanopia,
            UiColorBlindMode::Monochromacy,
        ] {
            let white = mul_mat3_rows(mode.matrix_rows(), [1.0, 1.0, 1.0]);
            assert!(
                (white[0] - 1.0).abs() < 1e-3,
                "mode={mode:?} white={white:?}"
            );
            assert!(
                (white[1] - 1.0).abs() < 1e-3,
                "mode={mode:?} white={white:?}"
            );
            assert!(
                (white[2] - 1.0).abs() < 1e-3,
                "mode={mode:?} white={white:?}"
            );
        }

        let mono = mul_mat3_rows(
            UiColorBlindMode::Monochromacy.matrix_rows(),
            [1.0, 0.0, 0.0],
        );
        assert!((mono[0] - 0.2126).abs() < 1e-4);
        assert_eq!(mono[0], mono[1]);
        assert_eq!(mono[1], mono[2]);

        let bad = UiAccessibilitySettings {
            text_scale: f32::NAN,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(bad.text_scale, 1.0);
        assert_eq!(
            UiAccessibilitySettings {
                text_scale: 99.0,
                ..Default::default()
            }
            .effective_font_size(16.0),
            48.0
        );
        assert_eq!(bad.effective_font_size(-4.0), 0.0);
    }
}
