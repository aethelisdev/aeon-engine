// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single-axis inertial scroll physics with rubber-band overscroll resistance, spring-back
//! settling, snap targets, and pull-to-refresh state transitions.
//!
//! All operations are strictly `Copy`, zero-allocation, `NaN`-safe, and honor `reduce_motion`.

use serde::{Deserialize, Serialize};

const MAX_SCROLL_DT: f32 = 0.25;

/// Tunable parameters governing scroll inertia, overscroll resistance, snapping, and refresh.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScrollFeelConfig {
    /// Exponential velocity decay rate (`1/sec`) applied during free-coasting inertia.
    pub friction: f32,
    /// Minimum velocity magnitude (`px/sec`) below which inertia stops cleanly.
    pub min_velocity: f32,
    /// Maximum allowed fling speed (`px/sec`).
    pub max_velocity: f32,
    /// Asymptotic rubber-band drag factor in `(0.0, 1.0]` applied past content edges.
    pub rubber_band_factor: f32,
    /// Maximum visual overscroll distance (`px`) allowed past either boundary.
    pub max_overscroll: f32,
    /// Spring-back stiffness (`1/sec`) pulling overscrolled content toward `[0, max_scroll]`.
    pub bounce_return_rate: f32,
    /// Optional uniform snap interval (`px`); `None` disables grid snapping.
    pub snap_interval: Option<f32>,
    /// Pull distance past top edge (`px`) required to arm pull-to-refresh (`0.0` disables).
    pub refresh_threshold: f32,
}

impl Default for ScrollFeelConfig {
    fn default() -> Self {
        Self {
            friction: 5.5,
            min_velocity: 8.0,
            max_velocity: 4800.0,
            rubber_band_factor: 0.45,
            max_overscroll: 120.0,
            bounce_return_rate: 14.0,
            snap_interval: None,
            refresh_threshold: 72.0,
        }
    }
}

/// Pull-to-refresh lifecycle state tracked on a scrollable axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ScrollRefreshState {
    /// Not currently pulled past the top edge.
    #[default]
    Idle,
    /// Pulled past `0.0` but below [`ScrollFeelConfig::refresh_threshold`].
    Pulling,
    /// Pulled at or past [`ScrollFeelConfig::refresh_threshold`]; releasing triggers refresh.
    ReadyToRefresh,
    /// Refresh triggered and awaiting caller [`ScrollAxisState::finish_refresh`].
    Refreshing,
}

/// Outcome returned by [`ScrollAxisState::step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollStepOutcome {
    /// `true` when scroll offset or velocity moved this step.
    pub changed: bool,
    /// `true` once on the exact release frame that transitions into [`ScrollRefreshState::Refreshing`].
    pub refresh_triggered: bool,
    /// Effective overscroll offset (`< 0.0` top pull, `> 0.0` bottom pull, `0.0` in bounds).
    pub overscroll: f32,
}

/// Deterministic single-axis scroll state machine (`Copy`, zero heap allocations).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollAxisState {
    /// Current scroll offset in logical pixels (may temporarily extend past `[0, max_scroll]`).
    pub offset: f32,
    /// Instantaneous coasting velocity in logical pixels per second.
    pub velocity: f32,
    /// Upper scrollable bound (`max(0.0, content_extent - viewport_extent)`).
    pub max_scroll: f32,
    /// Active drag interaction flag disabling inertia decay while held.
    pub dragging: bool,
    /// Current pull-to-refresh state.
    pub refresh: ScrollRefreshState,
}

impl ScrollAxisState {
    /// Creates a resting scroll axis bounded to `[0.0, max(0.0, max_scroll)]`.
    #[must_use]
    pub fn new(max_scroll: f32) -> Self {
        Self {
            max_scroll: clean_non_neg(max_scroll),
            ..Self::default()
        }
    }

    /// Updates `max_scroll` safely (clamping non-finite/negative values to `0.0`).
    pub fn set_max_scroll(&mut self, max_scroll: f32) {
        self.max_scroll = clean_non_neg(max_scroll);
    }

    /// Applies an interactive drag delta in logical pixels with rubber-band edge resistance.
    ///
    /// Positive `delta_px` drags content downward (decreasing `offset` toward top / pull-to-refresh).
    pub fn drag_by(&mut self, delta_px: f32, config: &ScrollFeelConfig) {
        if !delta_px.is_finite() {
            return;
        }
        self.dragging = true;
        self.velocity = 0.0;
        let max_s = clean_non_neg(self.max_scroll);
        let next_raw = self.offset - delta_px;
        self.offset = apply_rubber_band(next_raw, max_s, config);
        self.update_pull_state(config);
    }

    /// Releases the active drag, optionally injecting fling velocity (`px/sec`) and arming
    /// pull-to-refresh when pulled past [`ScrollFeelConfig::refresh_threshold`].
    ///
    /// Returns `true` when releasing triggered [`ScrollRefreshState::Refreshing`].
    pub fn release(&mut self, fling_velocity: f32, config: &ScrollFeelConfig) -> bool {
        self.dragging = false;
        let max_v = clean_non_neg(config.max_velocity);
        self.velocity = if fling_velocity.is_finite() {
            fling_velocity.clamp(-max_v, max_v)
        } else {
            0.0
        };
        if self.refresh == ScrollRefreshState::ReadyToRefresh {
            self.refresh = ScrollRefreshState::Refreshing;
            self.velocity = 0.0;
            return true;
        }
        if self.refresh == ScrollRefreshState::Pulling {
            self.refresh = ScrollRefreshState::Idle;
        }
        false
    }

    /// Completes an active refresh cycle, allowing the top edge to spring back cleanly.
    pub fn finish_refresh(&mut self) {
        if self.refresh == ScrollRefreshState::Refreshing {
            self.refresh = ScrollRefreshState::Idle;
        }
    }

    /// Returns the signed overscroll distance relative to `[0.0, max_scroll]`.
    #[must_use]
    pub fn overscroll(&self) -> f32 {
        let max_s = clean_non_neg(self.max_scroll);
        if self.offset < 0.0 {
            self.offset
        } else if self.offset > max_s {
            self.offset - max_s
        } else {
            0.0
        }
    }

    /// Returns the nearest valid snap offset within `[0.0, max_scroll]`.
    #[must_use]
    pub fn nearest_snap_offset(&self, snap_anchors: &[f32], config: &ScrollFeelConfig) -> f32 {
        let max_s = clean_non_neg(self.max_scroll);
        let clamped = self.offset.clamp(0.0, max_s);
        if !snap_anchors.is_empty() {
            let mut best = clamped;
            let mut best_dist = f32::INFINITY;
            for &anchor in snap_anchors {
                if !anchor.is_finite() {
                    continue;
                }
                let candidate = anchor.clamp(0.0, max_s);
                let dist = (candidate - clamped).abs();
                if dist < best_dist {
                    best_dist = dist;
                    best = candidate;
                }
            }
            return best;
        }
        if let Some(interval) = config.snap_interval
            && interval.is_finite()
            && interval > 1e-4
        {
            return ((clamped / interval).round() * interval).clamp(0.0, max_s);
        }
        clamped
    }

    /// Advances inertia, edge bounce-back, and optional snap convergence by `dt` seconds.
    ///
    /// When `reduce_motion` is `true`, clamps immediately to bounds or the nearest snap point
    /// with zero residual velocity.
    pub fn step(
        &mut self,
        dt: f32,
        config: &ScrollFeelConfig,
        snap_anchors: &[f32],
        reduce_motion: bool,
    ) -> ScrollStepOutcome {
        let prev = self.offset;
        let max_s = clean_non_neg(self.max_scroll);
        if !self.offset.is_finite() {
            self.offset = 0.0;
        }
        if !self.velocity.is_finite() {
            self.velocity = 0.0;
        }

        if self.dragging {
            self.update_pull_state(config);
            return ScrollStepOutcome {
                changed: false,
                refresh_triggered: false,
                overscroll: self.overscroll(),
            };
        }

        if reduce_motion {
            let target = if self.refresh == ScrollRefreshState::Refreshing {
                -clean_non_neg(config.refresh_threshold)
            } else {
                self.nearest_snap_offset(snap_anchors, config)
            };
            let changed = (target - prev).abs() > f32::EPSILON || self.velocity != 0.0;
            self.offset = target;
            self.velocity = 0.0;
            return ScrollStepOutcome {
                changed,
                refresh_triggered: false,
                overscroll: self.overscroll(),
            };
        }

        if !dt.is_finite() || dt <= 0.0 {
            return ScrollStepOutcome {
                changed: false,
                refresh_triggered: false,
                overscroll: self.overscroll(),
            };
        }
        let step_dt = dt.min(MAX_SCROLL_DT);
        let friction = clean_non_neg(config.friction);
        let min_v = clean_non_neg(config.min_velocity);
        let return_rate = clean_non_neg(config.bounce_return_rate).max(1.0);

        if self.refresh == ScrollRefreshState::Refreshing {
            let hold = -clean_non_neg(config.refresh_threshold);
            self.offset += (hold - self.offset) * (1.0 - (-return_rate * step_dt).exp());
            self.velocity = 0.0;
        } else if self.overscroll().abs() > 1e-4 {
            let target = self.offset.clamp(0.0, max_s);
            self.offset += (target - self.offset) * (1.0 - (-return_rate * step_dt).exp());
            self.velocity = 0.0;
            if (target - self.offset).abs() <= 0.05 {
                self.offset = target;
            }
        } else if self.velocity.abs() > 0.0 {
            self.offset += self.velocity * step_dt;
            self.velocity *= (-friction * step_dt).exp();
            if self.offset < 0.0 || self.offset > max_s {
                self.offset = apply_rubber_band(self.offset, max_s, config);
                self.velocity *= 0.25;
            }
            if self.velocity.abs() < min_v {
                self.velocity = 0.0;
            }
        } else if !snap_anchors.is_empty() || config.snap_interval.is_some() {
            let target = self.nearest_snap_offset(snap_anchors, config);
            let delta = target - self.offset;
            if delta.abs() <= 0.05 {
                self.offset = target;
            } else {
                self.offset += delta * (1.0 - (-return_rate * step_dt).exp());
            }
        }

        ScrollStepOutcome {
            changed: (self.offset - prev).abs() > f32::EPSILON,
            refresh_triggered: false,
            overscroll: self.overscroll(),
        }
    }

    fn update_pull_state(&mut self, config: &ScrollFeelConfig) {
        if self.refresh == ScrollRefreshState::Refreshing {
            return;
        }
        let threshold = clean_non_neg(config.refresh_threshold);
        if threshold <= 0.0 || self.offset >= 0.0 {
            self.refresh = ScrollRefreshState::Idle;
        } else if -self.offset >= threshold {
            self.refresh = ScrollRefreshState::ReadyToRefresh;
        } else {
            self.refresh = ScrollRefreshState::Pulling;
        }
    }
}

fn clean_non_neg(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn apply_rubber_band(raw_offset: f32, max_scroll: f32, config: &ScrollFeelConfig) -> f32 {
    let max_over = clean_non_neg(config.max_overscroll);
    let factor = if config.rubber_band_factor.is_finite() {
        config.rubber_band_factor.clamp(0.01, 1.0)
    } else {
        0.45
    };
    if raw_offset < 0.0 {
        let excess = -raw_offset;
        let damped = if max_over <= 0.0 {
            0.0
        } else {
            max_over * (1.0 - (-excess * factor / max_over).exp())
        };
        -damped
    } else if raw_offset > max_scroll {
        let excess = raw_offset - max_scroll;
        let damped = if max_over <= 0.0 {
            0.0
        } else {
            max_over * (1.0 - (-excess * factor / max_over).exp())
        };
        max_scroll + damped
    } else {
        raw_offset
    }
}
