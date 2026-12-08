// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dimension-agnostic runtime evaluation output contract consumed by 2D and 3D pose evaluators.

use crate::asset::{LayerBlendMode, RootMotionMode, TransitionBlendMode};
use crate::ids::{
    BlendProfileId, ClipSlotId, CurveId, EventId, LayerId, MaskId, SlotId, StateId, WarpTargetId,
};
use serde::{Deserialize, Serialize};

/// Request emitted when an active transition uses inertialization instead of dual-pose crossfade.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InertializationRequest {
    /// Target decay duration in seconds.
    pub duration: f32,
    /// Optional per-bone timing profile index.
    pub blend_profile_id: Option<BlendProfileId>,
}

/// Per-layer evaluation metadata supplied to 2D/3D pose blenders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LayerEvalState {
    /// Compiled layer slot index.
    pub layer_id: LayerId,
    /// Active blending weight in `[0.0, 1.0]`.
    pub weight: f32,
    /// Optional compiled joint weight mask index.
    pub mask_id: Option<MaskId>,
    /// Override vs. Local/Mesh additive blending rule.
    pub blend_mode: LayerBlendMode,
    /// Active transition blending mode (`Crossfade` or `Inertialization`).
    pub transition_blend_mode: TransitionBlendMode,
    /// Active transition blend duration in seconds (`0.0` when idle).
    pub transition_duration: f32,
    /// Optional per-bone transition timing profile.
    pub blend_profile_id: Option<BlendProfileId>,
    /// Populated on the frame an inertialized transition triggers.
    pub inertialization_request: Option<InertializationRequest>,
}

/// Single evaluated clip sample emitted for 2D or 3D pose/frame sampling.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClipSample {
    /// Logical clip slot index resolved via the controller or override table.
    pub clip_slot: ClipSlotId,
    /// Owning layer index.
    pub layer_id: LayerId,
    /// Normalized playback time in `[0.0, 1.0]`.
    pub normalized_time: f32,
    /// Blending weight of this sample within its layer or montage slot.
    pub weight: f32,
    /// Optional montage slot injection target.
    pub slot_id: Option<SlotId>,
    /// Root motion extraction vs. pose baking policy.
    pub root_motion_mode: RootMotionMode,
    /// Whether left/right mirroring is active for this sample.
    pub mirror: bool,
}

/// Custom float curve output sampled from active clips or montages.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurveSample {
    /// Compiled custom float curve channel index.
    pub curve_id: CurveId,
    /// Weighted evaluated scalar value.
    pub value: f32,
}

/// Active motion warping window informing the 3D `MotionWarpSolver`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ActiveWarpWindow {
    /// Compiled warp target identifier.
    pub target_id: WarpTargetId,
    /// Normalized window start timestamp.
    pub start_norm: f32,
    /// Normalized window end timestamp.
    pub end_norm: f32,
    /// Current normalized clip playback timestamp.
    pub cur_norm: f32,
    /// Whether root translation should warp toward the target.
    pub warp_translation: bool,
    /// Whether root rotation should warp toward the target orientation.
    pub warp_rotation: bool,
}

/// Execution phase of a dispatched animation event or event window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventPhase {
    /// Single-frame point event.
    Point,
    /// Windowed event entered on this frame.
    WindowStart,
    /// Windowed event active across this frame.
    WindowTick,
    /// Windowed event exited naturally or closed automatically by transition interruption.
    WindowEnd,
}

/// String-free animation event dispatch emitted in chronological order.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EventDispatch {
    /// Compiled event identifier.
    pub event_id: EventId,
    /// Point or window lifecycle phase.
    pub phase: EventPhase,
    /// Numeric float payload carried from the event definition.
    pub float_val: f32,
    /// Numeric integer payload carried from the event definition.
    pub int_val: i32,
}

/// Lifecycle phase of a state transition notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatePhase {
    /// Entered this state on the current evaluation step.
    Enter,
    /// Exited this state (including forced exit on interruption or hot-reload removal).
    Exit,
}

/// Notification emitted whenever a layer enters or exits a state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StateTransitionDispatch {
    /// Owning layer index.
    pub layer_id: LayerId,
    /// Compiled state index.
    pub state_id: StateId,
    /// Enter or Exit phase.
    pub phase: StatePhase,
}

/// Reusable, zero-allocation output container filled by [`CompiledAnimatorController`] evaluation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimatorEvalOutput {
    /// Active layer evaluation metadata in stack order.
    pub layers: Vec<LayerEvalState>,
    /// Clip samples to be evaluated by the 2D or 3D pose evaluator.
    pub samples: Vec<ClipSample>,
    /// Custom float curve values sampled on this frame.
    pub curves: Vec<CurveSample>,
    /// Active motion warping windows for 3D root motion adjustment.
    pub warp_windows: Vec<ActiveWarpWindow>,
    /// Chronological animation events and window lifecycle notifications.
    pub events: Vec<EventDispatch>,
    /// State entry and exit notifications emitted on this frame.
    pub transitions: Vec<StateTransitionDispatch>,
}

impl AnimatorEvalOutput {
    /// Clears all output buffers while retaining allocated heap capacity across frames.
    pub fn clear(&mut self) {
        self.layers.clear();
        self.samples.clear();
        self.curves.clear();
        self.warp_windows.clear();
        self.events.clear();
        self.transitions.clear();
    }
}