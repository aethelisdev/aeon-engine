// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI layer stack (`UiLayerStack`: `Game`..`Toast`, outside-click dismissal, input blocking)
//! and per-player focus routing (`LocalPlayerId`, `UiFocusManager`, modal focus traps, and
//! nearest-neighbor `FallbackFocus`).

pub mod focus;
pub mod layer_stack;
#[cfg(test)]
mod tests;

pub(crate) use focus::is_candidate_valid;
pub use focus::{
    LocalPlayerId, UiFocusChangeReason, UiFocusManager, UiPlayerFocusState, is_descendant_or_self,
    is_node_focusable,
};
pub use layer_stack::{UiLayerEntry, UiLayerKind, UiLayerStack};
