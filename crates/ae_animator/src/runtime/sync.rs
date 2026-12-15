// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Foot-phase synchronization group tracking (`SyncGroupId`) for zero-foot-sliding blends.

use crate::ids::SyncGroupId;
use serde::{Deserialize, Serialize};

/// Tracked leader phase and dominance weight for a single synchronization group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncGroupState {
    /// Current normalized cycle phase in `[0.0, 1.0)`.
    pub leader_phase: f32,
    /// Normalized phase delta accumulated during the active step.
    pub leader_delta_norm: f32,
    /// Dominance weight of the sample currently driving this group.
    pub leader_weight: f32,
    /// Whether any member updated this group during the current evaluation step.
    pub touched_this_step: bool,
}

/// Manages phase-locked synchronization groups across layers, blend trees, and state transitions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncGroupTracker {
    /// Dense array indexed by [`SyncGroupId`].
    pub groups: Vec<SyncGroupState>,
}

impl SyncGroupTracker {
    /// Marks all groups untouched at the start of an evaluation step while retaining phases.
    pub fn begin_step(&mut self) {
        for g in &mut self.groups {
            g.touched_this_step = false;
            g.leader_weight = 0.0;
        }
    }

    /// Ensures the tracker has capacity for `id`.
    fn ensure_slot(&mut self, id: SyncGroupId) -> Option<usize> {
        let idx = id.index()?;
        if idx >= self.groups.len() {
            self.groups.resize(idx + 1, SyncGroupState::default());
        }
        Some(idx)
    }

    /// Returns the leader's current normalized phase for phase-matched entry transitions.
    #[must_use]
    pub fn current_phase(&self, id: Option<SyncGroupId>) -> Option<f32> {
        let idx = id?.index()?;
        self.groups.get(idx).map(|g| g.leader_phase)
    }

    /// Records a candidate leader's phase when its weight dominates the sync group.
    pub fn submit_leader(&mut self, id: SyncGroupId, phase: f32, delta_norm: f32, weight: f32) {
        let Some(idx) = self.ensure_slot(id) else {
            return;
        };
        let slot = &mut self.groups[idx];
        let safe_phase = if phase.is_finite() {
            phase.rem_euclid(1.0)
        } else {
            0.0
        };
        if !slot.touched_this_step || weight > slot.leader_weight {
            slot.leader_phase = safe_phase;
            slot.leader_delta_norm = if delta_norm.is_finite() {
                delta_norm.max(0.0)
            } else {
                0.0
            };
            slot.leader_weight = weight;
            slot.touched_this_step = true;
        }
    }
}
