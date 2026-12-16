// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive runtime UI subsystem state (`UiRuntimeState`) and scripting host bridge
//! (`UiScriptBridge`) connecting ECS/ViewModel/ScreenFlow/Theme/Localization state cleanly
//! to Rhai and WebAssembly scripts via [`ae_scripting::UiReadCache`] and
//! [`ae_scripting::UiScriptCommand`].

#[cfg(all(feature = "scripting", feature = "ui"))]
pub mod apply;
#[cfg(all(feature = "scripting", feature = "ui"))]
pub mod bridge;
#[cfg(feature = "ui")]
pub mod runtime;

#[cfg(all(
    test,
    feature = "scripting",
    feature = "ui",
    feature = "script-wasmi",
    feature = "script-rhai"
))]
mod parity_tests;

#[cfg(all(feature = "scripting", feature = "ui"))]
pub use apply::{apply_ui_commands, populate_ui_read_cache};
#[cfg(all(feature = "scripting", feature = "ui"))]
pub use bridge::UiScriptBridge;
#[cfg(feature = "ui")]
pub use runtime::UiRuntimeState;
