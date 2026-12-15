// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Hierarchical UI Event Dispatcher & Interaction State (`irisui-core::dispatch`)
//!
//! Provides the central [`dispatch_ui_event`] engine and [`DispatchResult`] interaction models.
//!
//! Evaluates incoming [`crate::event::UiEvent`] windowing inputs against the active [`crate::tree::UiTree`] arena,
//! coordinating z-order layer priority ([`crate::node::UiLayer`]), GPU scissor clipping boundaries,
//! pointer capture for uninterrupted drags, keyboard focus routing, and autonomous scrollbar/wheel bubbling.

pub mod engine;
pub mod numeric_undo;
pub mod types;
pub mod undo;

#[cfg(test)]
mod tests;

pub use engine::dispatch_ui_event;
pub use numeric_undo::{NumericUndoEntry, NumericUndoStack, PendingNumericRestore};
pub use types::{
    ActiveTextEditSession, DOUBLE_CLICK_MAX_DELAY_MS, DOUBLE_CLICK_MAX_DISTANCE_SQ, DispatchResult,
    EventState, PopupMenuState, TOOLTIP_DEFAULT_HOVER_DELAY_MS, TooltipState,
};
pub use undo::{
    DEFAULT_MAX_UNDO_DEPTH, TEXT_UNDO_COALESCE_TIMEOUT_MS, TextSnapshot, TextUndoStack,
    UndoActionKind, is_word_boundary,
};
