// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Directional Gamepad/Keyboard focus navigation (`Explicit`/`Automatic`), `UiVirtualList`
//! boundary scroll & slot handoff, shoulder/tab cycling, and analog virtual cursor (`U3.2a`).

pub mod solver;
#[cfg(test)]
mod tests;
pub mod types;

pub use solver::{
    UiVirtualListNavHost, UiVirtualListNavOutcome, step_directional_navigation,
    step_shoulder_tab_cycle, step_tab_group_cycle, step_virtual_list_navigation,
};
pub use types::{
    UiNavDirection, UiNavLinks, UiNavMode, UiNavStepOutcome, UiShoulderDirection, UiVirtualCursor,
};
