// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Reusable declarative curve editor widget for animation, particle, trail, and ribbon widths.

pub mod interaction;
pub mod model;
pub mod widget;

pub use interaction::{canvas_to_key, hit_test_key, key_to_canvas};
pub use model::{
    CurveEditorKey, CurveEditorState, CurvePreset, sample_curve, sanitize_and_sort_keys,
};
pub use widget::{CurveEditor, CurveEditorResponse};
