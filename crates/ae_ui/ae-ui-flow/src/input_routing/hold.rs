// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Progressive `HoldToConfirm` interaction timer with configurable hold duration, smooth release
//! decay, target change cancellation, and `ReduceMotion` instant confirmation (`U3.2a`).

use crate::layers::LocalPlayerId;
use ae_ecs::Entity;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Authoring parameters for a progressive `HoldToConfirm` action.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HoldToConfirmConfig {
    /// Required sustained hold duration in seconds before emitting [`HoldToConfirmPhase::Completed`].
    pub duration_sec: f32,
    /// Release decay rate (`1.0` = drains `0..1` over 1 second when released early; `0.0` = instant reset).
    pub decay_per_sec: f32,
    /// Cancels accumulated charge immediately if focused/hovered target entity changes mid-hold.
    pub cancel_on_target_change: bool,
}

impl Default for HoldToConfirmConfig {
    fn default() -> Self {
        Self {
            duration_sec: 0.75,
            decay_per_sec: 2.0,
            cancel_on_target_change: true,
        }
    }
}

/// Frame-by-frame status emitted by [`HoldToConfirmTracker::step`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum HoldToConfirmPhase {
    /// Not actively charging (`progress == 0.0`).
    #[default]
    Idle,
    /// User is holding (or decaying smoothly after release) with normalized `progress` in `(0.0..1.0)`.
    Charging {
        /// Normalized fill progress `[0.0..1.0]`.
        progress: f32,
    },
    /// Hold reached `duration_sec` on this step (fires once per press cycle).
    Completed,
    /// Hold was aborted mid-way because target changed or button released back down to zero.
    Canceled,
}

#[derive(Debug, Clone, Copy, Default)]
struct PlayerHoldState {
    progress: f32,
    target: Option<Entity>,
    completed_this_press: bool,
}

/// Per-player deterministic `HoldToConfirm` progress tracker driving hold-ring animations and
/// destructive-action confirmation prompts.
#[derive(Debug, Clone, Default)]
pub struct HoldToConfirmTracker {
    players: BTreeMap<LocalPlayerId, PlayerHoldState>,
}

impl HoldToConfirmTracker {
    /// Creates an empty [`HoldToConfirmTracker`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets hold progress for any player whose tracked target entity is no longer alive in `world`.
    pub fn prune_despawned_entities(&mut self, world: &ae_ecs::World) -> usize {
        let mut pruned = 0usize;
        for state in self.players.values_mut() {
            if let Some(target) = state.target
                && !world.contains(target)
            {
                *state = PlayerHoldState::default();
                pruned += 1;
            }
        }
        pruned
    }

    /// Returns normalized `[0.0..1.0]` hold progress currently stored for `player`.
    #[must_use]
    pub fn progress(&self, player: LocalPlayerId) -> f32 {
        self.players
            .get(&player)
            .map_or(0.0, |s| s.progress.clamp(0.0, 1.0))
    }

    /// Resets `player`'s hold charge back to `0.0` cleanly.
    pub fn reset(&mut self, player: LocalPlayerId) {
        self.players.remove(&player);
    }

    /// Advances `player`'s hold-to-confirm timer by `dt_sec`.
    ///
    /// Guards cleanly against `NaN`, infinite, or negative `dt_sec` and `duration_sec`. When
    /// `config.duration_sec <= 0.0`, holding triggers [`HoldToConfirmPhase::Completed`]
    /// immediately on press.
    pub fn step(
        &mut self,
        player: LocalPlayerId,
        target: Option<Entity>,
        is_held: bool,
        dt_sec: f32,
        config: &HoldToConfirmConfig,
    ) -> HoldToConfirmPhase {
        let dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        let duration = if config.duration_sec.is_finite() && config.duration_sec > 0.0 {
            config.duration_sec
        } else {
            0.0
        };
        let decay = if config.decay_per_sec.is_finite() && config.decay_per_sec > 0.0 {
            config.decay_per_sec
        } else {
            0.0
        };

        let state = self.players.entry(player).or_default();

        if config.cancel_on_target_change
            && state.progress > 0.0
            && state.target.is_some()
            && state.target != target
        {
            state.progress = 0.0;
            state.target = target;
            state.completed_this_press = false;
            return HoldToConfirmPhase::Canceled;
        }

        if is_held {
            state.target = target;
            if state.completed_this_press {
                return HoldToConfirmPhase::Charging { progress: 1.0 };
            }
            if duration <= 0.0 {
                state.progress = 1.0;
                state.completed_this_press = true;
                return HoldToConfirmPhase::Completed;
            }
            state.progress = (state.progress + dt / duration).min(1.0);
            if state.progress >= 1.0 - 1e-6 {
                state.progress = 1.0;
                state.completed_this_press = true;
                return HoldToConfirmPhase::Completed;
            }
            return HoldToConfirmPhase::Charging {
                progress: state.progress,
            };
        }

        // Released: clear edge latch and unwind progress smoothly (or reset immediately if decay == 0.0).
        let was_charging = state.progress > 0.0 && !state.completed_this_press;
        state.completed_this_press = false;
        if state.progress <= 0.0 {
            state.target = None;
            return HoldToConfirmPhase::Idle;
        }

        if decay <= 0.0 {
            state.progress = 0.0;
            state.target = None;
            return if was_charging {
                HoldToConfirmPhase::Canceled
            } else {
                HoldToConfirmPhase::Idle
            };
        }

        state.progress = (state.progress - decay * dt).max(0.0);
        if state.progress <= 0.0 {
            state.target = None;
            if was_charging {
                HoldToConfirmPhase::Canceled
            } else {
                HoldToConfirmPhase::Idle
            }
        } else {
            HoldToConfirmPhase::Charging {
                progress: state.progress,
            }
        }
    }
}
