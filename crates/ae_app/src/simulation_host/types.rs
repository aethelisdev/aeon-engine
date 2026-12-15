// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Execution timing splits, Play-frame configuration descriptors, and pause transition enums for
//! [`super::SimulationHost`].

use std::path::Path;

/// CPU timing split captured across [`super::SimulationHost::step_fixed_physics`] so physics
/// solver telemetry stays strictly isolated from `FixedUpdate` script execution.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FixedStepTimings {
    /// Elapsed milliseconds spent in unconstrained integration, KCC movement, and Rapier stepping.
    pub physics_ms: f32,
    /// Elapsed milliseconds spent in state fixed updates, physics callback queuing, and `FixedUpdate` scripts.
    pub fixed_script_ms: f32,
}

/// Configuration parameters passed to [`super::SimulationHost::step_play_frame`].
pub struct PlayFrameParams<'a> {
    /// Mouse look sensitivity applied to follow camera movement.
    pub mouse_sensitivity: f32,
    /// Directory storing `.aesave` runtime save slots.
    pub save_games_dir: &'a Path,
    /// Spatial cell size used when capturing savegame cell deltas.
    pub cell_size: f32,
    /// Elapsed gameplay time in seconds written into savegame metadata.
    pub play_time_secs: u64,
    /// Maximum streaming cells instantiated per frame.
    pub streaming_budget_per_frame: usize,
    /// Whether attached script runtimes should tick during this frame.
    pub tick_scripts: bool,
}

/// Pause-state transition observed during a Play frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseTransition {
    /// Pause state did not change this frame.
    Unchanged {
        /// Current pause state.
        is_paused: bool,
    },
    /// Game entered pause state this frame (cursor should release).
    EnteredPause,
    /// Game resumed from pause state this frame (cursor grab may re-engage in 3D).
    ExitedPause,
}

impl PauseTransition {
    /// Returns `true` when gameplay is currently paused.
    #[inline]
    #[must_use]
    pub const fn is_paused(self) -> bool {
        match self {
            Self::Unchanged { is_paused } => is_paused,
            Self::EnteredPause => true,
            Self::ExitedPause => false,
        }
    }
}
