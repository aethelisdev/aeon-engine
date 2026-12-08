// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dimension-agnostic compiled state machine, blend space, and animation event controller.

pub mod asset;
pub mod blend_space;
pub mod compiled;
pub mod compiler;
pub mod diagnostics;
pub mod ids;
pub mod output;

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
pub use diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation, DiagnosticSeverity};
pub use ids::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, BlendProfileId, ClipSlotId, CurveId, EventId,
    LayerId, MaskId, ParamId, PoseGraphId, SlotId, StableClipId, StableCurveId, StableEventId,
    StableLayerId, StableMachineId, StableNodeId, StableParamId, StateId, StateMachineId,
    SyncGroupId, WarpTargetId, stable_guid_from_bytes,
};
pub use output::{
    ActiveWarpWindow, AnimatorEvalOutput, ClipSample, CurveSample, EventDispatch, EventPhase,
    InertializationRequest, LayerEvalState, StatePhase, StateTransitionDispatch,
};