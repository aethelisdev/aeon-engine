// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Responsive target device breakpoint presets, SafeArea guide rectangles, and dual-screen
//! foldable hinge geometry for the 2D UI Designer preview surface (`U5.2`).
//!
//! Reuses [`SafeAreaInsets`] directly from `ae_ui_core` so runtime layout and editor preview
//! guides share one canonical inset representation.

use crate::types::CanvasAspectRatio;
use ae_plugin_api::UiRect;
use ae_ui_core::SafeAreaInsets;
use serde::{Deserialize, Serialize};

/// Target device viewport preset exposed in the UI Designer responsive preview switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiBreakpointPreset {
    /// Handheld portrait viewport (390×844) with top notch and bottom home-indicator insets.
    PhonePortrait,
    /// Handheld landscape viewport (844×390) with horizontal sensor-housing insets.
    PhoneLandscape,
    /// Tablet viewport (1024×768) with modest status and gesture bar insets.
    Tablet,
    /// Standard desktop Full HD reference viewport (1920×1080).
    #[default]
    Desktop1080p,
    /// Ultrawide 21:9 desktop viewport (2560×1080).
    Ultrawide,
    /// Living-room 10-foot television viewport (1920×1080) with 5% overscan title-safe guides.
    TV10Foot,
    /// Dual-screen foldable viewport (2208×1840) with a centered vertical hinge occlusion region.
    FoldableDual,
}

impl UiBreakpointPreset {
    /// Canonical ordering of all supported responsive breakpoint presets.
    pub const ALL: [Self; 7] = [
        Self::PhonePortrait,
        Self::PhoneLandscape,
        Self::Tablet,
        Self::Desktop1080p,
        Self::Ultrawide,
        Self::TV10Foot,
        Self::FoldableDual,
    ];

    /// Display label used in dropdown menus and preview headers.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PhonePortrait => "Phone Portrait (390×844)",
            Self::PhoneLandscape => "Phone Landscape (844×390)",
            Self::Tablet => "Tablet (1024×768)",
            Self::Desktop1080p => "Desktop 1080p (1920×1080)",
            Self::Ultrawide => "Ultrawide (2560×1080)",
            Self::TV10Foot => "TV 10-Foot (1920×1080)",
            Self::FoldableDual => "Foldable Dual (2208×1840)",
        }
    }

    /// Compact toolbar pill label for narrow editor headers.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::PhonePortrait => "Phone P",
            Self::PhoneLandscape => "Phone L",
            Self::Tablet => "Tablet",
            Self::Desktop1080p => "1080p",
            Self::Ultrawide => "21:9",
            Self::TV10Foot => "TV 10ft",
            Self::FoldableDual => "Foldable",
        }
    }

    /// Zero-based index into [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::PhonePortrait => 0,
            Self::PhoneLandscape => 1,
            Self::Tablet => 2,
            Self::Desktop1080p => 3,
            Self::Ultrawide => 4,
            Self::TV10Foot => 5,
            Self::FoldableDual => 6,
        }
    }

    /// Resolves a zero-based menu index back into a [`UiBreakpointPreset`], clamping out-of-range
    /// values to the final preset.
    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        if idx < Self::ALL.len() {
            Self::ALL[idx]
        } else {
            Self::ALL[Self::ALL.len() - 1]
        }
    }

    /// Returns the logical reference viewport dimensions `[width, height]` in pixels.
    #[must_use]
    pub const fn resolution(self) -> [f32; 2] {
        match self {
            Self::PhonePortrait => [390.0, 844.0],
            Self::PhoneLandscape => [844.0, 390.0],
            Self::Tablet => [1024.0, 768.0],
            Self::Desktop1080p | Self::TV10Foot => [1920.0, 1080.0],
            Self::Ultrawide => [2560.0, 1080.0],
            Self::FoldableDual => [2208.0, 1840.0],
        }
    }

    /// Returns logical safe-area insets for notches, gesture bars, or TV overscan margins.
    #[must_use]
    pub const fn safe_area(self) -> SafeAreaInsets {
        match self {
            Self::PhonePortrait => SafeAreaInsets {
                left: 0.0,
                top: 47.0,
                right: 0.0,
                bottom: 34.0,
            },
            Self::PhoneLandscape => SafeAreaInsets {
                left: 47.0,
                top: 0.0,
                right: 47.0,
                bottom: 21.0,
            },
            Self::Tablet => SafeAreaInsets {
                left: 0.0,
                top: 24.0,
                right: 0.0,
                bottom: 20.0,
            },
            Self::Desktop1080p | Self::Ultrawide => SafeAreaInsets {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            // 5% title-safe overscan margin on 1920×1080 living-room displays.
            Self::TV10Foot => SafeAreaInsets {
                left: 96.0,
                top: 54.0,
                right: 96.0,
                bottom: 54.0,
            },
            Self::FoldableDual => SafeAreaInsets {
                left: 0.0,
                top: 28.0,
                right: 0.0,
                bottom: 24.0,
            },
        }
    }

    /// Computes the usable title-safe [`UiRect`] inside `[0, 0, width, height]` after subtracting
    /// [`Self::safe_area`].
    #[must_use]
    pub fn safe_area_rect(self) -> UiRect {
        let [w, h] = self.resolution();
        let insets = self.safe_area();
        let min_x = insets.left.clamp(0.0, w);
        let min_y = insets.top.clamp(0.0, h);
        let max_x = (w - insets.right).clamp(min_x, w);
        let max_y = (h - insets.bottom).clamp(min_y, h);
        UiRect::new(min_x, min_y, max_x, max_y)
    }

    /// Returns the non-interactive hinge/crease exclusion rectangle for dual-screen foldables.
    #[must_use]
    pub fn hinge_rect(self) -> Option<UiRect> {
        match self {
            Self::FoldableDual => {
                let [w, h] = self.resolution();
                let half_hinge = 20.0;
                Some(UiRect::new(
                    w * 0.5 - half_hinge,
                    0.0,
                    w * 0.5 + half_hinge,
                    h,
                ))
            }
            _ => None,
        }
    }

    /// Maps matching desktop presets back onto [`CanvasAspectRatio`] when synchronized.
    #[must_use]
    pub const fn to_aspect_ratio(self) -> Option<CanvasAspectRatio> {
        match self {
            Self::Desktop1080p | Self::TV10Foot => Some(CanvasAspectRatio::Ratio16x9),
            Self::Ultrawide => Some(CanvasAspectRatio::Ratio21x9),
            Self::Tablet => Some(CanvasAspectRatio::Ratio4x3),
            Self::PhonePortrait | Self::PhoneLandscape | Self::FoldableDual => None,
        }
    }
}

/// Resolves the active designer canvas dimensions from an optional breakpoint override or the
/// fallback [`CanvasAspectRatio`] preset.
#[must_use]
pub fn resolve_active_canvas_size(
    aspect_ratio: CanvasAspectRatio,
    active_breakpoint: Option<UiBreakpointPreset>,
) -> [f32; 2] {
    match active_breakpoint {
        Some(preset) => preset.resolution(),
        None => aspect_ratio.resolution(),
    }
}
