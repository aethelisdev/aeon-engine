// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dimension-agnostic compiled state machine, blend space, montage, and runtime controller.

pub mod asset;
pub mod blend_space;
pub mod compiled;
pub mod compiler;
pub mod curves;
pub mod diagnostics;
pub mod events;
pub mod ids;
pub mod montage;
pub mod output;
pub mod runtime;

#[cfg(test)]
mod runtime_tests;
#[cfg(test)]
mod stepper_tests;
#[cfg(test)]
mod tests;

pub use asset::{
    AdditiveSpace, AnimEventDef, AnimEventWindowDef, AnimatorControllerAsset,
    AnimatorOverrideAsset, BlendCurve, BlendPoint1DAsset, BlendPoint2DAsset, ClipOverrideEntry,
    ClipSlotAsset, ConditionMode, DirectBlendEntryAsset, InterruptionSource, LayerAsset,
    LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode, StateAsset,
    StateMachineAsset, StateMotionAsset, TransitionAsset, TransitionBlendMode,
    TransitionConditionAsset, TransitionDestination, TransitionOrigin,
};
pub use blend_space::{CompiledBlendPoint2D, CompiledBlendSpace2D, triangulate_blend_space_2d};
pub use compiled::{
    CompiledAnimEvent, CompiledAnimEventWindow, CompiledAnimatorController, CompiledBlendPoint1D,
    CompiledClipOverrideTable, CompiledCondition, CompiledDirectBlendEntry, CompiledLayer,
    CompiledParamDefault, CompiledParameter, CompiledState, CompiledStateMachine,
    CompiledStateMotion, CompiledTransition, CompiledTransitionTarget,
};
pub use compiler::{compile_controller, compile_override};
pub use curves::{
    CompiledFloatCurve, CompiledWarpWindow, FloatCurveAsset, FloatCurveKey, TangentMode,
    WarpWindowAsset, evaluate_blend_curve,
};
pub use diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation, DiagnosticSeverity};
pub use events::{
    EventSweepSpec, accumulate_curves, close_open_windows, emit_active_warps,
    sweep_events_and_windows,
};
pub use ids::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, BlendProfileId, ClipSlotId, CurveId, EventId,
    LayerId, MaskId, MontageId, ParamId, PoseGraphId, SectionId, SlotGroupId, SlotId, StableClipId,
    StableCurveId, StableEventId, StableLayerId, StableMachineId, StableMontageId, StableNodeId,
    StableParamId, StateId, StateMachineId, SyncGroupId, WarpTargetId, stable_guid_from_bytes,
};
pub use montage::{
    ActiveMontageState, CompiledMontage, CompiledMontageSection, MontageAsset, MontagePlayRequest,
    MontagePlayer, MontageSectionAsset, SlotOverlapPolicy,
};
pub use output::{
    ActiveWarpWindow, AnimatorEvalOutput, ClipSample, CurveSample, EventDispatch, EventPhase,
    InertializationRequest, LayerEvalState, PoseGraphSample, StatePhase, StateTransitionDispatch,
};
pub use runtime::{
    ActiveMachineFrame, ActiveTransition, AnimatorInstance, AnimatorSnapshot, LayerRuntime,
    ParameterBank, RuntimeParamValue, SyncGroupState, SyncGroupTracker, capture_snapshot,
    compute_state_clip_duration, compute_state_effective_speed, reconcile_hot_reload,
    restore_snapshot,
};
