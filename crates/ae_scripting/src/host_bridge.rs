// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe engine read/command bridge exposed to all scripting backends without raw ECS pointers.

pub mod animator;
pub mod commands;
pub mod read_queries;
pub mod write_context;

pub use animator::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, AnimatorSymbolAction, EntityAnimatorSnapshot,
    QueuedAnimatorCommand,
};
pub use commands::{PlayerLookupCache, ScriptCommand, ScriptPropertyLookup, ScriptReadView};
pub use write_context::{ScriptDirectOutput, ScriptHostContext, ScriptHostOutput};
