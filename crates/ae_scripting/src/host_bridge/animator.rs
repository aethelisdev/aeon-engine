// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Animation parameter, playback timing, crossfade, montage, and write-through shadow bridges
//! exposed across main-thread and worker-thread `ScriptHostContext` calls.

pub mod cache;
pub mod commands;
pub mod context;
pub mod shadow;

#[cfg(test)]
mod tests;

pub use cache::{
    AnimatorBlend1DSample, AnimatorDirectChannelSample, AnimatorReadCache,
    AnimatorStateDurationSource, AnimatorStateTimingSnapshot, EntityAnimatorSnapshot,
    LayerAnimatorStateSnapshot,
};
pub use commands::{
    AnimationWindowPhase, AnimatorScriptAction, AnimatorScriptCommand, AnimatorScriptEvent,
    AnimatorStatePhase, AnimatorSymbolAction, QueuedAnimatorCommand, animator_name_hash,
};
pub use shadow::{
    AnimatorWriteShadow, resolve_anim_clip_duration, resolve_anim_effective_duration,
    resolve_anim_float, resolve_anim_is_paused,
};
