// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI animation subsystem featuring `EntityGuid`-targeted `.aeuianim` keyframe/bezier timelines,
//! interruptible `UiStateMachine` tweens, `ReduceMotion`-aware `UiSpring` physics, stagger/morph
//! transitions, and per-glyph text effects (`Typewriter`, `Wave`, `Shake`).

pub mod advanced;
pub mod easing;
pub mod spring;
pub mod state_machine;
pub mod text_fx;
pub mod timeline;

pub use advanced::{
    ScrollDrivenAnimTrack, UiMotionPathPose, UiMotionPathSampler, compose_additive_scalar,
    compose_additive_vec4,
};
pub use easing::{UiEasing, eval_easing};
pub use spring::{UiSpring, UiSpring2D, UiSpringConfig};
pub use state_machine::{
    UiSharedElementMorph, UiStaggerConfig, UiStateMachine, UiStateSnapshot, UiStateTransitionSpec,
    UiTween, UiVisualState,
};
pub use text_fx::{UiPerGlyphEffectKind, UiPerGlyphSample, UiTextAnimator};
pub use timeline::{
    UiAnimClipAsset, UiAnimError, UiAnimEventMarker, UiAnimFiredEvent, UiAnimPlayer,
    UiAnimPropertyTarget, UiAnimStepReport, UiAnimTrack, UiAnimValue, UiKeyframe,
    UiPlaybackWrapMode, apply_tracks_to_world,
};
