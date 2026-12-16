// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin ECS state components for scrolling, splitting, and toast notification containers
//! (`UiScrollBar`, `UiScrollView`, `UiSplitter`, `UiToast`).

use serde::{Deserialize, Serialize};

/// Axis orientation shared by [`UiScrollBar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiScrollOrientation {
    /// Top-to-bottom vertical scroll axis.
    #[default]
    Vertical,
    /// Left-to-right horizontal scroll axis.
    Horizontal,
}

/// Thin ECS state component driving a composite `ScrollBar` (`track` + proportional `thumb`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiScrollBar {
    /// Scroll axis orientation (`Vertical` or `Horizontal`).
    pub orientation: UiScrollOrientation,
    /// Minimum inclusive scroll value.
    pub min: f32,
    /// Maximum inclusive scroll value.
    pub max: f32,
    /// Current scroll offset clamped within `[min, max]`.
    pub value: f32,
    /// Normalized thumb-to-track ratio in `[0.05..=1.0]` representing visible content fraction.
    pub viewport_fraction: f32,
    /// Step size applied on track/arrow increments (`> 0.0`).
    pub step: f32,
    /// Linear RGBA track background color.
    pub track_color: [f32; 4],
    /// Linear RGBA draggable thumb color.
    pub thumb_color: [f32; 4],
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiScrollBar {
    fn default() -> Self {
        Self::new(UiScrollOrientation::Vertical, 0.0, 100.0)
    }
}

impl UiScrollBar {
    /// Constructs a scrollbar spanning `[min, max]` along `orientation`.
    #[must_use]
    pub fn new(orientation: UiScrollOrientation, min: f32, max: f32) -> Self {
        let (lo, hi) = sorted_finite_bounds(min, max);
        Self {
            orientation,
            min: lo,
            max: hi,
            value: lo,
            viewport_fraction: 0.25,
            step: 20.0,
            track_color: [0.10, 0.12, 0.16, 0.90],
            thumb_color: [0.35, 0.42, 0.54, 1.0],
            is_enabled: true,
        }
    }

    /// Updates [`Self::value`] clamped within `[min, max]`, returning `true` when changed.
    pub fn set_value_clamped(&mut self, next: f32) -> bool {
        if !next.is_finite() {
            return false;
        }
        let (lo, hi) = sorted_finite_bounds(self.min, self.max);
        let clamped = next.clamp(lo, hi);
        if (self.value - clamped).abs() <= f32::EPSILON {
            return false;
        }
        self.value = clamped;
        true
    }
}

/// Visibility policy for horizontal/vertical scrollbars on [`UiScrollView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiScrollVisibility {
    /// Shows the scrollbar only when `content_size` exceeds `viewport_size` on that axis.
    #[default]
    Auto,
    /// Keeps the scrollbar visible regardless of overflow.
    AlwaysVisible,
    /// Hides the scrollbar while preserving wheel/programmatic scrolling.
    Hidden,
}

/// Thin ECS state component managing viewport scrolling, bounds clamping, and momentum inertia.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiScrollView {
    /// Current `[x, y]` scroll offset in logical pixels (`>= 0`).
    pub scroll_offset: [f32; 2],
    /// Total inner content `[width, height]` in logical pixels.
    pub content_size: [f32; 2],
    /// Visible clipped viewport `[width, height]` in logical pixels.
    pub viewport_size: [f32; 2],
    /// Exponential velocity damping per second during coasting inertia (`>= 0.0`).
    pub inertia_damping: f32,
    /// Instantaneous inertial scroll velocity `[vx, vy]` in px/sec.
    #[serde(default)]
    pub velocity: [f32; 2],
    /// Horizontal scrollbar visibility rule.
    #[serde(default)]
    pub horizontal_bar: UiScrollVisibility,
    /// Vertical scrollbar visibility rule.
    #[serde(default)]
    pub vertical_bar: UiScrollVisibility,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiScrollView {
    fn default() -> Self {
        Self::new([300.0, 200.0], [300.0, 600.0])
    }
}

impl UiScrollView {
    /// Creates a scroll container with finite `viewport_size` and `content_size`.
    #[must_use]
    pub fn new(viewport_size: [f32; 2], content_size: [f32; 2]) -> Self {
        Self {
            scroll_offset: [0.0, 0.0],
            content_size: sanitize_size(content_size),
            viewport_size: sanitize_size(viewport_size),
            inertia_damping: 8.0,
            velocity: [0.0, 0.0],
            horizontal_bar: UiScrollVisibility::Auto,
            vertical_bar: UiScrollVisibility::Auto,
            is_enabled: true,
        }
    }

    /// Computes maximum non-negative `[max_x, max_y]` scroll bounds (`content - viewport`).
    #[must_use]
    pub fn max_scroll_offset(&self) -> [f32; 2] {
        [
            (self.content_size[0] - self.viewport_size[0]).max(0.0),
            (self.content_size[1] - self.viewport_size[1]).max(0.0),
        ]
    }

    /// Applies relative scroll delta `[dx, dy]` clamped cleanly to `[0..=max_scroll_offset]`.
    pub fn scroll_by(&mut self, delta: [f32; 2]) -> bool {
        if !self.is_enabled || !delta[0].is_finite() || !delta[1].is_finite() {
            return false;
        }
        let max = self.max_scroll_offset();
        let nx = (self.scroll_offset[0] + delta[0]).clamp(0.0, max[0]);
        let ny = (self.scroll_offset[1] + delta[1]).clamp(0.0, max[1]);
        let changed =
            (nx - self.scroll_offset[0]).abs() > 1e-4 || (ny - self.scroll_offset[1]).abs() > 1e-4;
        self.scroll_offset = [nx, ny];
        changed
    }

    /// Integrates inertial coasting velocity over `dt_sec` and applies exponential damping.
    pub fn step_inertia(&mut self, dt_sec: f32) -> bool {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return false;
        }
        let moved = self.scroll_by([self.velocity[0] * dt_sec, self.velocity[1] * dt_sec]);
        let damp = (-self.inertia_damping.max(0.0) * dt_sec).exp();
        self.velocity[0] *= damp;
        self.velocity[1] *= damp;
        if self.velocity[0].abs() < 0.5 {
            self.velocity[0] = 0.0;
        }
        if self.velocity[1].abs() < 0.5 {
            self.velocity[1] = 0.0;
        }
        moved
    }
}

/// Split axis dividing two sibling panes inside [`UiSplitter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiSplitterOrientation {
    /// Left/Right vertical divider splitting horizontal space.
    #[default]
    Horizontal,
    /// Top/Bottom horizontal divider splitting vertical space.
    Vertical,
}

/// Thin ECS state component driving a draggable two-pane split container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSplitter {
    /// Split axis orientation (`Horizontal` splits left|right, `Vertical` splits top|bottom).
    pub orientation: UiSplitterOrientation,
    /// Normalized divider ratio `[0.0..=1.0]` allocated to the first pane.
    pub split_ratio: f32,
    /// Minimum extent reserved for the first pane in logical pixels.
    pub min_first_px: f32,
    /// Minimum extent reserved for the second pane in logical pixels.
    pub min_second_px: f32,
    /// Draggable separator handle thickness in logical pixels.
    pub handle_thickness_px: f32,
    /// Linear RGBA handle bar color.
    pub handle_color: [f32; 4],
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiSplitter {
    fn default() -> Self {
        Self::new(UiSplitterOrientation::Horizontal, 0.5)
    }
}

impl UiSplitter {
    /// Creates a splitter divided at `split_ratio` clamped to `[0.05..=0.95]`.
    #[must_use]
    pub fn new(orientation: UiSplitterOrientation, split_ratio: f32) -> Self {
        let ratio = if split_ratio.is_finite() {
            split_ratio.clamp(0.05, 0.95)
        } else {
            0.5
        };
        Self {
            orientation,
            split_ratio: ratio,
            min_first_px: 48.0,
            min_second_px: 48.0,
            handle_thickness_px: 6.0,
            handle_color: [0.24, 0.30, 0.38, 1.0],
            is_enabled: true,
        }
    }

    /// Computes constrained `(first_px, second_px)` pane extents inside `total_extent_px`.
    #[must_use]
    pub fn resolve_pane_extents(&self, total_extent_px: f32) -> (f32, f32) {
        if !total_extent_px.is_finite() || total_extent_px <= 0.0 {
            return (0.0, 0.0);
        }
        let handle = if self.handle_thickness_px.is_finite() && self.handle_thickness_px >= 0.0 {
            self.handle_thickness_px
        } else {
            0.0
        };
        let usable = (total_extent_px - handle).max(0.0);
        let min1 = self.min_first_px.max(0.0).min(usable);
        let min2 = self.min_second_px.max(0.0).min(usable);
        let max1 = (usable - min2).max(min1);
        let desired1 = usable * self.split_ratio.clamp(0.0, 1.0);
        let first = desired1.clamp(min1, max1);
        let second = (usable - first).max(0.0);
        (first, second)
    }

    /// Adjusts [`Self::split_ratio`] from pointer drag delta `delta_px` over `total_extent_px`.
    pub fn apply_pointer_delta_px(&mut self, delta_px: f32, total_extent_px: f32) -> bool {
        if !self.is_enabled
            || !delta_px.is_finite()
            || !total_extent_px.is_finite()
            || total_extent_px <= f32::EPSILON
        {
            return false;
        }
        let (first, second) = self.resolve_pane_extents(total_extent_px);
        let usable = (first + second).max(1.0);
        let next_first = first + delta_px;
        let clamped_ratio = (next_first / usable).clamp(0.0, 1.0);
        let prev_ratio = self.split_ratio;
        self.split_ratio = clamped_ratio;
        let (new_first, _) = self.resolve_pane_extents(total_extent_px);
        self.split_ratio = (new_first / usable).clamp(0.0, 1.0);
        (self.split_ratio - prev_ratio).abs() > 1e-5
    }
}

/// Visual severity tone classifying a transient [`UiToast`] banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiToastSeverity {
    /// Neutral informational banner.
    #[default]
    Info,
    /// Positive completion confirmation.
    Success,
    /// Non-blocking caution alert.
    Warning,
    /// Recoverable error notification.
    Error,
}

/// Thin ECS state component managing a transient notification toast banner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiToast {
    /// Banner heading line.
    pub title: String,
    /// Detailed body message text.
    pub message: String,
    /// Visual tone severity classification.
    pub severity: UiToastSeverity,
    /// Auto-dismiss lifetime in seconds (`0.0` = persistent until manually dismissed).
    pub duration_sec: f32,
    /// Accumulated active time in seconds.
    #[serde(default)]
    pub elapsed_sec: f32,
    /// Displays/enables explicit dismiss button when `true`.
    #[serde(default = "default_true")]
    pub dismissible: bool,
    /// Active toast presentation state.
    #[serde(default = "default_true")]
    pub is_visible: bool,
}

impl Default for UiToast {
    fn default() -> Self {
        Self::new(
            "Notification",
            "Operation completed.",
            UiToastSeverity::Info,
        )
    }
}

impl UiToast {
    /// Constructs a visible toast with standard `4.0s` auto-dismiss duration.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        message: impl Into<String>,
        severity: UiToastSeverity,
    ) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            severity,
            duration_sec: 4.0,
            elapsed_sec: 0.0,
            dismissible: true,
            is_visible: true,
        }
    }

    /// Advances toast lifetime by `dt_sec`, hiding it and returning `true` when expired.
    pub fn tick(&mut self, dt_sec: f32) -> bool {
        if !self.is_visible || !dt_sec.is_finite() || dt_sec < 0.0 {
            return false;
        }
        if !self.duration_sec.is_finite() || self.duration_sec <= 0.0 {
            return false;
        }
        self.elapsed_sec += dt_sec;
        if self.elapsed_sec >= self.duration_sec {
            self.is_visible = false;
            return true;
        }
        false
    }
}

fn sorted_finite_bounds(min: f32, max: f32) -> (f32, f32) {
    let lo = if min.is_finite() { min } else { 0.0 };
    let hi = if max.is_finite() { max } else { lo };
    if lo <= hi { (lo, hi) } else { (hi, lo) }
}

fn sanitize_size(sz: [f32; 2]) -> [f32; 2] {
    [
        if sz[0].is_finite() && sz[0] >= 0.0 {
            sz[0]
        } else {
            0.0
        },
        if sz[1].is_finite() && sz[1] >= 0.0 {
            sz[1]
        } else {
            0.0
        },
    ]
}

const fn default_true() -> bool {
    true
}
