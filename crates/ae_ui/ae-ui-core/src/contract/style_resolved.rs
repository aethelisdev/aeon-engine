// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Resolved cascade style payload passed to [`UiWidget::apply_style`](super::UiWidget::apply_style).
//!
//! Populated by the stylesheet cascade & theme solver (`U2.2`) so widgets consume resolved design
//! tokens uniformly without depending on selector matching internals.

use ae_plugin_api::UiPadding;
use serde::{Deserialize, Serialize};

#[inline]
fn sanitize_color(rgba: [f32; 4]) -> [f32; 4] {
    [
        if rgba[0].is_finite() { rgba[0] } else { 1.0 },
        if rgba[1].is_finite() { rgba[1] } else { 1.0 },
        if rgba[2].is_finite() { rgba[2] } else { 1.0 },
        if rgba[3].is_finite() {
            rgba[3].clamp(0.0, 1.0)
        } else {
            1.0
        },
    ]
}

#[inline]
fn sanitize_non_negative(v: f32) -> Option<f32> {
    (v.is_finite() && v >= 0.0).then_some(v)
}

/// Resolved per-entity cascade tokens applied cleanly via [`UiWidget::apply_style`](super::UiWidget::apply_style).
///
/// Only fields explicitly set (`Some(...)`) overwrite widget properties, preserving per-instance
/// defaults or overrides.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct UiResolvedWidgetStyle {
    /// Background fill RGBA color override.
    pub background_color: Option<[f32; 4]>,
    /// Foreground / text / active icon RGBA color override.
    pub foreground_color: Option<[f32; 4]>,
    /// Border stroke RGBA color override.
    pub border_color: Option<[f32; 4]>,
    /// Border thickness in logical pixels.
    pub border_width: Option<f32>,
    /// Corner radius in logical pixels.
    pub corner_radius: Option<f32>,
    /// Font size in logical pixels.
    pub font_size: Option<f32>,
    /// Resolved font face asset key.
    pub font_id: Option<u64>,
    /// Normalized opacity `[0.0..1.0]`.
    pub opacity: Option<f32>,
    /// Inner container padding override.
    pub padding: Option<UiPadding>,
    /// Interactive disabled flag override.
    pub disabled: Option<bool>,
}

impl UiResolvedWidgetStyle {
    /// Creates an empty style payload leaving all widget fields untouched.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            background_color: None,
            foreground_color: None,
            border_color: None,
            border_width: None,
            corner_radius: None,
            font_size: None,
            font_id: None,
            opacity: None,
            padding: None,
            disabled: None,
        }
    }

    /// Sets [`Self::background_color`], sanitizing non-finite channels.
    #[must_use]
    pub fn with_background_color(mut self, color: [f32; 4]) -> Self {
        self.background_color = Some(sanitize_color(color));
        self
    }

    /// Sets [`Self::foreground_color`], sanitizing non-finite channels.
    #[must_use]
    pub fn with_foreground_color(mut self, color: [f32; 4]) -> Self {
        self.foreground_color = Some(sanitize_color(color));
        self
    }

    /// Sets [`Self::border_color`], sanitizing non-finite channels.
    #[must_use]
    pub fn with_border_color(mut self, color: [f32; 4]) -> Self {
        self.border_color = Some(sanitize_color(color));
        self
    }

    /// Sets [`Self::border_width`] when finite and non-negative.
    #[must_use]
    pub fn with_border_width(mut self, width: f32) -> Self {
        self.border_width = sanitize_non_negative(width);
        self
    }

    /// Sets [`Self::corner_radius`] when finite and non-negative.
    #[must_use]
    pub fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = sanitize_non_negative(radius);
        self
    }

    /// Sets [`Self::font_size`] when finite and strictly positive.
    #[must_use]
    pub fn with_font_size(mut self, size: f32) -> Self {
        self.font_size = (size.is_finite() && size > 0.0).then_some(size);
        self
    }

    /// Sets [`Self::opacity`] clamped to `[0.0, 1.0]` when finite.
    #[must_use]
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        if opacity.is_finite() {
            self.opacity = Some(opacity.clamp(0.0, 1.0));
        }
        self
    }

    /// Merges non-`None` overrides from `higher_priority` on top of `self`.
    pub fn merge_from(&mut self, higher_priority: &Self) {
        if higher_priority.background_color.is_some() {
            self.background_color = higher_priority.background_color;
        }
        if higher_priority.foreground_color.is_some() {
            self.foreground_color = higher_priority.foreground_color;
        }
        if higher_priority.border_color.is_some() {
            self.border_color = higher_priority.border_color;
        }
        if higher_priority.border_width.is_some() {
            self.border_width = higher_priority.border_width;
        }
        if higher_priority.corner_radius.is_some() {
            self.corner_radius = higher_priority.corner_radius;
        }
        if higher_priority.font_size.is_some() {
            self.font_size = higher_priority.font_size;
        }
        if higher_priority.font_id.is_some() {
            self.font_id = higher_priority.font_id;
        }
        if higher_priority.opacity.is_some() {
            self.opacity = higher_priority.opacity;
        }
        if higher_priority.padding.is_some() {
            self.padding = higher_priority.padding;
        }
        if higher_priority.disabled.is_some() {
            self.disabled = higher_priority.disabled;
        }
    }
}
