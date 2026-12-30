// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side Edit-mode `LineRenderer` always-on-top overlay assembly (selection outline,
//! `CatmullRom` control cage, edit handles, dashed red `Simplify` preview, `ContinuousAppend`
//! snap crosshair, and screen-space marquee box rectangle).
//!
//! Reuses `EditorGizmos` scratch buffers for zero heap allocations on warm frames and uploads
//! into `EditorGizmos::line_overlay` (`depth_format: None`, post-tonemap `editor_overlays` pass)
//! so handles and outlines never clip behind scene geometry or z-fight with the line ribbon.

use ae_editor::line_tools::{
    compute_simplify_removed_indices, unproject_screen_to_world, world_points_into,
};
use ae_gizmos::{
    LineEditMode, LineOverlayParams, build_line_append_preview, build_line_edit_overlay,
    build_line_selection_outline, build_marquee_box_overlay,
};
use ae_line::spline::catmull_rom_subdivide;
use ae_plugin_api::{LineRenderer, LineSubdivision};
use ae_transform::glam::Vec3;

use crate::session::EditorSession;

const SELECTION_OUTLINE_COLOR: [f32; 3] = [0.20, 0.85, 1.00];
const DEFAULT_3D_HANDLE_HALF_SIZE: f32 = 0.08;

impl EditorSession {
    /// Reads the primary selected entity's local pose fallback for Edit-mode preview overlays.
    pub(crate) fn primary_selected_pose(&self) -> ([f32; 3], [f32; 4]) {
        self.editor
            .primary_selected()
            .and_then(|ent| {
                let pos = self
                    .core
                    .world
                    .inspect::<ae_plugin_api::Position, _>(ent, |p| [p.x, p.y, p.z])
                    .ok()?;
                let rot = self
                    .core
                    .world
                    .inspect::<ae_plugin_api::Rotation, _>(ent, |r| [r.x, r.y, r.z, r.w])
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                Some((pos, rot))
            })
            .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]))
    }

    /// Populates and uploads the post-tonemap always-on-top `LineRenderer` editing overlay.
    pub(crate) fn populate_line_edit_overlay(&mut self, is_edit_mode: bool) {
        self.gizmos.line_overlay_scratch.clear();
        let vp_matrix = self.render.camera.build_view_projection_matrix();
        let prev_entity = self.gizmos.line_edit.active_entity_bits;
        let prev_mode = self.gizmos.line_edit.mode;
        let prev_preview = self.gizmos.line_edit.simplify_preview_tolerance.is_some();
        if !is_edit_mode {
            self.gizmos.line_edit.sync_entity(None);
            self.editor.line_edit_active = false;
            if prev_entity.is_some() || prev_mode != LineEditMode::Off || prev_preview {
                self.ui.sync_line_edit_state(
                    LineEditMode::Off,
                    self.gizmos.line_edit.snap_to_grid,
                    self.gizmos.line_edit.snap_to_surface,
                    false,
                );
            }
            self.gizmos.line_overlay.upload_lines_only(
                &self.render.render_state.device,
                &self.render.render_state.queue,
                vp_matrix,
                &[],
            );
            return;
        }

        let primary = self.editor.primary_selected();
        let primary_line_bits = primary
            .filter(|&e| self.core.world.has::<LineRenderer>(e))
            .map(|e| e.to_bits().get());
        self.gizmos.line_edit.sync_entity(primary_line_bits);
        let cur_preview = self.gizmos.line_edit.simplify_preview_tolerance.is_some();
        self.editor.line_edit_active = self.gizmos.line_edit.mode != LineEditMode::Off;
        if prev_entity != self.gizmos.line_edit.active_entity_bits
            || prev_mode != self.gizmos.line_edit.mode
            || prev_preview != cur_preview
        {
            self.ui.sync_line_edit_state(
                self.gizmos.line_edit.mode,
                self.gizmos.line_edit.snap_to_grid,
                self.gizmos.line_edit.snap_to_surface,
                cur_preview,
            );
        }

        let is_2d = self.render.is_2d();
        let vp_rect = self.render.render_state.last_viewport_rect;
        let scale = self
            .window
            .detached_viewport_scale
            .unwrap_or_else(|| self.ui.scale_factor())
            .max(0.1);
        let vp_w_px = ((vp_rect.max_x - vp_rect.min_x) * scale).max(1.0);
        let vp_h_px = ((vp_rect.max_y - vp_rect.min_y) * scale).max(1.0);
        let base_handle_size = if is_2d {
            ae_editor::interactions::ortho_handle_half_size(&self.render.camera, vp_h_px)
        } else {
            DEFAULT_3D_HANDLE_HALF_SIZE
        };

        for &ent in &self.editor.selected_entities {
            let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
                continue;
            };
            if !line.enabled || line.points.is_empty() {
                continue;
            }
            world_points_into(
                &self.core.world,
                ent,
                &line,
                &mut self.gizmos.line_world_pts_scratch,
            );
            let is_primary_active =
                primary == Some(ent) && self.gizmos.line_edit.mode != LineEditMode::Off;
            let show_cage = matches!(
                line.subdivision,
                LineSubdivision::CatmullRom { .. } | LineSubdivision::Adaptive { .. }
            ) && self.gizmos.line_world_pts_scratch.len() >= 3;

            let (has_subdivided_spine, outline_closed) = match line.subdivision {
                LineSubdivision::CatmullRom {
                    subdivisions_per_segment,
                    alpha,
                } if self.gizmos.line_world_pts_scratch.len() >= 2 => {
                    self.gizmos.line_raw_glam_scratch.clear();
                    self.gizmos.line_raw_glam_scratch.extend(
                        self.gizmos
                            .line_world_pts_scratch
                            .iter()
                            .copied()
                            .map(Vec3::from_array),
                    );
                    catmull_rom_subdivide(
                        &self.gizmos.line_raw_glam_scratch,
                        subdivisions_per_segment,
                        alpha,
                        line.closed_loop,
                        &mut self.gizmos.line_spine_glam_scratch,
                    );
                    self.gizmos.line_spine_arr_scratch.clear();
                    self.gizmos.line_spine_arr_scratch.extend(
                        self.gizmos
                            .line_spine_glam_scratch
                            .iter()
                            .map(|v| v.to_array()),
                    );
                    // `catmull_rom_subdivide` already appends the duplicated closing vertex.
                    (true, false)
                }
                LineSubdivision::Adaptive {
                    max_angle_deg,
                    max_screen_error_px: _,
                    max_depth,
                } if self.gizmos.line_world_pts_scratch.len() >= 2 => {
                    self.gizmos.line_raw_glam_scratch.clear();
                    self.gizmos.line_raw_glam_scratch.extend(
                        self.gizmos
                            .line_world_pts_scratch
                            .iter()
                            .copied()
                            .map(Vec3::from_array),
                    );
                    let mut stack = Vec::new();
                    let mut src_t = Vec::new();
                    ae_line::adaptive::adaptive_subdivide(
                        &self.gizmos.line_raw_glam_scratch,
                        ae_line::AdaptiveSubdivideConfig {
                            max_angle_deg,
                            max_screen_error_px: 0.0,
                            max_depth,
                        },
                        line.closed_loop,
                        &ae_line::LineViewParams::default(),
                        &mut stack,
                        &mut self.gizmos.line_spine_glam_scratch,
                        &mut src_t,
                    );
                    self.gizmos.line_spine_arr_scratch.clear();
                    self.gizmos.line_spine_arr_scratch.extend(
                        self.gizmos
                            .line_spine_glam_scratch
                            .iter()
                            .map(|v| v.to_array()),
                    );
                    (true, false)
                }
                _ => (false, line.closed_loop),
            };

            let spine_slice: &[[f32; 3]] = if has_subdivided_spine {
                &self.gizmos.line_spine_arr_scratch
            } else {
                &self.gizmos.line_world_pts_scratch
            };
            let cage_opt: Option<&[[f32; 3]]> =
                show_cage.then_some(self.gizmos.line_world_pts_scratch.as_slice());

            if is_primary_active {
                self.gizmos
                    .line_edit
                    .clamp_to_len(self.gizmos.line_world_pts_scratch.len());
                if let Some(tol) = self.gizmos.line_edit.simplify_preview_tolerance {
                    let tol_bits = tol.to_bits();
                    if self.gizmos.line_edit.simplify_cached_revision
                        != Some(line.geometry_revision)
                        || self.gizmos.line_edit.simplify_cached_tolerance_bits != Some(tol_bits)
                    {
                        let removed =
                            compute_simplify_removed_indices(&line.points, line.closed_loop, tol);
                        self.gizmos.line_edit.simplify_cached_revision =
                            Some(line.geometry_revision);
                        self.gizmos
                            .line_edit
                            .set_simplify_preview(Some(tol), removed);
                    }
                }
                let params = LineOverlayParams {
                    spine_points: spine_slice,
                    control_cage: cage_opt,
                    closed_loop: outline_closed,
                    selected_points: &self.gizmos.line_edit.selected_points,
                    hovered_point: self.gizmos.line_edit.hovered_point,
                    simplify_removed: &self.gizmos.line_edit.simplify_removed_indices,
                    handle_size: base_handle_size,
                };
                build_line_edit_overlay(&params, &mut self.gizmos.line_overlay_scratch);

                if self.gizmos.line_edit.mode == LineEditMode::ContinuousAppend
                    && let Some(preview_pt) = self.gizmos.line_edit.hover_preview_world
                {
                    let prev = self.gizmos.line_world_pts_scratch.last().copied();
                    build_line_append_preview(
                        preview_pt,
                        prev,
                        base_handle_size,
                        &mut self.gizmos.line_overlay_scratch,
                    );
                }
            } else {
                build_line_selection_outline(
                    spine_slice,
                    outline_closed,
                    SELECTION_OUTLINE_COLOR,
                    &mut self.gizmos.line_overlay_scratch,
                );
            }
        }

        if let (Some(a), Some(b)) = (
            self.gizmos.line_edit.box_select_start,
            self.gizmos.line_edit.box_select_end,
        ) {
            let ndc_z = 0.5;
            let screen_corners = [[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]];
            if let (Some(c0), Some(c1), Some(c2), Some(c3)) = (
                unproject_screen_to_world(screen_corners[0], ndc_z, &vp_matrix, (vp_w_px, vp_h_px)),
                unproject_screen_to_world(screen_corners[1], ndc_z, &vp_matrix, (vp_w_px, vp_h_px)),
                unproject_screen_to_world(screen_corners[2], ndc_z, &vp_matrix, (vp_w_px, vp_h_px)),
                unproject_screen_to_world(screen_corners[3], ndc_z, &vp_matrix, (vp_w_px, vp_h_px)),
            ) {
                build_marquee_box_overlay([c0, c1, c2, c3], &mut self.gizmos.line_overlay_scratch);
            }
        }

        self.gizmos.line_overlay.upload_lines_only(
            &self.render.render_state.device,
            &self.render.render_state.queue,
            vp_matrix,
            &self.gizmos.line_overlay_scratch,
        );
    }
}
