// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side Edit-mode `LineRenderer` selection outline, `CatmullRom` control cage, handle,
//! and dashed red `Simplify` preview overlay emission into `EditorGizmos::debug_lines_scratch`.
//!
//! Reuses [`ae_line::spline::catmull_rom_subdivide`] for spline spine sampling and
//! [`ae_editor::line_tools::world_points_for_line`] for local/world transforms to avoid
//! duplicating geometry math.

use ae_editor::line_tools::{compute_simplify_removed_indices, world_points_for_line};
use ae_gizmos::{
    LineEditMode, LineOverlayParams, build_line_edit_overlay, build_line_selection_outline,
};
use ae_line::spline::catmull_rom_subdivide;
use ae_plugin_api::{LineRenderer, LineSubdivision};
use ae_transform::glam::Vec3;

use crate::session::EditorSession;

const SELECTION_OUTLINE_COLOR: [f32; 3] = [0.20, 0.85, 1.00];
const DEFAULT_HANDLE_HALF_SIZE: f32 = 0.08;

impl EditorSession {
    /// Appends wireframe selection outlines and active edit-mode overlays for selected
    /// `LineRenderer` entities into `self.gizmos.debug_lines_scratch`.
    pub(crate) fn populate_line_edit_overlay(&mut self, is_edit_mode: bool) {
        if !is_edit_mode {
            self.gizmos.line_edit.sync_entity(None);
            return;
        }
        let primary = self.editor.primary_selected();
        let primary_line_bits = primary
            .filter(|&e| self.core.world.has::<LineRenderer>(e))
            .map(|e| e.to_bits().get());
        self.gizmos.line_edit.sync_entity(primary_line_bits);

        let mut raw_glam: Vec<Vec3> = Vec::new();
        let mut spine_glam: Vec<Vec3> = Vec::new();
        let mut spine_arr: Vec<[f32; 3]> = Vec::new();

        for &ent in &self.editor.selected_entities {
            let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
                continue;
            };
            if !line.enabled || line.points.is_empty() {
                continue;
            }
            let world_pts = world_points_for_line(&self.core.world, ent, &line);
            let is_primary_active =
                primary == Some(ent) && self.gizmos.line_edit.mode != LineEditMode::Off;

            let (spine_slice, cage_opt): (&[[f32; 3]], Option<&[[f32; 3]]>) = match line.subdivision
            {
                LineSubdivision::CatmullRom {
                    subdivisions_per_segment,
                    alpha,
                } if world_pts.len() >= 2 => {
                    raw_glam.clear();
                    raw_glam.extend(world_pts.iter().copied().map(Vec3::from_array));
                    catmull_rom_subdivide(
                        &raw_glam,
                        subdivisions_per_segment,
                        alpha,
                        line.closed_loop,
                        &mut spine_glam,
                    );
                    spine_arr.clear();
                    spine_arr.extend(spine_glam.iter().map(|v| v.to_array()));
                    (&spine_arr, Some(&world_pts))
                }
                _ => (&world_pts, None),
            };

            if is_primary_active {
                self.gizmos.line_edit.clamp_to_len(world_pts.len());
                if let Some(tol) = self.gizmos.line_edit.simplify_preview_tolerance {
                    let removed =
                        compute_simplify_removed_indices(&line.points, line.closed_loop, tol);
                    self.gizmos
                        .line_edit
                        .set_simplify_preview(Some(tol), removed);
                }
                let params = LineOverlayParams {
                    spine_points: spine_slice,
                    control_cage: cage_opt,
                    closed_loop: line.closed_loop,
                    selected_points: &self.gizmos.line_edit.selected_points,
                    hovered_point: self.gizmos.line_edit.hovered_point,
                    simplify_removed: &self.gizmos.line_edit.simplify_removed_indices,
                    handle_size: DEFAULT_HANDLE_HALF_SIZE,
                };
                build_line_edit_overlay(&params, &mut self.gizmos.debug_lines_scratch);
            } else {
                build_line_selection_outline(
                    spine_slice,
                    line.closed_loop,
                    SELECTION_OUTLINE_COLOR,
                    &mut self.gizmos.debug_lines_scratch,
                );
            }
        }
    }
}
