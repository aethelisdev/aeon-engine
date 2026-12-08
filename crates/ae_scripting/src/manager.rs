// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Central scripting coordinator uniting runtime backends, deterministic execution order,
//! schema-resilient hot-reload swaps, host timers/signals, and per-file telemetry.

pub mod animator_events;
pub mod coordinator;
pub mod dispatch;
pub mod inspect;
pub mod parallel;
pub mod state;

pub use animator_events::AnimatorScriptEvent;
pub use coordinator::ScriptManager;
pub use inspect::EntityScriptAttachmentSnapshot;
pub use state::{ScriptHostRuntime, ScriptTickInputs};