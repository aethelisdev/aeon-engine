// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless UI Drag-and-Drop protocol (`DragStart`/`Over`/`Leave`/`Drop`/`Cancel`), drop target
//! filtering (`UiDropAcceptance`), ghost tracking, and [`UiFeedbackEvent`](ae_ui_core::traits::UiFeedbackEvent)
//! emission (`U3.2b`).

pub mod machine;
#[cfg(test)]
mod tests;

pub use machine::{
    UiDragCancelReason, UiDragDropController, UiDragEvent, UiDragPayload, UiDragPayloadKind,
    UiDragSession, UiDropAcceptance,
};
