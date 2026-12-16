// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless UI Input Context routing (`UiActionRouter`) and progressive `HoldToConfirm`
//! interaction timers (`HoldToConfirmTracker`) cleanly decoupled from OS windowing (`U3.2a`).

pub mod context;
pub mod hold;
#[cfg(test)]
mod tests;

pub use context::{
    UiActionRouter, UiActionRoutingOutcome, UiInputContextEntry, UiInputContextTier,
    UiLogicalAction,
};
pub use hold::{HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker};
