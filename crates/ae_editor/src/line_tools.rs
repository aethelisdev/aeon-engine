// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor authoring tools for `LineRenderer`: ray-segment entity/point picking, screen-space
//! box selection, 3D Ramer-Douglas-Peucker simplify preview & Undo commits, grid/surface snap,
//! continuous append, and multi-point translation/deletion.

pub mod editing;
pub mod picking;
pub mod simplify;

#[cfg(test)]
mod tests;

pub use editing::{
    append_point_with_undo, commit_drag_points_with_undo, delete_selected_points_with_undo,
    move_selected_points_with_undo, raycast_surface_point, snap_point_grid,
};
pub use picking::{
    pick_line_entity, pick_line_point, project_point_to_screen, ray_segment_distance,
    resolve_fresh_world_matrix, select_points_in_screen_box, unproject_screen_to_world,
    world_points_for_line, world_points_into,
};
pub use simplify::{apply_simplify_with_undo, compute_simplify_removed_indices};
