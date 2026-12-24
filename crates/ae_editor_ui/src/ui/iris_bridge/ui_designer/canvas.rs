// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Virtual Canvas (`ui_designer::canvas`)
//!
//! Coordinates virtual canvas rendering (`view`), rulers and smart snap guides (`guides`),
//! 8-point resize/rotation/pivot handles (`handles`), and non-destructive preview overlays (`previews`).

pub mod guides;
pub mod handles;
mod previews;
pub mod view;

pub use guides::{
    draw_alt_measure_arrows, draw_canvas_rulers, draw_overdraw_heatmap_overlay,
    draw_smart_snap_guides,
};
pub use handles::{
    UI_DESIGNER_TAG_GROUP_MOVE_HANDLE, UI_DESIGNER_TAG_PIVOT_HANDLE, UI_DESIGNER_TAG_ROTATE_HANDLE,
    make_resize_handle_tag,
};
pub use view::build_designer_canvas;
pub(super) use view::serialize_ui_diff_pair;
