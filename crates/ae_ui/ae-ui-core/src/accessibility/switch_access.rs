// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Switch-Access scanning controller allowing single-button or timed cyclic navigation across
//! focusable UI targets without requiring continuous pointer or multi-axis stick input.

use serde::{Deserialize, Serialize};

/// Progression policy driving [`UiSwitchScanner`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiSwitchScanMode {
    /// Automatically advances highlight every `interval_sec` seconds (`> 0.0`).
    AutoTimer {
        /// Dwell duration in seconds before moving to the next focusable target.
        interval_sec: f32,
    },
    /// Advances strictly on explicit [`UiSwitchScanner::step_next`] / [`UiSwitchScanner::step_prev`] inputs.
    ManualStep,
}

impl Default for UiSwitchScanMode {
    fn default() -> Self {
        Self::AutoTimer { interval_sec: 1.2 }
    }
}

/// Deterministic Switch-Access target scanner over ordered entity/control IDs.
#[derive(Debug, Clone, Default)]
pub struct UiSwitchScanner {
    targets: Vec<u64>,
    current_index: usize,
    elapsed_sec: f32,
    /// Active scan progression mode.
    pub mode: UiSwitchScanMode,
}

impl UiSwitchScanner {
    /// Creates a new scanner with the given progression `mode`.
    #[must_use]
    pub const fn new(mode: UiSwitchScanMode) -> Self {
        Self {
            targets: Vec::new(),
            current_index: 0,
            elapsed_sec: 0.0,
            mode,
        }
    }

    /// Replaces the ordered list of scannable target IDs, preserving the currently highlighted
    /// target ID when still present or resetting to index `0`.
    pub fn set_targets(&mut self, targets: Vec<u64>) {
        let prev_id = self.current_target();
        self.targets = targets;
        if self.targets.is_empty() {
            self.current_index = 0;
            self.elapsed_sec = 0.0;
            return;
        }
        if let Some(id) = prev_id
            && let Some(pos) = self.targets.iter().position(|&t| t == id)
        {
            self.current_index = pos;
        } else {
            self.current_index = 0;
            self.elapsed_sec = 0.0;
        }
    }

    /// Returns the currently highlighted target ID, or `None` when the target list is empty.
    #[must_use]
    pub fn current_target(&self) -> Option<u64> {
        self.targets.get(self.current_index).copied()
    }

    /// Advances auto-scan timer by `dt` seconds.
    ///
    /// Returns the newly highlighted target ID whenever dwell expiration moves the cursor.
    /// Safely ignores non-finite or non-positive `dt`.
    pub fn advance_time(&mut self, dt: f32) -> Option<u64> {
        if self.targets.is_empty() || !dt.is_finite() || dt <= 0.0 {
            return None;
        }
        let UiSwitchScanMode::AutoTimer { interval_sec } = self.mode else {
            return None;
        };
        if !interval_sec.is_finite() || interval_sec <= 1e-4 {
            return None;
        }
        self.elapsed_sec += dt;
        let mut stepped = false;
        while self.elapsed_sec >= interval_sec {
            self.elapsed_sec -= interval_sec;
            self.current_index = (self.current_index + 1) % self.targets.len();
            stepped = true;
        }
        if stepped { self.current_target() } else { None }
    }

    /// Moves focus highlight forward by one target (wrapping around to index `0`).
    pub fn step_next(&mut self) -> Option<u64> {
        if self.targets.is_empty() {
            return None;
        }
        self.elapsed_sec = 0.0;
        self.current_index = (self.current_index + 1) % self.targets.len();
        self.current_target()
    }

    /// Moves focus highlight backward by one target (wrapping around to the last target).
    pub fn step_prev(&mut self) -> Option<u64> {
        if self.targets.is_empty() {
            return None;
        }
        self.elapsed_sec = 0.0;
        self.current_index = if self.current_index == 0 {
            self.targets.len() - 1
        } else {
            self.current_index - 1
        };
        self.current_target()
    }

    /// Activates the currently highlighted target ID and resets the dwell timer.
    pub fn activate_current(&mut self) -> Option<u64> {
        self.elapsed_sec = 0.0;
        self.current_target()
    }

    /// Returns total count of scannable targets.
    #[must_use]
    pub fn target_count(&self) -> usize {
        self.targets.len()
    }
}
