// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuiflow` screen navigation graph (`UiFlowAsset`), `Activatable` screen stack,
//! `TransitionInputPolicy` spam locks, and asset `Preload`/`Unload` lifecycle hooks (`U3.1`).

pub mod asset;
pub mod machine;
#[cfg(test)]
mod tests;

pub use asset::{
    TransitionInputPolicy, UiFlowAsset, UiFlowError, UiFlowNavMode, UiFlowRoute,
    UiFlowTransitionSpec, UiScreenDescriptor,
};
pub use machine::{
    MAX_QUEUED_FLOW_TRANSITIONS, UiActivatablePhase, UiFlowOpOutcome, UiScreenFlowController,
    UiScreenLifecycleEvent, UiScreenStackEntry,
};
