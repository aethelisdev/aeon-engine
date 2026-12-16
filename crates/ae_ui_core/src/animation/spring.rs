// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sub-stepped second-order harmonic spring physics ([`UiSpring`], [`UiSpring2D`]) with
//! strict `ReduceMotion` instant-snap compliance and `NaN` resilience.

use serde::{Deserialize, Serialize};

const MAX_SPRING_DT: f32 = 0.25;
const SPRING_SUBSTEP: f32 = 1.0 / 120.0;

/// Physical parameters governing [`UiSpring`] oscillation and damping behavior.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSpringConfig {
    /// Hooke spring stiffness coefficient (`> 0.0`).
    pub stiffness: f32,
    /// Viscous damping resistance (`>= 0.0`).
    pub damping: f32,
    /// Inertial mass (`> 0.0`).
    pub mass: f32,
    /// Position & velocity convergence threshold below which the spring snaps to rest.
    pub rest_epsilon: f32,
}

impl Default for UiSpringConfig {
    fn default() -> Self {
        Self::snappy()
    }
}

impl UiSpringConfig {
    /// Snappy hover/focus feedback preset.
    #[must_use]
    pub const fn snappy() -> Self {
        Self {
            stiffness: 320.0,
            damping: 26.0,
            mass: 1.0,
            rest_epsilon: 1e-4,
        }
    }

    /// Soft panel reveal / scroll transition preset.
    #[must_use]
    pub const fn gentle() -> Self {
        Self {
            stiffness: 140.0,
            damping: 20.0,
            mass: 1.0,
            rest_epsilon: 1e-4,
        }
    }

    /// Playful slightly underdamped bounce preset.
    #[must_use]
    pub const fn bouncy() -> Self {
        Self {
            stiffness: 240.0,
            damping: 12.0,
            mass: 1.0,
            rest_epsilon: 1e-4,
        }
    }
}

/// Deterministic scalar second-order spring oscillator with `ReduceMotion` accessibility snap.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSpring {
    /// Current animated scalar position.
    pub value: f32,
    /// Current instantaneous velocity (`units / sec`).
    pub velocity: f32,
    /// Desired resting target scalar.
    pub target: f32,
    /// Physical stiffness, damping, mass, and rest epsilon constants.
    pub config: UiSpringConfig,
}

impl UiSpring {
    /// Creates a spring resting initially at `initial_value`.
    #[must_use]
    pub fn new(initial_value: f32, config: UiSpringConfig) -> Self {
        let clean = if initial_value.is_finite() {
            initial_value
        } else {
            0.0
        };
        Self {
            value: clean,
            velocity: 0.0,
            target: clean,
            config,
        }
    }

    /// Assigns a new finite target position (non-finite inputs are ignored cleanly).
    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Forces immediate settlement at `value` with zero residual velocity.
    pub fn snap_to(&mut self, value: f32) {
        if value.is_finite() {
            self.value = value;
            self.target = value;
            self.velocity = 0.0;
        }
    }

    /// Returns `true` when both position error and velocity sit within `rest_epsilon`.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        let eps = if self.config.rest_epsilon.is_finite() && self.config.rest_epsilon > 0.0 {
            self.config.rest_epsilon
        } else {
            1e-4
        };
        (self.target - self.value).abs() <= eps && self.velocity.abs() <= eps
    }

    /// Advances the spring by `dt` seconds.
    ///
    /// When `reduce_motion` is `true`, snaps immediately to [`Self::target`] with zero velocity
    /// regardless of `dt` or remaining oscillation energy. Returns `true` if `value` changed.
    pub fn step(&mut self, dt: f32, reduce_motion: bool) -> bool {
        self.sanitize_state();
        if reduce_motion {
            let changed = (self.value - self.target).abs() > 0.0 || self.velocity != 0.0;
            self.value = self.target;
            self.velocity = 0.0;
            return changed;
        }
        if !dt.is_finite() || dt <= 0.0 || self.is_settled() {
            return false;
        }

        let stiffness = if self.config.stiffness.is_finite() && self.config.stiffness > 0.0 {
            self.config.stiffness
        } else {
            320.0
        };
        let damping = if self.config.damping.is_finite() && self.config.damping >= 0.0 {
            self.config.damping
        } else {
            26.0
        };
        let mass = if self.config.mass.is_finite() && self.config.mass > 1e-4 {
            self.config.mass
        } else {
            1.0
        };

        let mut remaining = dt.min(MAX_SPRING_DT);
        let prev_val = self.value;
        while remaining > 1e-6 {
            let h = remaining.min(SPRING_SUBSTEP);
            let displacement = self.value - self.target;
            let accel = (-stiffness * displacement - damping * self.velocity) / mass;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        (self.value - prev_val).abs() > f32::EPSILON
    }

    fn sanitize_state(&mut self) {
        if !self.target.is_finite() {
            self.target = 0.0;
        }
        if !self.value.is_finite() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        if !self.velocity.is_finite() {
            self.velocity = 0.0;
        }
    }
}

/// Coupled 2D spring animating `[x, y]` vectors (translation, scale, anchor offset).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSpring2D {
    /// Horizontal component spring.
    pub x: UiSpring,
    /// Vertical component spring.
    pub y: UiSpring,
}

impl UiSpring2D {
    /// Creates a 2D spring resting initially at `[x, y]`.
    #[must_use]
    pub fn new(initial: [f32; 2], config: UiSpringConfig) -> Self {
        Self {
            x: UiSpring::new(initial[0], config),
            y: UiSpring::new(initial[1], config),
        }
    }

    /// Sets both X and Y spring targets.
    pub fn set_target(&mut self, target: [f32; 2]) {
        self.x.set_target(target[0]);
        self.y.set_target(target[1]);
    }

    /// Steps both components, snapping instantly when `reduce_motion` is enabled.
    pub fn step(&mut self, dt: f32, reduce_motion: bool) -> bool {
        let cx = self.x.step(dt, reduce_motion);
        let cy = self.y.step(dt, reduce_motion);
        cx || cy
    }

    /// Returns current `[x, y]` position.
    #[must_use]
    pub const fn value(&self) -> [f32; 2] {
        [self.x.value, self.y.value]
    }
}
