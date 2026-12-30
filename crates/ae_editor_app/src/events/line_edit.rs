// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Viewport pointer and keyboard routing for `LineRenderer` authoring modes
//! (`SelectPoints`, `ContinuousAppend`, `Shift`-toggle, box select, grid/surface snap, `Esc`,
//! and `Delete`/`Backspace`).

use ae_core::modules::EngineMode;
use ae_editor::interactions::{create_ray, map_window_to_viewport};
use ae_editor::line_tools::{
    append_point_with_undo, delete_selected_points_with_undo, pick_line_point,
    raycast_surface_point, select_points_in_screen_box, snap_point_grid, world_points_for_line,
};
use ae_editor::picking::Ray;
use ae_gizmos::LineEditMode;
use ae_input::{ElementState, KeyCode};
use ae_plugin_api::LineRenderer;
use winit::event::MouseButton;

use crate::session::EditorSession;

const POINT_PICK_RADIUS: f32 = 0.25;

fn intersect_axis_plane(ray: &Ray, axis: usize, plane_coord: f32) -> Option<[f32; 3]> {
    let dir = match axis {
        0 => ray.direction.x,
        1 => ray.direction.y,
        _ => ray.direction.z,
    };
    let orig = match axis {
        0 => ray.origin.x,
        1 => ray.origin.y,
        _ => ray.origin.z,
    };
    if !dir.is_finite() || dir.abs() <= 1e-6 {
        return None;
    }
    let t = (plane_coord - orig) / dir;
    if !t.is_finite() || t < 0.0 || t > ray.max_dist {
        return None;
    }
    let p = ray.origin + ray.direction * t;
    Some([p.x, p.y, p.z])
}

struct LineViewportRay {
    ray: Ray,
    local_px: (f32, f32),
    viewport_size: (f32, f32),
}

impl EditorSession {
    fn line_edit_viewport_ray(&self) -> Option<LineViewportRay> {
        let (mx, my) = self.core.input.cursor_pos();
        let window_size = (
            self.render.render_state.size.width,
            self.render.render_state.size.height,
        );
        let scale_factor = self
            .window
            .detached_viewport_scale
            .unwrap_or_else(|| self.ui.scale_factor());
        let (lx, ly, vp_size) = map_window_to_viewport(
            mx,
            my,
            window_size,
            self.render.render_state.last_viewport_rect,
            scale_factor,
        );
        let ray = create_ray(&self.render.camera, vp_size, lx, ly)?;
        Some(LineViewportRay {
            ray,
            local_px: (lx, ly),
            viewport_size: (vp_size.0 as f32, vp_size.1 as f32),
        })
    }

    /// Routes pointer clicks to active `LineRenderer` editing tools, returning `true` when
    /// consumed so standard entity selection does not steal focus or deselect the line.
    pub(crate) fn handle_line_edit_mouse_click(
        &mut self,
        button: MouseButton,
        state: ElementState,
    ) -> bool {
        if self.window.mode != EngineMode::Edit || self.gizmos.line_edit.mode == LineEditMode::Off {
            return false;
        }
        let (mx, my) = self.core.input.cursor_pos();
        let is_detached = self.window.detached_viewport_scale.is_some();
        let scale_factor = self
            .window
            .detached_viewport_scale
            .unwrap_or_else(|| self.ui.scale_factor())
            .max(0.1);
        if state == ElementState::Pressed
            && !is_detached
            && self
                .ui
                .wants_pointer_at([mx as f32 / scale_factor, my as f32 / scale_factor])
        {
            return false;
        }

        let Some(ent) = self.editor.primary_selected() else {
            return false;
        };
        let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
            return false;
        };

        if button == MouseButton::Right && state == ElementState::Pressed {
            return self.gizmos.line_edit.cancel_or_exit_mode();
        }
        if button != MouseButton::Left {
            return false;
        }

        let Some(LineViewportRay {
            ray,
            local_px,
            viewport_size: vp_size,
        }) = self.line_edit_viewport_ray()
        else {
            return false;
        };
        let world_pts = world_points_for_line(&self.core.world, ent, &line);

        match self.gizmos.line_edit.mode {
            LineEditMode::Off => false,
            LineEditMode::ContinuousAppend if state == ElementState::Pressed => {
                let is_2d = self.render.is_2d();
                let mut target = if !is_2d && self.gizmos.line_edit.snap_to_surface {
                    raycast_surface_point(&self.core.world, &ray, Some(ent))
                } else {
                    None
                };
                if target.is_none() {
                    let (axis, coord) = if is_2d {
                        (2, world_pts.last().map_or(0.0, |p| p[2]))
                    } else {
                        (1, world_pts.last().map_or(0.0, |p| p[1]))
                    };
                    target = intersect_axis_plane(&ray, axis, coord);
                }
                if let Some(mut pt) = target {
                    if self.gizmos.line_edit.snap_to_grid || self.editor.snapping.current_enabled {
                        pt = snap_point_grid(pt, self.editor.snapping.grid_size);
                    }
                    let _ = append_point_with_undo(&mut self.core.world, &mut self.editor, ent, pt);
                }
                true
            }
            LineEditMode::SelectPoints if state == ElementState::Pressed => {
                if let Some(idx) = pick_line_point(&world_pts, &ray, POINT_PICK_RADIUS) {
                    if self.core.input.is_shift_pressed() {
                        self.gizmos.line_edit.toggle_point(idx);
                    } else {
                        self.gizmos.line_edit.select_single(idx);
                    }
                } else {
                    self.gizmos.line_edit.box_select_start = Some([local_px.0, local_px.1]);
                    self.gizmos.line_edit.box_select_end = Some([local_px.0, local_px.1]);
                }
                true
            }
            LineEditMode::SelectPoints if state == ElementState::Released => {
                if let (Some(start), Some(end)) = (
                    self.gizmos.line_edit.box_select_start,
                    self.gizmos.line_edit.box_select_end,
                ) {
                    let vp = self.render.camera.build_view_projection_matrix();
                    let indices = select_points_in_screen_box(&world_pts, start, end, &vp, vp_size);
                    let additive = self.core.input.is_shift_pressed();
                    self.gizmos
                        .line_edit
                        .apply_box_selection(&indices, additive);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Updates hovered control point and active marquee box corner during viewport pointer moves.
    pub(crate) fn handle_line_edit_cursor_moved(&mut self) {
        if self.window.mode != EngineMode::Edit
            || self.gizmos.line_edit.mode != LineEditMode::SelectPoints
        {
            return;
        }
        let Some(LineViewportRay { ray, local_px, .. }) = self.line_edit_viewport_ray() else {
            return;
        };
        if self.gizmos.line_edit.box_select_start.is_some() {
            self.gizmos.line_edit.box_select_end = Some([local_px.0, local_px.1]);
            return;
        }
        let Some(ent) = self.editor.primary_selected() else {
            self.gizmos.line_edit.hovered_point = None;
            return;
        };
        let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
            self.gizmos.line_edit.hovered_point = None;
            return;
        };
        let world_pts = world_points_for_line(&self.core.world, ent, &line);
        self.gizmos.line_edit.hovered_point = pick_line_point(&world_pts, &ray, POINT_PICK_RADIUS);
    }

    /// Handles `Escape` (exit/cancel) and `Delete`/`Backspace` (delete selected control points)
    /// when a `LineRenderer` edit mode is active in `Edit` mode.
    pub(crate) fn handle_line_edit_key(&mut self, key: KeyCode, state: ElementState) -> bool {
        if self.window.mode != EngineMode::Edit
            || state != ElementState::Pressed
            || self.gizmos.line_edit.mode == LineEditMode::Off
        {
            return false;
        }
        match key {
            KeyCode::Escape => self.gizmos.line_edit.cancel_or_exit_mode(),
            KeyCode::Delete | KeyCode::Backspace
                if self.gizmos.line_edit.mode == LineEditMode::SelectPoints
                    && !self.gizmos.line_edit.selected_points.is_empty() =>
            {
                let Some(ent) = self.editor.primary_selected() else {
                    return false;
                };
                let removed = delete_selected_points_with_undo(
                    &mut self.core.world,
                    &mut self.editor,
                    ent,
                    &self.gizmos.line_edit.selected_points,
                );
                if removed > 0 {
                    self.gizmos.line_edit.clear_selection();
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}
