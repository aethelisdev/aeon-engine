// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compiled, zero-string runtime representation of an animator controller and override table.

use crate::asset::{
    BlendCurve, ConditionMode, InterruptionSource, LayerBlendMode, RootMotionMode,
    TransitionBlendMode,
};
use crate::blend_space::CompiledBlendSpace2D;
use crate::curves::{CompiledFloatCurve, CompiledWarpWindow};
use crate::ids::{
    AnimationCodecId, BlendProfileId, ClipSlotId, CurveId, EventId, LayerId, MaskId, ParamId,
    PoseGraphId, SlotId, StableClipId, StableCurveId, StableEventId, StableLayerId,
    StableMachineId, StableNodeId, StableParamId, StateId, StateMachineId, SyncGroupId,
    WarpTargetId,
};
use serde::{Deserialize, Serialize};

/// Compiled parameter entry containing zero strings and dense runtime indexing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CompiledParamDefault {
    /// Boolean flag.
    Bool(bool),
    /// Signed 32-bit integer.
    Int(i32),
    /// Floating-point scalar with smoothing time (`damp_time >= 0.0`).
    Float {
        /// Initial value.
        default: f32,
        /// Exponential damping duration in seconds.
        damp_time: f32,
    },
    /// One-shot trigger flag.
    Trigger,
}

/// Compiled parameter descriptor linking persistent GUID to dense runtime [`ParamId`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledParameter {
    /// Persistent asset GUID preserved across hot-reloads.
    pub guid: StableParamId,
    /// Runtime type, default, and damping configuration.
    pub default_value: CompiledParamDefault,
}

/// Compiled 1D blend tree sample entry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledBlendPoint1D {
    /// Logical clip slot index.
    pub clip_slot: ClipSlotId,
    /// 1D axis threshold.
    pub threshold: f32,
    /// Playback speed multiplier.
    pub speed: f32,
}

/// Compiled direct blend tree channel entry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledDirectBlendEntry {
    /// Logical clip slot index.
    pub clip_slot: ClipSlotId,
    /// Float parameter index supplying weight directly.
    pub weight_param: ParamId,
}

/// Compiled motion node inside a [`CompiledState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CompiledStateMotion {
    /// Missing or invalid clip fallback rendering Bind/Reference Pose cleanly.
    MissingFallback,
    /// Single clip slot.
    Clip(ClipSlotId),
    /// Sorted 1D blend tree.
    BlendTree1D {
        /// Driving float parameter.
        param: ParamId,
        /// Optional phase-locking sync group.
        sync_group: Option<SyncGroupId>,
        /// Points sorted ascending by `threshold`.
        points: Vec<CompiledBlendPoint1D>,
    },
    /// Pre-triangulated 2D blend space.
    BlendTree2D(CompiledBlendSpace2D),
    /// Direct multi-clip blend tree.
    BlendTreeDirect {
        /// Channels driven directly by float parameters.
        entries: Vec<CompiledDirectBlendEntry>,
    },
    /// Nested child state machine index.
    SubStateMachine(StateMachineId),
    /// Reserved forward-compatible pose-node graph index.
    PoseGraph(PoseGraphId),
}

/// Compiled point event attached to a state.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledAnimEvent {
    /// Dense event index.
    pub event_id: EventId,
    /// Normalized clip timestamp in `[0.0, 1.0]`.
    pub normalized_time: f32,
    /// Numeric float payload.
    pub float_val: f32,
    /// Numeric integer payload.
    pub int_val: i32,
}

/// Compiled time-windowed event attached to a state.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledAnimEventWindow {
    /// Dense event index.
    pub event_id: EventId,
    /// Normalized start timestamp in `[0.0, 1.0]`.
    pub start_norm: f32,
    /// Normalized end timestamp in `[start_norm, 1.0]`.
    pub end_norm: f32,
    /// Numeric float payload.
    pub float_val: f32,
    /// Numeric integer payload.
    pub int_val: i32,
}

/// Compiled state node containing zero strings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledState {
    /// Persistent GUID for hot-reload reconciliation.
    pub guid: StableNodeId,
    /// Stable 64-bit FNV-1a hash of the authored state name for zero-alloc lookup.
    pub name_hash: u64,
    /// Motion source evaluated when active.
    pub motion: CompiledStateMotion,
    /// Base speed multiplier.
    pub speed: f32,
    /// Optional dynamic speed multiplier parameter.
    pub speed_param: Option<ParamId>,
    /// Optional parameter driving normalized time directly.
    pub motion_time_param: Option<ParamId>,
    /// Static normalized cycle offset in `[0.0, 1.0)`.
    pub cycle_offset: f32,
    /// Optional parameter supplying cycle offset.
    pub cycle_offset_param: Option<ParamId>,
    /// Static pose mirroring toggle.
    pub mirror: bool,
    /// Optional bool parameter driving mirroring.
    pub mirror_param: Option<ParamId>,
    /// Whether playback loops at `1.0`.
    pub looping: bool,
    /// Optional phase-locking sync group.
    pub sync_group: Option<SyncGroupId>,
    /// Root motion axis extraction policy.
    pub root_motion_mode: RootMotionMode,
    /// Optional motion warping target identifier.
    pub warp_target: Option<WarpTargetId>,
    /// Point events sorted ascending by `normalized_time`.
    pub events: Vec<CompiledAnimEvent>,
    /// Event windows sorted ascending by `start_norm`.
    pub event_windows: Vec<CompiledAnimEventWindow>,
    /// Custom float curves evaluated along normalized state time.
    pub curves: Vec<CompiledFloatCurve>,
    /// Motion warping windows evaluated during state playback.
    pub warp_windows: Vec<CompiledWarpWindow>,
}

/// Compiled transition condition predicate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledCondition {
    /// Dense parameter index.
    pub param: ParamId,
    /// Comparison operator.
    pub mode: ConditionMode,
    /// Numeric threshold.
    pub threshold: f32,
}

/// Compiled destination endpoint of a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompiledTransitionTarget {
    /// Transitions into `StateId` within the same state machine.
    State(StateId),
    /// Exits the current sub-state machine back to its parent machine.
    Exit,
}

/// Compiled state transition edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledTransition {
    /// Destination target.
    pub target: CompiledTransitionTarget,
    /// Whether exit time gating applies.
    pub has_exit_time: bool,
    /// Normalized exit threshold.
    pub exit_time: f32,
    /// Blend duration in seconds.
    pub duration: f32,
    /// Allows `AnyState` self-reentry only when explicitly enabled.
    pub can_transition_to_self: bool,
    /// Evaluation priority (higher first).
    pub priority: i32,
    /// Disabled by debug `mute` toggle.
    pub mute: bool,
    /// Marked by debug `solo` toggle.
    pub solo: bool,
    /// Interruption policy.
    pub interruption_source: InterruptionSource,
    /// Ordered interruption flag.
    pub ordered_interruption: bool,
    /// Crossfade vs. Inertialization algorithm.
    pub blend_mode: TransitionBlendMode,
    /// Easing curve.
    pub blend_curve: BlendCurve,
    /// Optional per-bone blend profile index.
    pub blend_profile_id: Option<BlendProfileId>,
    /// Logical-AND condition list.
    pub conditions: Vec<CompiledCondition>,
    /// `true` when any condition failed compilation; prevents misfires.
    pub has_broken_condition: bool,
}

/// Compiled hierarchical state machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledStateMachine {
    /// Persistent machine GUID.
    pub guid: StableMachineId,
    /// Default entry state index.
    pub entry_state: Option<StateId>,
    /// Compiled states owned by this machine.
    pub states: Vec<CompiledState>,
    /// Sorted name-hash-to-state-ID lookup table (`stable_guid_from_bytes`).
    pub state_name_hashes: Vec<(u64, StateId)>,
    /// Outgoing transitions indexed per `StateId` (`per_state_transitions[state_id]`).
    pub per_state_transitions: Vec<Vec<CompiledTransition>>,
    /// Transitions evaluated from `AnyState`.
    pub any_state_transitions: Vec<CompiledTransition>,
}

impl CompiledStateMachine {
    /// Resolves a state [`StateId`] by its precomputed 64-bit name hash in $O(\log N)$.
    #[must_use]
    pub fn find_state_by_hash(&self, name_hash: u64) -> Option<StateId> {
        lookup_by_raw_hash(&self.state_name_hashes, name_hash)
    }

    /// Resolves a state [`StateId`] by authored state name without heap allocations.
    #[must_use]
    pub fn find_state_by_name(&self, name: &str) -> Option<StateId> {
        lookup_by_name_hash(&self.state_name_hashes, name)
    }
}

/// Compiled evaluation layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledLayer {
    /// Persistent layer GUID.
    pub guid: StableLayerId,
    /// Layer slot index.
    pub layer_id: LayerId,
    /// Root state machine index.
    pub root_machine: StateMachineId,
    /// Default blending weight.
    pub default_weight: f32,
    /// Override vs. Local/Mesh additive rule.
    pub blend_mode: LayerBlendMode,
    /// Optional compiled bone mask index.
    pub mask_id: Option<MaskId>,
    /// Optional montage slot index injected at this layer.
    pub montage_slot: Option<SlotId>,
    /// Optional layer-wide sync group.
    pub sync_group: Option<SyncGroupId>,
}

/// Variant clip-binding table decoupled from controller topology (`ClipOverrideTable`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CompiledClipOverrideTable {
    /// Base controller GUID this override table was compiled against.
    pub base_controller_guid: u64,
    /// Dense array indexed by [`ClipSlotId`] yielding target clip asset GUIDs.
    pub slot_to_asset_guid: Vec<u64>,
    /// Clip durations in seconds indexed by [`ClipSlotId`] (`>= 0.01`).
    pub slot_durations: Vec<f32>,
}

/// Compiled runtime animator controller free of strings in all evaluation paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledAnimatorController {
    /// Asset schema version validated at compile time.
    pub format_version: u32,
    /// Codec tag propagated from asset header.
    pub codec_id: AnimationCodecId,
    /// Persistent controller GUID.
    pub guid: u64,
    /// Dense parameter descriptors.
    pub parameters: Vec<CompiledParameter>,
    /// Default clip asset GUIDs indexed by [`ClipSlotId`].
    pub default_clip_assets: Vec<u64>,
    /// Default clip durations in seconds indexed by [`ClipSlotId`].
    pub default_clip_durations: Vec<f32>,
    /// Persistent 64-bit pose graph asset GUIDs indexed by [`PoseGraphId`].
    pub pose_graph_guids: Vec<u64>,
    /// Flat state machine pool (root machines + sub-state machines).
    pub state_machines: Vec<CompiledStateMachine>,
    /// Ordered layer stack.
    pub layers: Vec<CompiledLayer>,
    /// Sorted GUID-to-index tables for deterministic $O(\log N)$ hot-reload reconciliation.
    pub param_guid_map: Vec<(StableParamId, ParamId)>,
    /// Sorted clip slot GUID-to-index lookup table.
    pub clip_guid_map: Vec<(StableClipId, ClipSlotId)>,
    /// Sorted event GUID-to-index lookup table.
    pub event_guid_map: Vec<(StableEventId, EventId)>,
    /// Sorted curve GUID-to-index lookup table.
    pub curve_guid_map: Vec<(StableCurveId, CurveId)>,
    /// Sorted name-hash-to-parameter-ID lookup table (`stable_guid_from_bytes`).
    pub param_name_hashes: Vec<(u64, ParamId)>,
    /// Sorted name-hash-to-slot-ID lookup table.
    pub slot_name_hashes: Vec<(u64, SlotId)>,
    /// Sorted name-hash-to-event-ID lookup table.
    pub event_name_hashes: Vec<(u64, EventId)>,
    /// Sorted name-hash-to-curve-ID lookup table.
    pub curve_name_hashes: Vec<(u64, CurveId)>,
    /// Sorted name-hash-to-warp-target-ID lookup table.
    pub warp_name_hashes: Vec<(u64, WarpTargetId)>,
    /// Sorted name-hash-to-sync-group-ID lookup table.
    pub sync_group_name_hashes: Vec<(u64, SyncGroupId)>,
}

impl CompiledAnimatorController {
    /// Resolves a parameter's dense [`ParamId`] by its persistent GUID in $O(\log N)$.
    #[must_use]
    pub fn find_param_by_guid(&self, guid: StableParamId) -> Option<ParamId> {
        let idx = self
            .param_guid_map
            .binary_search_by_key(&guid, |(g, _)| *g)
            .ok()?;
        Some(self.param_guid_map[idx].1)
    }

    /// Resolves a parameter's dense [`ParamId`] by name hash without heap allocation.
    #[must_use]
    pub fn find_param_by_name(&self, name: &str) -> Option<ParamId> {
        lookup_by_name_hash(&self.param_name_hashes, name)
    }

    /// Resolves a montage [`SlotId`] by slot name hash without heap allocation.
    #[must_use]
    pub fn find_slot_by_name(&self, name: &str) -> Option<SlotId> {
        lookup_by_name_hash(&self.slot_name_hashes, name)
    }

    /// Resolves an [`EventId`] by name hash without heap allocation.
    #[must_use]
    pub fn find_event_by_name(&self, name: &str) -> Option<EventId> {
        lookup_by_name_hash(&self.event_name_hashes, name)
    }

    /// Resolves a [`CurveId`] by name hash without heap allocation.
    #[must_use]
    pub fn find_curve_by_name(&self, name: &str) -> Option<CurveId> {
        lookup_by_name_hash(&self.curve_name_hashes, name)
    }

    /// Resolves a [`WarpTargetId`] by name hash without heap allocation.
    #[must_use]
    pub fn find_warp_target_by_name(&self, name: &str) -> Option<WarpTargetId> {
        lookup_by_name_hash(&self.warp_name_hashes, name)
    }

    /// Resolves a [`SyncGroupId`] by name hash without heap allocation.
    #[must_use]
    pub fn find_sync_group_by_name(&self, name: &str) -> Option<SyncGroupId> {
        lookup_by_name_hash(&self.sync_group_name_hashes, name)
    }

    /// Resolves a layer vector index matching `layer_id` in layer stack order.
    #[must_use]
    pub fn find_layer_index_by_id(&self, layer_id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.layer_id.0 == layer_id)
    }

    /// Resolves the persistent 64-bit pose graph asset GUID bound to [`PoseGraphId`].
    #[must_use]
    pub fn find_pose_graph_guid(&self, id: PoseGraphId) -> Option<u64> {
        id.index()
            .and_then(|idx| self.pose_graph_guids.get(idx).copied())
    }

    /// Builds a default [`CompiledClipOverrideTable`] pointing to the controller's default clips.
    #[must_use]
    pub fn default_clip_table(&self) -> CompiledClipOverrideTable {
        CompiledClipOverrideTable {
            base_controller_guid: self.guid,
            slot_to_asset_guid: self.default_clip_assets.clone(),
            slot_durations: self.default_clip_durations.clone(),
        }
    }
}

fn lookup_by_raw_hash<T: Copy>(table: &[(u64, T)], hash: u64) -> Option<T> {
    let idx = table.binary_search_by_key(&hash, |(h, _)| *h).ok()?;
    Some(table[idx].1)
}

fn lookup_by_name_hash<T: Copy>(table: &[(u64, T)], name: &str) -> Option<T> {
    lookup_by_raw_hash(table, crate::ids::stable_guid_from_bytes(name.as_bytes()))
}
