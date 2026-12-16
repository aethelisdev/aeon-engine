// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-touch pointer tracking keyed by `pointer_id` with deterministic `Pinch`, `Swipe`,
//! `LongPress`, and `Tap` gesture recognition (`U3.2a`).

pub mod recognizer;
#[cfg(test)]
mod tests;

pub use recognizer::{
    ActiveTouchSlot, MultiTouchGestureRecognizer, UiGestureConfig, UiGestureEvent, UiTouchPhase,
    UiTouchPointerSample,
};
