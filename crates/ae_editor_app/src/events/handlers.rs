// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Viewport camera navigation, object picking, hardware mouse grab, and resize handlers.

use crate::session::EditorSession;
use ae_core::modules::EngineMode;

impl EditorSession {
    /// Forwards mouse scroll deltas to the Edit-mode viewport camera zoom controller.
    ///
    /// In `Orthographic` mode, zooms exponentially while anchoring the world point under the
    /// active viewport cursor; `Perspective` mode continues using forward linear dolly.
    pub fn handle_mouse_scroll(&mut self, scroll_amount: f32) {
        if self.window.mode != EngineMode::Edit {
            return;
        }
        let boost = self.core.input.is_shift_pressed();
        let config = self.editor.config.camera_config();
        if self.render.camera.mode == ae_camera::ProjectionMode::Orthographic {
            let (phys_x, phys_y) = self.core.input.cursor_pos();
            let scale_factor = self.ui.scale_factor().max(0.1);
            let vp_rect = self.render.render_state.last_viewport_rect;
            let anchor = ae_camera_controller::OrthoCursorAnchor::from_viewport_cursor(
                [phys_x as f32 / scale_factor, phys_y as f32 / scale_factor],
                [vp_rect.min_x, vp_rect.min_y],
                [vp_rect.max_x - vp_rect.min_x, vp_rect.max_y - vp_rect.min_y],
            );
            ae_camera_controller::apply_ortho_scroll_zoom(
                &mut self.render.camera,
                scroll_amount,
                boost,
                config.scroll_speed,
                anchor,
            );
            return;
        }
        ae_camera_controller::apply_scroll_zoom(
            &mut self.render.camera,
            scroll_amount,
            boost,
            config,
        );
    }

    /// Processes physical cursor motion for viewport gizmo dragging and camera look.
    pub fn handle_cursor_moved(&mut self) {
        let window_size = (
            self.render.render_state.size.width,
            self.render.render_state.size.height,
        );
        let scale_factor = self.ui.scale_factor();
        let last_viewport_rect = self.render.render_state.last_viewport_rect;
        let is_2d_handle_drag = self
            .gizmos
            .as_2d()
            .is_some_and(|g| g.physics_2d_handles.is_dragging())
            && self.editor.gizmo_dragging;
        let (gizmo_3d, gizmo_2d, physics_2d_handles) = self.gizmos.interaction_targets_mut();
        ae_editor::interactions::handle_cursor_moved(
            &mut self.editor,
            &mut self.render.camera,
            gizmo_3d,
            &mut self.core.world,
            ae_editor::interactions::CursorMoveParams {
                input: &self.core.input,
                window_size,
                last_viewport_rect,
                scale_factor,
                is_edit_mode: self.window.mode == EngineMode::Edit,
                gizmo_2d,
                physics_2d_handles,
            },
        );
        if self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && !self.window.is_cursor_grabbed
            && let Some(local) = self.play_viewport_logical_pos()
        {
            let hovered_ent = self
                .runtime_ui_pass
                .dispatch_pointer_event(
                    &self.core.world,
                    ae_ui::flow::UiInputDeviceId::KeyboardMouse,
                    local,
                    ae_ui::flow::UiEventKind::PointerMove,
                )
                .map(|(e, _)| e);
            self.sim.ui_runtime.interaction.update_drag_pointer(
                &self.core.world,
                ae_ui::flow::LocalPlayerId(0),
                local,
                hovered_ent,
                &mut self.sim.ui_runtime.feedback_queue,
            );
        }
        if is_2d_handle_drag && self.window.mode == EngineMode::Edit {
            self.sim.physics_sync_dirty = true;
        }
    }

    pub(crate) fn play_viewport_logical_pos(&self) -> Option<[f32; 2]> {
        let (phys_x, phys_y) = self.core.input.cursor_pos();
        if !phys_x.is_finite() || !phys_y.is_finite() {
            return None;
        }
        let scale = self.ui.scale_factor().max(1e-4);
        let vp = self.render.render_state.last_viewport_rect;
        let lx = phys_x as f32 / scale;
        let ly = phys_y as f32 / scale;
        if lx < vp.min_x || ly < vp.min_y || lx >= vp.max_x || ly >= vp.max_y {
            return None;
        }
        Some([lx - vp.min_x, ly - vp.min_y])
    }

    /// Forwards Play-mode touch/stylus input into gesture recognition, stylus state, and UI DOM.
    pub fn handle_play_touch_event(&mut self, touch: winit::event::Touch) {
        if self.sim.is_simulation_paused() {
            return;
        }
        let scale = self.ui.scale_factor().max(1e-4);
        let vp = self.render.render_state.last_viewport_rect;
        let lx = (touch.location.x as f32 / scale) - vp.min_x;
        let ly = (touch.location.y as f32 / scale) - vp.min_y;
        let g_phase = match touch.phase {
            winit::event::TouchPhase::Started => ae_ui::flow::UiTouchPhase::Down,
            winit::event::TouchPhase::Moved => ae_ui::flow::UiTouchPhase::Move,
            winit::event::TouchPhase::Ended => ae_ui::flow::UiTouchPhase::Up,
            winit::event::TouchPhase::Cancelled => ae_ui::flow::UiTouchPhase::Cancel,
        };
        let (stylus_kind, pressure) = match touch.force {
            Some(winit::event::Force::Normalized(v)) => {
                (ae_ui::core::StylusPointerKind::PenTip, v as f32)
            }
            Some(winit::event::Force::Calibrated {
                force,
                max_possible_force,
                ..
            }) if max_possible_force.is_finite() && max_possible_force > 0.0 => (
                ae_ui::core::StylusPointerKind::PenTip,
                (force / max_possible_force) as f32,
            ),
            _ => (
                ae_ui::core::StylusPointerKind::Touch,
                if matches!(
                    touch.phase,
                    winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved
                ) {
                    1.0
                } else {
                    0.0
                },
            ),
        };
        self.runtime_ui_pass
            .record_stylus(ae_ui::core::StylusInputState::sanitized(
                stylus_kind,
                pressure,
                0.0,
                0.0,
                0.0,
            ));
        self.sim
            .ui_runtime
            .interaction
            .process_touch(g_phase, touch.id, [lx, ly]);
        let ev_kind = match touch.phase {
            winit::event::TouchPhase::Started => {
                ae_ui::flow::UiEventKind::PointerDown { button: 0 }
            }
            winit::event::TouchPhase::Moved => ae_ui::flow::UiEventKind::PointerMove,
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                ae_ui::flow::UiEventKind::PointerUp { button: 0 }
            }
        };
        let _ = self.runtime_ui_pass.dispatch_pointer_event(
            &self.core.world,
            ae_ui::flow::UiInputDeviceId::KeyboardMouse,
            [lx, ly],
            ev_kind,
        );
    }

    /// Routes mouse button events into Play UI / cursor grab or Edit gizmo/picking handlers.
    pub fn handle_mouse_click(
        &mut self,
        button: winit::event::MouseButton,
        state: winit::event::ElementState,
    ) {
        let ui_hit_entity = if self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && !self.window.is_cursor_grabbed
            && let Some(local) = self.play_viewport_logical_pos()
            && let Some(btn_idx) = match button {
                winit::event::MouseButton::Left => Some(0_u8),
                winit::event::MouseButton::Right => Some(1_u8),
                winit::event::MouseButton::Middle => Some(2_u8),
                _ => None,
            } {
            let kind = if state == winit::event::ElementState::Pressed {
                ae_ui::flow::UiEventKind::PointerDown { button: btn_idx }
            } else {
                ae_ui::flow::UiEventKind::PointerUp { button: btn_idx }
            };
            let hit = self
                .runtime_ui_pass
                .dispatch_pointer_event(
                    &self.core.world,
                    ae_ui::flow::UiInputDeviceId::KeyboardMouse,
                    local,
                    kind,
                )
                .map(|(e, _)| e);
            if btn_idx == 0 {
                ae_app::simulation_host::ui::handle_pointer_drag_and_drop(
                    &mut self.core.world,
                    &mut self.sim.ui_runtime,
                    ae_ui::flow::LocalPlayerId(0),
                    state == winit::event::ElementState::Pressed,
                    hit,
                    local,
                );
            }
            hit
        } else {
            None
        };
        let ui_hit = ui_hit_entity.is_some();
        if !ui_hit {
            self.core.input.process_mouse_button_event(button, state);
        }

        if self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && !ui_hit
            && state == winit::event::ElementState::Pressed
            && self.scripting.effective_cursor_lock(
                &self.sim,
                &self.core.world,
                self.render.is_2d(),
            )
        {
            self.set_cursor_grab(true);
        }

        if self.window.mode == EngineMode::Edit {
            let window_size = (
                self.render.render_state.size.width,
                self.render.render_state.size.height,
            );
            let scale_factor = self.ui.scale_factor();
            let ui_ref = &self.ui;
            let is_point_over_ui = move |pos| ui_ref.wants_pointer_at(pos);

            let was_dragging = self.gizmos.is_any_dragging();
            let (gizmo_3d, gizmo_2d, physics_2d_handles) = self.gizmos.interaction_targets_mut();
            ae_editor::interactions::handle_mouse_click(
                &mut self.editor,
                &self.render.camera,
                gizmo_3d,
                &mut self.core.world,
                ae_editor::interactions::MouseClickParams {
                    spatial_grid: self.render.spatial_grid.as_ref(),
                    window_size,
                    last_viewport_rect: self.render.render_state.last_viewport_rect,
                    scale_factor,
                    is_point_over_ui: &is_point_over_ui,
                    is_edit_mode: true,
                    input: &self.core.input,
                    button,
                    state,
                    gizmo_2d,
                    physics_2d_handles,
                },
            );
            if was_dragging && state == winit::event::ElementState::Released {
                self.sim.physics_sync_dirty = true;
            }
        }
    }

    /// Locks or releases hardware cursor visibility for Play mode FPS/TPS look.
    pub fn set_cursor_grab(&mut self, grabbed: bool) {
        let window = &self.window.window;
        if grabbed {
            if !self.window.is_cursor_grabbed {
                self.window.is_cursor_grabbed = true;
                window.set_cursor_visible(false);
                let grab_result = window
                    .set_cursor_grab(winit::window::CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(winit::window::CursorGrabMode::Confined));
                if let Err(e) = grab_result {
                    log::warn!("Failed to lock mouse cursor: {:?}", e);
                    window.set_cursor_visible(true);
                    self.window.is_cursor_grabbed = false;
                } else {
                    let center_x = self.render.render_state.size.width as f64 / 2.0;
                    let center_y = self.render.render_state.size.height as f64 / 2.0;
                    let _ = window
                        .set_cursor_position(winit::dpi::PhysicalPosition::new(center_x, center_y));
                    self.core.input.set_cursor_pos(center_x, center_y);
                    self.core.input.clear_mouse_delta();
                }
            }
        } else if self.window.is_cursor_grabbed || self.window.mode == EngineMode::Edit {
            self.window.is_cursor_grabbed = false;
            window.set_cursor_visible(true);
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
            self.core.input.clear_mouse_delta();
        }
    }

    /// Resizes swapchain, camera aspect ratio, and UI canvas layout.
    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        self.render
            .resize_dimensions(new_size.width, new_size.height);
        self.ui.on_window_resized(new_size.width, new_size.height);
    }

    /// Builds screen-space gizmo hit-test parameters for [`ae_gizmos`].
    #[must_use]
    pub fn gizmo_screen_params(&self) -> ae_gizmos::GizmoScreenParams {
        let window_size = (
            self.render.render_state.size.width,
            self.render.render_state.size.height,
        );
        ae_editor::interactions::gizmo_screen_params(&self.render.camera, window_size)
    }

    /// Releases mouse grabs and cancels ongoing gizmo/camera drags on window focus loss.
    pub fn handle_focus_change(&mut self, focused: bool) {
        if !focused {
            self.set_cursor_grab(false);
            let (gizmo_3d, gizmo_2d, physics_2d_handles) = self.gizmos.interaction_targets_mut();
            ae_editor::interactions::handle_focus_lost(
                &mut self.editor,
                gizmo_3d,
                gizmo_2d,
                physics_2d_handles,
                &mut self.core.world,
            );
            self.core.input.clear_pressed_keys();
        }
    }

    /// Forwards raw hardware `MouseMotion` deltas for unclipped camera look.
    pub fn handle_device_event(&mut self, event: &winit::event::DeviceEvent) {
        if let winit::event::DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && (self.editor.viewport_camera_look_active
                || (self.window.mode == EngineMode::Play
                    && self.window.is_cursor_grabbed
                    && !self.sim.state_manager.is_paused()
                    && !self.render.is_2d()))
        {
            self.core.input.add_mouse_delta(*dx as f32, *dy as f32);
        }
    }

    /// Synchronizes the OS viewport mouse cursor icon for Hand/Pan mode and active pan/look drags.
    ///
    /// Leaves UI panel and widget cursors completely under Iris UI ownership whenever the cursor
    /// is outside the viewport and not captured by an active viewport pan or right-click steer.
    pub fn sync_viewport_cursor(&mut self, reset_to_default_on_exit: bool) {
        let (phys_x, phys_y) = self.core.input.cursor_pos();
        let scale = self.ui.scale_factor().max(0.1);
        let lx = phys_x as f32 / scale;
        let ly = phys_y as f32 / scale;
        let vp = self.render.render_state.last_viewport_rect;
        let cursor_inside_viewport = vp.max_x > vp.min_x
            && vp.max_y > vp.min_y
            && lx.is_finite()
            && ly.is_finite()
            && lx >= vp.min_x
            && lx <= vp.max_x
            && ly >= vp.min_y
            && ly <= vp.max_y;
        let mut desired = resolve_viewport_cursor(&ViewportCursorContext {
            mode: self.window.mode,
            is_cursor_grabbed: self.window.is_cursor_grabbed,
            gizmo_mode: self.editor.gizmo_mode,
            viewport_camera_pan_active: self.editor.viewport_camera_pan_active,
            viewport_camera_look_active: self.editor.viewport_camera_look_active,
            wants_pointer_input: self.ui.wants_pointer_input(),
            cursor_inside_viewport,
            pointer_capture: self.window.input_arbiter.pointer_capture(),
        });
        if self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && !self.window.is_cursor_grabbed
            && !self.ui.wants_pointer_input()
            && cursor_inside_viewport
        {
            let spec = self.runtime_ui_pass.effective_cursor_spec(&self.core.world);
            desired = Some(match spec.shape {
                ae_ui::core::UiCursorShape::Default | ae_ui::core::UiCursorShape::Custom(_) => {
                    winit::window::CursorIcon::Default
                }
                ae_ui::core::UiCursorShape::Pointer => winit::window::CursorIcon::Pointer,
                ae_ui::core::UiCursorShape::Text => winit::window::CursorIcon::Text,
                ae_ui::core::UiCursorShape::ResizeHorizontal => winit::window::CursorIcon::EwResize,
                ae_ui::core::UiCursorShape::ResizeVertical => winit::window::CursorIcon::NsResize,
                ae_ui::core::UiCursorShape::ResizeDiagonal => winit::window::CursorIcon::NwseResize,
                ae_ui::core::UiCursorShape::Grab => winit::window::CursorIcon::Grab,
                ae_ui::core::UiCursorShape::Grabbing => winit::window::CursorIcon::Grabbing,
                ae_ui::core::UiCursorShape::Crosshair => winit::window::CursorIcon::Crosshair,
                ae_ui::core::UiCursorShape::NotAllowed => winit::window::CursorIcon::NotAllowed,
            });
        }
        if self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && !self.window.is_cursor_grabbed
            && !self.ui.wants_pointer_input()
            && cursor_inside_viewport
        {
            let spec = self.runtime_ui_pass.effective_cursor_spec(&self.core.world);
            desired = Some(match spec.shape {
                ae_ui::core::UiCursorShape::Default | ae_ui::core::UiCursorShape::Custom(_) => {
                    winit::window::CursorIcon::Default
                }
                ae_ui::core::UiCursorShape::Pointer => winit::window::CursorIcon::Pointer,
                ae_ui::core::UiCursorShape::Text => winit::window::CursorIcon::Text,
                ae_ui::core::UiCursorShape::ResizeHorizontal => winit::window::CursorIcon::EwResize,
                ae_ui::core::UiCursorShape::ResizeVertical => winit::window::CursorIcon::NsResize,
                ae_ui::core::UiCursorShape::ResizeDiagonal => winit::window::CursorIcon::NwseResize,
                ae_ui::core::UiCursorShape::Grab => winit::window::CursorIcon::Grab,
                ae_ui::core::UiCursorShape::Grabbing => winit::window::CursorIcon::Grabbing,
                ae_ui::core::UiCursorShape::Crosshair => winit::window::CursorIcon::Crosshair,
                ae_ui::core::UiCursorShape::NotAllowed => winit::window::CursorIcon::NotAllowed,
            });
        }

        if let Some(icon) = compute_cursor_ipc_update(
            &mut self.window.last_viewport_cursor,
            desired,
            reset_to_default_on_exit,
        ) {
            self.window.window.set_cursor(icon);
        }
    }
}

/// Computes the next OS cursor IPC update from desired viewport state, mutating `cached_cursor`.
///
/// Returns `Some(icon)` only when `window.set_cursor(icon)` must be invoked cleanly.
#[must_use]
pub fn compute_cursor_ipc_update(
    cached_cursor: &mut Option<winit::window::CursorIcon>,
    desired: Option<winit::window::CursorIcon>,
    reset_to_default_on_exit: bool,
) -> Option<winit::window::CursorIcon> {
    match (desired, *cached_cursor) {
        (Some(icon), prev) if prev != Some(icon) => {
            *cached_cursor = Some(icon);
            Some(icon)
        }
        (None, Some(prev)) => {
            *cached_cursor = None;
            (reset_to_default_on_exit && prev != winit::window::CursorIcon::Default)
                .then_some(winit::window::CursorIcon::Default)
        }
        _ => None,
    }
}

/// Snapshot of editor pointer/camera state governing OS viewport cursor resolution.
#[derive(Debug, Clone, Copy)]
pub struct ViewportCursorContext {
    /// Active engine execution mode (`Edit` vs `Play`).
    pub mode: EngineMode,
    /// True when hardware cursor is locked/hidden in Play mode.
    pub is_cursor_grabbed: bool,
    /// Active editor transform/navigation tool mode.
    pub gizmo_mode: ae_gizmos::GizmoMode,
    /// True while Hand/MMB/2D pan drag is active.
    pub viewport_camera_pan_active: bool,
    /// True while Right-click look/pan drag is active.
    pub viewport_camera_look_active: bool,
    /// True when the pointer is hovered over UI panels/toolbars.
    pub wants_pointer_input: bool,
    /// True when the pointer falls inside the active viewport rectangle.
    pub cursor_inside_viewport: bool,
    /// Current pointer capture target held by [`crate::events::InputArbiter`].
    pub pointer_capture: crate::events::PointerCapture,
}

/// Resolves the desired OS mouse cursor icon for the viewport without overriding UI widget cursors.
///
/// Returns [`winit::window::CursorIcon::AllScroll`] during Hand/Pan tool hover in the viewport as well
/// as any active pan or right-click steering drag, [`winit::window::CursorIcon::Default`] over the
/// non-pan viewport, and `None` when Iris UI owns the cursor.
#[must_use]
pub fn resolve_viewport_cursor(ctx: &ViewportCursorContext) -> Option<winit::window::CursorIcon> {
    if ctx.mode != EngineMode::Edit || ctx.is_cursor_grabbed {
        return None;
    }

    let is_pan_or_look = ctx.viewport_camera_pan_active
        || ctx.viewport_camera_look_active
        || matches!(
            ctx.pointer_capture,
            crate::events::PointerCapture::Viewport(
                ae_input::MouseButton::Right | ae_input::MouseButton::Middle
            )
        );
    if is_pan_or_look {
        return Some(winit::window::CursorIcon::AllScroll);
    }

    if !ctx.wants_pointer_input && ctx.cursor_inside_viewport {
        return Some(if ctx.gizmo_mode == ae_gizmos::GizmoMode::Pan {
            winit::window::CursorIcon::AllScroll
        } else {
            winit::window::CursorIcon::Default
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::PointerCapture;
    use ae_gizmos::GizmoMode;

    fn base_ctx() -> ViewportCursorContext {
        ViewportCursorContext {
            mode: EngineMode::Edit,
            is_cursor_grabbed: false,
            gizmo_mode: GizmoMode::Translate,
            viewport_camera_pan_active: false,
            viewport_camera_look_active: false,
            wants_pointer_input: false,
            cursor_inside_viewport: true,
            pointer_capture: PointerCapture::None,
        }
    }

    #[test]
    fn test_resolve_viewport_cursor_uses_all_scroll_for_pan_and_right_click_steer() {
        let pan_ctx = ViewportCursorContext {
            gizmo_mode: GizmoMode::Pan,
            ..base_ctx()
        };
        assert_eq!(
            resolve_viewport_cursor(&pan_ctx),
            Some(winit::window::CursorIcon::AllScroll)
        );

        let rmb_ctx = ViewportCursorContext {
            viewport_camera_look_active: true,
            wants_pointer_input: true,
            cursor_inside_viewport: false,
            pointer_capture: PointerCapture::Viewport(ae_input::MouseButton::Right),
            ..base_ctx()
        };
        assert_eq!(
            resolve_viewport_cursor(&rmb_ctx),
            Some(winit::window::CursorIcon::AllScroll)
        );

        let mmb_ctx = ViewportCursorContext {
            viewport_camera_pan_active: true,
            ..base_ctx()
        };
        assert_eq!(
            resolve_viewport_cursor(&mmb_ctx),
            Some(winit::window::CursorIcon::AllScroll)
        );
    }

    #[test]
    fn test_resolve_viewport_cursor_yields_to_ui_and_play_mode_negatives() {
        assert_eq!(
            resolve_viewport_cursor(&base_ctx()),
            Some(winit::window::CursorIcon::Default)
        );

        let ui_hover = ViewportCursorContext {
            gizmo_mode: GizmoMode::Pan,
            wants_pointer_input: true,
            ..base_ctx()
        };
        assert_eq!(resolve_viewport_cursor(&ui_hover), None);

        let play_ctx = ViewportCursorContext {
            mode: EngineMode::Play,
            gizmo_mode: GizmoMode::Pan,
            ..base_ctx()
        };
        assert_eq!(resolve_viewport_cursor(&play_ctx), None);

        let grabbed_ctx = ViewportCursorContext {
            is_cursor_grabbed: true,
            viewport_camera_look_active: true,
            ..base_ctx()
        };
        assert_eq!(resolve_viewport_cursor(&grabbed_ctx), None);
    }

    #[test]
    fn test_compute_cursor_ipc_update_reapplies_all_scroll_after_ui_default_reset() {
        let mut cached = Some(winit::window::CursorIcon::AllScroll);
        assert_eq!(
            compute_cursor_ipc_update(
                &mut cached,
                Some(winit::window::CursorIcon::AllScroll),
                true
            ),
            None
        );

        // Uncaptured UI dispatch resets the actual OS cursor to Default; cache syncs to Default.
        cached = Some(winit::window::CursorIcon::Default);
        let update = compute_cursor_ipc_update(
            &mut cached,
            Some(winit::window::CursorIcon::AllScroll),
            true,
        );
        assert_eq!(update, Some(winit::window::CursorIcon::AllScroll));
        assert_eq!(cached, Some(winit::window::CursorIcon::AllScroll));

        // Redundant hover moves with unchanged AllScroll emit no duplicate OS cursor call.
        assert_eq!(
            compute_cursor_ipc_update(
                &mut cached,
                Some(winit::window::CursorIcon::AllScroll),
                true
            ),
            None
        );

        // Moving onto UI clears override and emits a single Default reset when allowed.
        assert_eq!(
            compute_cursor_ipc_update(&mut cached, None, true),
            Some(winit::window::CursorIcon::Default)
        );
        assert_eq!(cached, None);
    }
}
