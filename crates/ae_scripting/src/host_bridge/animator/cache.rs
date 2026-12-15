// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sorted capacity-retaining `AnimatorReadCache` snapshots populated after Step 2 evaluation.
//!
//! Uses sorted `Vec<(u64, EntityAnimatorSnapshot)>` + `binary_search_by_key` to guarantee
//! deterministic ordering and zero steady-state heap allocations without `BTreeMap` or `HashMap`.

use super::super::sorted_table::{sorted_entry_or_default, sorted_get_ref};
use super::commands::animator_name_hash;

/// Evaluated per-layer state, playback phase, and transition status from the latest animator step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerAnimatorStateSnapshot {
    /// Compiled layer index.
    pub layer_id: u32,
    /// Active (or outgoing during transition) state name (`""` if unknown).
    pub state_name: String,
    /// Active state name hash (`0` if empty).
    pub state_hash: u64,
    /// Incoming transition target state name (`""` when idle).
    pub next_state_name: String,
    /// Incoming transition target state hash (`0` when idle).
    pub next_state_hash: u64,
    /// Normalized transition blend progress `[0.0, 1.0]` (`0.0` when idle).
    pub transition_progress: f32,
    /// Active state normalized playback phase (`[0.0, 1.0)` when looping, `[0.0, 1.0]` one-shot).
    pub normalized_time: f32,
    /// Completed loop wraps in the active state since entry/play.
    pub loop_count: u32,
    /// Continuous normalized phase `(loop_count as f64) + normalized_time as f64`.
    pub total_normalized_time: f64,
    /// `true` while an active crossfade or transition is in flight on this layer.
    pub is_transitioning: bool,
    /// `true` when effective speed on the last evaluated step was near zero (`<= 1e-6`).
    pub is_paused: bool,
    /// `true` once a non-looping state hits its `0.0` or `duration` end boundary in stepping.
    pub is_finished: bool,
}

/// 1D blend tree sample point descriptor stored cleanly on [`AnimatorStateDurationSource`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatorBlend1DSample {
    /// 1D blend axis threshold value.
    pub threshold: f32,
    /// Underlying clip duration in seconds (`>= 0.01`).
    pub duration_secs: f32,
}

/// Direct blend tree channel descriptor storing parameter hash and clip duration.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimatorDirectChannelSample {
    /// Parameter name driving channel weight (`[0.0, 1.0]`).
    pub weight_param: String,
    /// FNV-1a hash of [`Self::weight_param`] for zero-alloc shadow lookup.
    pub weight_param_hash: u64,
    /// Underlying clip duration in seconds.
    pub duration_secs: f32,
}

/// Clip duration model for a compiled state enabling live same-tick BlendTree recalculation under
/// write-through parameter overrides.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimatorStateDurationSource {
    /// Fixed clip or pre-evaluated blend space duration in seconds.
    Fixed(f32),
    /// Sorted 1D blend tree driven by `param_hash` (`param_name` fallback).
    Blend1D {
        /// Parameter name on `EntityAnimatorSnapshot`.
        param_name: String,
        /// Precomputed FNV-1a hash matching `AnimatorWriteShadow`.
        param_hash: u64,
        /// Points sorted ascending by `threshold`.
        points: Vec<AnimatorBlend1DSample>,
    },
    /// Direct blend tree driven by per-channel weight parameters.
    Direct {
        /// Channels weighted dynamically by float parameters.
        channels: Vec<AnimatorDirectChannelSample>,
        /// Fallback duration when total weight is near zero.
        fallback_secs: f32,
    },
}

impl Default for AnimatorStateDurationSource {
    fn default() -> Self {
        Self::Fixed(1.0)
    }
}

/// Layer-keyed state timing metadata used to answer `anim_clip_duration` and same-tick
/// `anim_state_effective_duration` queries without layer collisions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimatorStateTimingSnapshot {
    /// Owning controller layer index.
    pub layer_id: u32,
    /// Canonical FNV-1a state name hash (`stable_guid_from_bytes`).
    pub state_hash: u64,
    /// Base speed multiplier configured on the authored state (`1.0` normal, `< 0.0` reverse).
    pub base_speed: f32,
    /// Optional speed multiplier parameter name (`""` when unbound).
    pub speed_param: String,
    /// Precomputed FNV-1a hash of [`Self::speed_param`] (`0` when unbound).
    pub speed_param_hash: u64,
    /// Clip duration source (fixed clip vs. live BlendTree parameters).
    pub duration_source: AnimatorStateDurationSource,
}

/// Per-entity cached animator parameter, curve, layer status, and state duration snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityAnimatorSnapshot {
    /// Active boolean `(param_name, value)` pairs.
    pub bool_params: Vec<(String, bool)>,
    /// Active integer `(param_name, value)` pairs.
    pub int_params: Vec<(String, i32)>,
    /// Active damped float `(param_name, current_value)` pairs.
    pub float_params: Vec<(String, f32)>,
    /// Last evaluated scalar `(curve_name, value)` channels.
    pub curves: Vec<(String, f32)>,
    /// Active `(layer_id, state_name)` stack entries preserved for `anim_is_in_state`.
    pub active_states: Vec<(u32, String)>,
    /// Global playback speed multiplier from the latest evaluated frame (`1.0` default).
    pub instance_speed: f32,
    /// Per-layer playback state (`normalized_time`, `loop_count`, `is_finished`, transition info).
    pub layers: Vec<LayerAnimatorStateSnapshot>,
    /// Layer-isolated `(layer_id, state_hash)` timing descriptors sorted for $O(\log N)$ lookup.
    pub state_timings: Vec<AnimatorStateTimingSnapshot>,
}

impl Default for EntityAnimatorSnapshot {
    fn default() -> Self {
        Self {
            bool_params: Vec::new(),
            int_params: Vec::new(),
            float_params: Vec::new(),
            curves: Vec::new(),
            active_states: Vec::new(),
            instance_speed: 1.0,
            layers: Vec::new(),
            state_timings: Vec::new(),
        }
    }
}

impl EntityAnimatorSnapshot {
    /// Clears all slices while retaining heap vector capacities for zero-alloc frame refreshes.
    pub fn clear(&mut self) {
        self.bool_params.clear();
        self.int_params.clear();
        self.float_params.clear();
        self.curves.clear();
        self.active_states.clear();
        self.instance_speed = 1.0;
        self.layers.clear();
        self.state_timings.clear();
    }

    /// Looks up cached float parameter value by name (case-sensitive).
    #[must_use]
    pub fn find_float(&self, name: &str) -> Option<f32> {
        self.float_params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
    }

    /// Looks up layer state telemetry by `layer_id`.
    #[must_use]
    pub fn layer(&self, layer_id: u32) -> Option<&LayerAnimatorStateSnapshot> {
        self.layers.iter().find(|l| l.layer_id == layer_id)
    }

    /// Looks up `(layer_id, state_hash)` timing descriptor in $O(\log N)$.
    #[must_use]
    pub fn state_timing(
        &self,
        layer_id: u32,
        state_hash: u64,
    ) -> Option<&AnimatorStateTimingSnapshot> {
        let idx = self
            .state_timings
            .binary_search_by_key(&(layer_id, state_hash), |s| (s.layer_id, s.state_hash))
            .ok()?;
        Some(&self.state_timings[idx])
    }

    /// Resolves state hash by authored name without collision across layers, checking exact
    /// `(layer_id, animator_name_hash(state_name))`.
    #[must_use]
    pub fn state_timing_by_name(
        &self,
        layer_id: u32,
        state_name: &str,
    ) -> Option<&AnimatorStateTimingSnapshot> {
        self.state_timing(layer_id, animator_name_hash(state_name))
    }
}

/// Lock-free `Sync` cache of entity animator snapshots stored in [`crate::ExtensionReadRegistry`].
///
/// Backed by a capacity-retaining sorted `Vec<(u64, EntityAnimatorSnapshot)>` (`binary_search_by_key`).
#[derive(Debug, Clone, Default)]
pub struct AnimatorReadCache {
    by_entity: Vec<(u64, EntityAnimatorSnapshot)>,
}

impl AnimatorReadCache {
    /// Creates an empty [`AnimatorReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all entity snapshots while preserving inner buffer capacities across resets.
    pub fn clear_entries(&mut self) {
        for (_, entry) in &mut self.by_entity {
            entry.clear();
        }
    }

    /// Removes cached entries whose keys are absent from `sorted_active_bits` while preserving
    /// active entity `String` and `Vec` heap allocations across steady frames.
    pub fn retain_sorted_entities(&mut self, sorted_active_bits: &[u64]) {
        self.by_entity
            .retain(|(bits, _)| sorted_active_bits.binary_search(bits).is_ok());
    }

    /// Returns a cleared or newly inserted mutable snapshot buffer for `entity_bits`.
    pub fn entry_mut(&mut self, entity_bits: u64) -> &mut EntityAnimatorSnapshot {
        let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
        entry.clear();
        entry
    }

    /// Returns an existing mutable snapshot buffer for `entity_bits` without clearing `String`
    /// heap allocations so steady-frame updates overwrite parameter slots in-place.
    pub fn entry_reused_mut(&mut self, entity_bits: u64) -> &mut EntityAnimatorSnapshot {
        sorted_entry_or_default(&mut self.by_entity, entity_bits)
    }

    /// Returns the cached [`EntityAnimatorSnapshot`] for `entity_bits` in $O(\log N)$.
    #[must_use]
    pub fn snapshot(&self, entity_bits: u64) -> Option<&EntityAnimatorSnapshot> {
        sorted_get_ref(&self.by_entity, &entity_bits)
    }

    /// Reads boolean parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool> {
        self.snapshot(entity_bits)?
            .bool_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    /// Reads integer parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_int(&self, entity_bits: u64, param_name: &str) -> Option<i32> {
        self.snapshot(entity_bits)?
            .int_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    /// Reads float parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_float(&self, entity_bits: u64, param_name: &str) -> Option<f32> {
        self.snapshot(entity_bits)?.find_float(param_name)
    }

    /// Reads latest evaluated scalar curve `curve_name` on `entity_bits`, if present.
    #[must_use]
    pub fn get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32> {
        self.snapshot(entity_bits)?
            .curves
            .iter()
            .find(|(n, _)| n == curve_name)
            .map(|(_, v)| *v)
    }

    /// Returns `true` when `entity_bits`'s `layer_id` currently rests in `state_name`.
    #[must_use]
    pub fn is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool {
        self.snapshot(entity_bits).is_some_and(|e| {
            e.active_states
                .iter()
                .any(|(lid, name)| *lid == layer_id && name == state_name)
        })
    }

    /// Returns the last-evaluated layer snapshot for `(entity_bits, layer_id)`, if present.
    #[must_use]
    pub fn layer_state(
        &self,
        entity_bits: u64,
        layer_id: u32,
    ) -> Option<&LayerAnimatorStateSnapshot> {
        self.snapshot(entity_bits)?.layer(layer_id)
    }
}
