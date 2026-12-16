// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! No-code declarative `Trigger -> Action` UI interaction graph (`.aeuiaction`) and cycle-guarded
//! runtime executor sharing `UiBindingEngine`'s equality guard and `MAX_PROPAGATION_PASSES = 4`
//! breaker.

pub mod asset;
pub mod runtime;

#[cfg(test)]
mod tests;

pub use asset::{
    UiActionGraphAsset, UiActionGraphError, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiNoCodeAction, UiVisibilityActionMode,
};
pub use runtime::{
    UiActionEvent, UiActionExecutionContext, UiActionExecutionReport, UiActionGraphExecutor,
    UiAnimPlayCommand,
};
