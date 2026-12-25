// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Iris Winit Adapter (`irisui-winit`)
//!
//! Bridges native platform windowing ([`winit`]) with the Iris UI retained-mode
//! framework ([`irisui_core`]).
//!
//! Provides hardware-independent event translation, HighDPI scaling, cursor icon mapping,
//! keyboard modifier tracking, and stateful window event handling.
//!
//! Adheres strictly to a zero-unsafe policy (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod adapter;
pub mod cursor;
pub mod dispatch;
pub mod events;
pub mod frameless;
pub mod modifiers;
pub mod secondary;
pub mod state;
pub mod text_input;

#[cfg(test)]
mod tests;

pub use adapter::{
    winit_ime_to_iris, winit_key_to_iris, winit_mouse_button_to_iris, winit_to_ui_event,
};
pub use cursor::{widget_cursor_to_winit, winit_to_widget_cursor};
pub use dispatch::{dispatch_winit_event, poll_timers};
pub use events::{
    DEFAULT_SCROLL_LINE_STEP, MIN_SAFE_SCALE_FACTOR, normalize_scroll_delta,
    normalize_scroll_delta_with_line_step,
};
pub use frameless::{
    DEFAULT_BORDER_THICKNESS, DEFAULT_CORNER_SIZE, DEFAULT_DOUBLE_CLICK_DISTANCE_THRESHOLD,
    DEFAULT_DOUBLE_CLICK_TIME_THRESHOLD, FramelessWindowHost, ResizeDirection, WindowDragHost,
    WindowDragOutcome, WindowInterface, WindowOpError, evaluate_resize_direction, is_double_click,
    point_distance,
};
pub use glam::Vec2;
pub use winit::window::CursorIcon;

pub use modifiers::ModifiersState;
pub use secondary::{
    SecondaryWindowCommand, SecondaryWindowEventOutcome, SecondaryWindowId, SecondaryWindowSpec,
    WindowChromeMode, dispatch_secondary_window_event,
};
pub use state::WinitState;
pub use text_input::{
    TextInputActionResult, handle_focused_text_input, handle_key_stroke, handle_text_input_event,
};
