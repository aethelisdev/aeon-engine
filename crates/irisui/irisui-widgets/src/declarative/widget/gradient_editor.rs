// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Reusable declarative color gradient strip editor with clickable stop insertion and dragging.

pub mod interaction;
pub mod model;
pub mod widget;

pub use interaction::{hit_test_stop, stop_t_to_x, x_to_stop_t};
pub use model::{
    GradientEditorState, GradientEditorStop, sample_gradient, sanitize_and_sort_stops,
};
pub use widget::{GradientEditor, GradientEditorResponse};
