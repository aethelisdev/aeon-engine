// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Viewport pointer and keyboard routing for `LineRenderer` authoring modes
//! (`SelectPoints`, interactive handle drag, `ContinuousAppend` with ghost preview, `Shift`-toggle,
//! box select, grid/surface snap, `Esc`, and `Delete`/`Backspace`).

use ae_core::modules::EngineMode;
use ae_editor::interactions::{create_ray, map_window_to_viewport};
use ae_editor::line_tools::{
    append_point_with_undo, commit_drag_points_with_undo, delete_selected_points_with_undo,
    pick_line_point, raycast_surface_point, resolve_fresh_world_matrix,
    select_points_in_screen_box, snap_point_grid, world_points_for_line,
};
use ae_editor::picking::Ray;
use ae_editor_ui::ui::PanelId;
use ae_gizmos::{GizmoMode, LineEditMode};
use ae_input::{ElementState, KeyCode};
use ae_plugin_api::{LineRenderer, LineSpace};
use cgmath::{InnerSpace, Vector3};
use winit::event::MouseButton;

use crate::session::EditorSession;

const POINT_PICK_RADIUS: f32 = 0.25;

struct LineViewportRay {
    ray: Ray,
    local_px: (f32, f32),
    viewport_size: (f32, f32),
}

fn intersect_plane(ray: &Ray, plane_pt: [f32; 3], plane_normal: Vector3<f32>) -> Option<[f32; 3]> {
    let denom = ray.direction.dot(plane_normal);
    if !denom.is_finite() || denom.abs() <= 1e-4 {
        return None;
    }
    let orig = Vector3::new(ray.origin.x, ray.origin.y, ray.origin.z);
    let anchor = Vector3::new(plane_pt[0], plane_pt[1], plane_pt[2]);
    let t = (anchor - orig).dot(plane_normal) / denom;
    if !t.is_finite() || t < 0.0 || t > ray.max_dist {
        return None;
    }
    let p = ray.origin + ray.direction * t;
    Some([p.x, p.y, p.z])
}

fn resolve_placement_point(
    session: &EditorSession,
    ent: ae_ecs::Entity,
    ray: &Ray,
    anchor: [f32; 3],
) -> Option<[f32; 3]> {
    let is_2d = session.render.is_2d();
    let mut target = if !is_2d && session.gizmos.line_edit.snap_to_surface {
        raycast_surface_point(&session.core.world, ray, Some(ent))
    } else {
        None
    };
    if target.is_none() {
        let primary_normal = if is_2d {
            Vector3::new(0.0, 0.0, 1.0)
        } else {
            Vector3::new(0.0, 1.0, 0.0)
        };
        target = intersect_plane(ray, anchor, primary_normal);
        if target.is_none() && !is_2d {
            // Horizontal camera fallback: intersect camera-facing plane through the anchor point.
            target = intersect_plane(ray, anchor, session.render.camera.get_forward());
        }
    }
    target.map(|pt| {
        if session.gizmos.line_edit.snap_to_grid || session.editor.snapping.current_enabled {
            snap_point_grid(pt, session.editor.snapping.grid_size)
        } else {
            pt
        }
    })
}

impl EditorSession {
    fn sync_line_ui_mirror(&mut self) {
        self.editor.line_edit_active = self.gizmos.line_edit.mode != LineEditMode::Off;
        self.ui.sync_line_edit_state(
            self.gizmos.line_edit.mode,
            self.gizmos.line_edit.snap_to_grid,
            self.gizmos.line_edit.snap_to_surface,
            self.gizmos.line_edit.simplify_preview_tolerance.is_some(),
        );
        self.ui.tag_panel_redraw(PanelId::Inspector);
        self.ui.tag_panel_redraw(PanelId::Viewport);
    }

    fn revert_active_line_drag(&mut self, ent: ae_ecs::Entity) {
        if let Some(orig_pts) = self.gizmos.line_edit.end_drag()
            && let Ok(mut line) = self.core.world.get_cloned::<LineRenderer>(ent)
            && line.points != orig_pts
        {
            line.points = orig_pts;
            line.bump_revision();
            let _ = self.core.world.insert_one(ent, line);
            self.ui.tag_panel_redraw(PanelId::Viewport);
        }
    }

    /// Reverts any in-flight handle drag and clears marquee selection when window focus is lost.
    pub(crate) fn revert_line_edit_on_focus_loss(&mut self) {
        if let Some(ent) = self.editor.primary_selected()
            && self.gizmos.line_edit.is_active_for(ent.to_bits().get())
        {
            self.revert_active_line_drag(ent);
        } else {
            let _ = self.gizmos.line_edit.end_drag();
        }
        self.gizmos.line_edit.box_select_start = None;
        self.gizmos.line_edit.box_select_end = None;
    }

    fn safe_viewport_scale(&self) -> f32 {
        let s = self
            .window
            .detached_viewport_scale
            .unwrap_or_else(|| self.ui.scale_factor());
        if s.is_finite() { s.max(0.1) } else { 1.0 }
    }

    fn line_edit_viewport_ray(&self) -> Option<LineViewportRay> {
        let (mx, my) = self.core.input.cursor_pos();
        let window_size = (
            self.render.render_state.size.width,
            self.render.render_state.size.height,
        );
        let (lx, ly, vp_size) = map_window_to_viewport(
            mx,
            my,
            window_size,
            self.render.render_state.last_viewport_rect,
            self.safe_viewport_scale(),
        );
        let ray = create_ray(&self.render.camera, vp_size, lx, ly)?;
        Some(LineViewportRay {
            ray,
            local_px: (lx, ly),
            viewport_size: (vp_size.0 as f32, vp_size.1 as f32),
        })
    }

    fn handle_select_points_click(
        &mut self,
        ent: ae_ecs::Entity,
        line: &LineRenderer,
        world_pts: &[[f32; 3]],
        vray: &LineViewportRay,
        state: ElementState,
    ) -> bool {
        if state == ElementState::Pressed {
            if let Some(idx) = pick_line_point(world_pts, &vray.ray, POINT_PICK_RADIUS) {
                if self.core.input.is_shift_pressed() {
                    self.gizmos.line_edit.toggle_point(idx);
                } else if !self.gizmos.line_edit.is_selected(idx) {
                    self.gizmos.line_edit.select_single(idx);
                }
                if self.gizmos.line_edit.is_selected(idx) {
                    self.gizmos
                        .line_edit
                        .begin_drag(world_pts[idx], line.points.clone());
                }
            } else {
                self.gizmos.line_edit.box_select_start = Some([vray.local_px.0, vray.local_px.1]);
                self.gizmos.line_edit.box_select_end = Some([vray.local_px.0, vray.local_px.1]);
            }
            return true;
        }
        if let Some(orig_pts) = self.gizmos.line_edit.end_drag() {
            let _ = commit_drag_points_with_undo(
                &mut self.core.world,
                &mut self.editor,
                ent,
                &orig_pts,
            );
            return true;
        }
        if let (Some(start), Some(end)) = (
            self.gizmos.line_edit.box_select_start,
            self.gizmos.line_edit.box_select_end,
        ) {
            let vp = self.render.camera.build_view_projection_matrix();
            let indices =
                select_points_in_screen_box(world_pts, start, end, &vp, vray.viewport_size);
            self.gizmos
                .line_edit
                .apply_box_selection(&indices, self.core.input.is_shift_pressed());
            return true;
        }
        false
    }

    fn apply_live_handle_drag(
        &mut self,
        ent: ae_ecs::Entity,
        line: &LineRenderer,
        world_pts: &[[f32; 3]],
        ray: &Ray,
    ) {
        let Some(last_world) = self.gizmos.line_edit.drag_last_world else {
            return;
        };
        let Some(target) = resolve_placement_point(self, ent, ray, last_world) else {
            return;
        };
        let delta = [
            target[0] - last_world[0],
            target[1] - last_world[1],
            target[2] - last_world[2],
        ];
        if delta[0].abs() + delta[1].abs() + delta[2].abs() <= 1e-6 {
            return;
        }
        let mut updated = line.clone();
        let model = if line.space == LineSpace::World {
            None
        } else {
            Some(resolve_fresh_world_matrix(&self.core.world, ent))
        };
        let inv = model.and_then(|m| cgmath::SquareMatrix::invert(&m));
        for &idx in &self.gizmos.line_edit.selected_points {
            if let (Some(wp), Some(lp)) = (world_pts.get(idx), updated.points.get_mut(idx)) {
                let next_w = [wp[0] + delta[0], wp[1] + delta[1], wp[2] + delta[2]];
                if let Some(inv_m) = inv.as_ref() {
                    let v = *inv_m * cgmath::Vector4::new(next_w[0], next_w[1], next_w[2], 1.0);
                    if v.x.is_finite() && v.y.is_finite() && v.z.is_finite() {
                        *lp = [v.x, v.y, v.z];
                    }
                } else {
                    *lp = next_w;
                }
            }
        }
        updated.bump_revision();
        let _ = self.core.world.insert_one(ent, updated);
        self.gizmos.line_edit.drag_last_world = Some(target);
    }

    /// Routes pointer clicks to active `LineRenderer` editing tools, returning `true` when
    /// consumed so standard entity selection does not steal focus or deselect the line.
    pub(crate) fn handle_line_edit_mouse_click(
        &mut self,
        button: MouseButton,
        state: ElementState,
    ) -> bool {
        let finishing_gesture = button == MouseButton::Left
            && state == ElementState::Released
            && (self.gizmos.line_edit.dragging || self.gizmos.line_edit.box_select_start.is_some());
        if self.window.mode != EngineMode::Edit
            || self.gizmos.line_edit.mode == LineEditMode::Off
            || (!finishing_gesture
                && (self.editor.gizmo_mode == GizmoMode::Pan
                    || self.editor.viewport_camera_look_active
                    || self.editor.viewport_camera_pan_active))
        {
            return false;
        }
        let (mx, my) = self.core.input.cursor_pos();
        let scale = self.safe_viewport_scale();
        if state == ElementState::Pressed
            && self.window.detached_viewport_scale.is_none()
            && self
                .ui
                .wants_pointer_at([mx as f32 / scale, my as f32 / scale])
        {
            return false;
        }

        let Some(ent) = self.editor.primary_selected() else {
            return false;
        };
        if !self.gizmos.line_edit.is_active_for(ent.to_bits().get()) {
            return false;
        }
        let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
            return false;
        };

        if button == MouseButton::Right && state == ElementState::Pressed {
            if self.gizmos.line_edit.dragging {
                self.revert_active_line_drag(ent);
                return true;
            }
            let changed = self.gizmos.line_edit.cancel_or_exit_mode();
            if changed {
                self.sync_line_ui_mirror();
            }
            return changed;
        }
        if button != MouseButton::Left {
            return false;
        }
        let Some(vray) = self.line_edit_viewport_ray() else {
            return false;
        };
        let world_pts = world_points_for_line(&self.core.world, ent, &line);

        match self.gizmos.line_edit.mode {
            LineEditMode::Off => false,
            LineEditMode::ContinuousAppend if state == ElementState::Pressed => {
                let anchor = world_pts.last().copied().unwrap_or([0.0, 0.0, 0.0]);
                if let Some(pt) = resolve_placement_point(self, ent, &vray.ray, anchor) {
                    let _ = append_point_with_undo(&mut self.core.world, &mut self.editor, ent, pt);
                }
                true
            }
            LineEditMode::SelectPoints => {
                self.handle_select_points_click(ent, &line, &world_pts, &vray, state)
            }
            _ => false,
        }
    }

    /// Updates hovered control point, live handle drag, marquee corner, and append ghost preview.
    pub(crate) fn handle_line_edit_cursor_moved(&mut self) {
        if self.window.mode != EngineMode::Edit
            || self.gizmos.line_edit.mode == LineEditMode::Off
            || self.editor.viewport_camera_look_active
            || self.editor.viewport_camera_pan_active
        {
            return;
        }
        let Some(vray) = self.line_edit_viewport_ray() else {
            return;
        };
        let Some(ent) = self.editor.primary_selected() else {
            self.gizmos.line_edit.hovered_point = None;
            self.gizmos.line_edit.hover_preview_world = None;
            return;
        };
        if !self.gizmos.line_edit.is_active_for(ent.to_bits().get()) {
            return;
        }
        let Ok(line) = self.core.world.get_cloned::<LineRenderer>(ent) else {
            return;
        };
        let world_pts = world_points_for_line(&self.core.world, ent, &line);

        if self.gizmos.line_edit.mode == LineEditMode::ContinuousAppend {
            let anchor = world_pts.last().copied().unwrap_or([0.0, 0.0, 0.0]);
            self.gizmos.line_edit.hover_preview_world =
                resolve_placement_point(self, ent, &vray.ray, anchor);
            return;
        }
        if self.gizmos.line_edit.dragging {
            self.apply_live_handle_drag(ent, &line, &world_pts, &vray.ray);
            return;
        }
        if self.gizmos.line_edit.box_select_start.is_some() {
            self.gizmos.line_edit.box_select_end = Some([vray.local_px.0, vray.local_px.1]);
            return;
        }
        self.gizmos.line_edit.hovered_point =
            pick_line_point(&world_pts, &vray.ray, POINT_PICK_RADIUS);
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
            KeyCode::Escape => {
                if self.ui.wants_keyboard_input() {
                    return false;
                }
                if self.gizmos.line_edit.dragging
                    && let Some(ent) = self.editor.primary_selected()
                    && self.gizmos.line_edit.is_active_for(ent.to_bits().get())
                {
                    self.revert_active_line_drag(ent);
                    return true;
                }
                let changed = self.gizmos.line_edit.cancel_or_exit_mode();
                if changed {
                    self.sync_line_ui_mirror();
                }
                changed
            }
            KeyCode::Delete | KeyCode::Backspace => {
                if self.gizmos.line_edit.mode == LineEditMode::SelectPoints
                    && !self.gizmos.line_edit.selected_points.is_empty()
                    && let Some(ent) = self.editor.primary_selected()
                    && self.gizmos.line_edit.is_active_for(ent.to_bits().get())
                {
                    let removed = delete_selected_points_with_undo(
                        &mut self.core.world,
                        &mut self.editor,
                        ent,
                        &self.gizmos.line_edit.selected_points,
                    );
                    if removed > 0 {
                        self.gizmos.line_edit.clear_selection();
                        self.ui.tag_panel_redraw(PanelId::Inspector);
                        self.ui.tag_panel_redraw(PanelId::Viewport);
                    }
                }
                // Consume Delete/Backspace while in line edit mode so entity Delete never fires.
                true
            }
            _ => false,
        }
    }
}
