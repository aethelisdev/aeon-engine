// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Focused window input event routing for [`crate::app::RuntimeSession`] keeping `app.rs`
//! concise and under module line limits while uniting keyboard shortcuts, stylus/touch gestures,
//! drag-and-drop pointer tracking, and custom cursor resolution.

use crate::app::RuntimeSession;
use crate::platform_bridge::{
    resolve_runtime_cursor_icon, to_gesture_touch_phase, to_overlay_touch_phase,
    to_stylus_input_state,
};
use ae_input::KeyCode;
use ae_ui::flow::{LocalPlayerId, UiDragCancelReason};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, Touch};
use winit::keyboard::PhysicalKey;

impl RuntimeSession {
    pub(crate) fn load_custom_cursors(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let Some(vfs) = self
            .sim
            .streaming
            .as_ref()
            .map(|s| std::sync::Arc::clone(s.vfs()))
        else {
            return;
        };
        let count = ae_app::register_custom_cursors_from_vfs(
            vfs.as_ref(),
            event_loop,
            &mut self.custom_cursors,
        );
        if count > 0 {
            log::info!("Loaded {count} custom OS cursor(s) from VFS");
        }
    }

    pub(crate) fn poll_live_push_inner(&mut self) -> usize {
        let Some(receiver) = self.live_push_receiver.as_mut() else {
            return 0;
        };
        if receiver.poll_incoming() == 0 {
            return 0;
        }
        let mut applied = 0usize;
        for payload in receiver.drain_payloads() {
            match crate::live_push::apply_live_push_payload(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                &payload,
            ) {
                Ok(out) => {
                    applied += 1;
                    log::info!(
                        "AETP live-reload applied {:?} '{}' ({} update(s))",
                        out.kind,
                        out.virtual_path,
                        out.updated_entities
                    );
                }
                Err(err) => log::warn!("AETP live-reload rejected: {err}"),
            }
        }
        applied
    }

    pub(crate) fn sync_platform_safe_area(&mut self) {
        self.sim.ui_runtime.display = self.platform_state.display;
        self.sim
            .ui_runtime
            .sync_split_and_safe_area_to_pass(&self.core.world, self.hud_overlay.unified_ui_mut());
    }

    pub(crate) fn set_cursor_grab(&mut self, grabbed: bool) {
        if self.is_cursor_grabbed == grabbed {
            return;
        }
        let mode = if grabbed {
            winit::window::CursorGrabMode::Locked
        } else {
            winit::window::CursorGrabMode::None
        };
        if self.window.set_cursor_grab(mode).is_err() && grabbed {
            let _ = self
                .window
                .set_cursor_grab(winit::window::CursorGrabMode::Confined);
        }
        self.window.set_cursor_visible(!grabbed);
        self.is_cursor_grabbed = grabbed;
    }

    pub(crate) fn camera_xr_ray(&self) -> ae_ui::flow::events::WorldSpaceRay {
        let fwd = self.render.camera.get_forward();
        let pos = self.render.camera.position;
        ae_ui::flow::events::WorldSpaceRay {
            origin: [pos.x, pos.y, pos.z],
            direction: [fwd.x, fwd.y, fwd.z],
            max_distance: 100.0,
        }
    }

    /// Projects a 3D XR controller/hand ray against [`RuntimePlatformState::active_xr_plane`]
    /// and forwards the resulting hit as a runtime UI DOM pointer event.
    pub fn dispatch_xr_ray(
        &mut self,
        ray: &ae_ui::flow::events::WorldSpaceRay,
        pressed: Option<bool>,
    ) -> Option<ae_ecs::Entity> {
        let hit = self.platform_state().project_xr_ray(ray)?;
        let kind = match pressed {
            Some(true) => ae_ui::flow::UiEventKind::PointerDown { button: 0 },
            Some(false) => ae_ui::flow::UiEventKind::PointerUp { button: 0 },
            None => ae_ui::flow::UiEventKind::PointerMove,
        };
        self.hud_overlay
            .unified_ui_mut()
            .dispatch_pointer_event(
                &self.core.world,
                ae_ui::flow::UiInputDeviceId::KeyboardMouse,
                hit.canvas_px,
                kind,
            )
            .map(|(ent, _)| ent)
    }

    /// Routes keyboard press/release events through cursor release, active drag cancellation,
    /// `InputManager`, and conflict-checked runtime UI shortcut chords.
    pub(crate) fn handle_keyboard_event(&mut self, event: &KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if code == KeyCode::Escape && event.state == ElementState::Pressed {
            self.set_cursor_grab(false);
            self.sim.ui_runtime.interaction.cancel_drag(
                LocalPlayerId(0),
                UiDragCancelReason::EscapeOrCancel,
                &mut self.sim.ui_runtime.feedback_queue,
            );
        }
        self.core.input.process_key_event(code, event.state);
        if event.state == ElementState::Pressed {
            if ae_app::simulation_host::ui::capture_listening_keybinds(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                code,
            ) {
                return;
            }
            if self.sim.ui_runtime.interaction.active_text_entity.is_some() {
                let mods =
                    ae_app::simulation_host::ui::shortcut_modifiers_from_input(&self.core.input);
                let ctrl_or_cmd = (mods.0
                    & (ae_ui_core::UiShortcutModifiers::CTRL.0
                        | ae_ui_core::UiShortcutModifiers::META.0))
                    != 0;
                let shift = (mods.0 & ae_ui_core::UiShortcutModifiers::SHIFT.0) != 0;
                let text_cmd =
                    ae_app::simulation_host::ui::map_key_to_text_command(code, shift, ctrl_or_cmd)
                        .or_else(|| {
                            (!ctrl_or_cmd)
                                .then_some(event.text.as_deref())
                                .flatten()
                                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                                .map(|s| {
                                    ae_ui::core::text_edit::UiTextInputCommand::InsertText(
                                        s.to_owned(),
                                    )
                                })
                        });
                if let Some(cmd) = text_cmd {
                    let _ = self.sim.ui_runtime.interaction.dispatch_text_command(
                        &mut self.core.world,
                        cmd,
                        &mut self.ui_platform.clipboard,
                        &mut self.sim.ui_runtime.feedback_queue,
                    );
                    return;
                }
            }
            let _ = self.sim.ui_runtime.dispatch_shortcut_key(
                &mut self.core.world,
                self.hud_overlay.unified_ui_mut(),
                &self.core.input,
                0,
                code as u32,
            );
        }
    }

    /// Routes pointer motion through live runtime UI hit-testing, drag-and-drop target updates,
    /// custom cursor icon resolution, and gameplay `InputManager` state.
    pub(crate) fn handle_cursor_moved_event(&mut self, x: f64, y: f64, is_paused: bool) {
        self.last_cursor_pos = (x, y);
        let hovered =
            self.hud_overlay
                .handle_runtime_pointer_moved(&self.core.world, x, y, is_paused);
        let scale = self.window.scale_factor().max(1e-4) as f32;
        if self.platform_state().active_xr_plane.is_some() {
            let ray = self.camera_xr_ray();
            let _ = self.dispatch_xr_ray(&ray, None);
        }
        let pressed_ent = self.hud_overlay.unified_ui().pressed_entity();
        ae_app::simulation_host::ui::handle_live_pointer_drag_controls(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            pressed_ent,
            [x as f32 / scale, y as f32 / scale],
            pressed_ent.is_some(),
        );
        self.sim.ui_runtime.interaction.update_drag_pointer(
            &self.core.world,
            LocalPlayerId(0),
            [x as f32 / scale, y as f32 / scale],
            hovered,
            &mut self.sim.ui_runtime.feedback_queue,
        );
        let cursor_spec = self
            .hud_overlay
            .unified_ui()
            .effective_cursor_spec(&self.core.world);
        let (_, custom_slot) = resolve_runtime_cursor_icon(&cursor_spec);
        let custom_cursor = custom_slot.and_then(|slot| self.custom_cursors.get(&slot));
        let applied_custom =
            ae_app::ui_cursor::apply_window_cursor(&self.window, &cursor_spec, custom_cursor)
                .1
                .filter(|s| *s != 0 && custom_cursor.is_some());
        self.active_custom_cursor_slot = applied_custom;
        if !self.is_cursor_grabbed {
            let show_os = self.sim.ui_runtime.interaction.cursor_visible()
                && !custom_slot.is_some_and(|s| s != 0 && custom_cursor.is_none());
            self.window.set_cursor_visible(show_os);
        }
        self.core.input.process_cursor_moved(x, y);
    }

    /// Routes touch/stylus contacts through stylus telemetry, multi-touch gesture recognition,
    /// overlay DOM touch events, and gameplay touch fallback.
    pub(crate) fn handle_touch_event(&mut self, touch: Touch, is_paused: bool) {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor();
        self.core
            .input
            .set_touch_viewport(size.width, size.height, scale);
        self.hud_overlay
            .unified_ui_mut()
            .record_stylus(to_stylus_input_state(&touch));
        self.sim.ui_runtime.interaction.process_touch(
            to_gesture_touch_phase(touch.phase),
            touch.id,
            [touch.location.x as f32, touch.location.y as f32],
        );
        let consumed_ui = self
            .hud_overlay
            .handle_runtime_touch_event(
                &self.core.world,
                to_overlay_touch_phase(touch.phase),
                touch.id,
                touch.location.x,
                touch.location.y,
                is_paused,
            )
            .is_some();
        // Always update device tracker & mask UI-captured contacts so pressing mobile HUD buttons
        // updates `[action:]` prompts without triggering the invisible virtual dual-thumb stick.
        self.core
            .input
            .process_touch_event_with_ui_hit(touch, consumed_ui);
    }

    /// Normalizes mouse wheel deltas into `InputManager` and active Play `UiScrollView`s.
    pub(crate) fn handle_mouse_wheel_event(&mut self, delta: MouseScrollDelta) {
        let (dx, dy) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (x, y),
            MouseScrollDelta::PixelDelta(pos) => (pos.x as f32 * 0.02, pos.y as f32 * 0.02),
        };
        if !self.sim.state_manager.is_paused() {
            let hovered = self.hud_overlay.unified_ui().hovered_entity();
            ae_app::simulation_host::ui::apply_mouse_wheel_to_scrollviews(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                dx,
                dy,
                hovered,
            );
        }
        self.core.input.process_mouse_wheel(dx, dy);
    }

    /// Routes mouse button events through runtime UI DOM dispatch, drag-and-drop initiation/drop,
    /// pointer-lock grab requests, and gameplay `InputManager`.
    pub(crate) fn handle_mouse_input_event(
        &mut self,
        state: ElementState,
        button: MouseButton,
        is_paused: bool,
    ) {
        let button_idx = match button {
            MouseButton::Left => Some(0_u8),
            MouseButton::Right => Some(1_u8),
            MouseButton::Middle => Some(2_u8),
            _ => None,
        };
        let ui_hit_entity = button_idx.and_then(|idx| {
            self.hud_overlay.handle_runtime_mouse_button(
                &self.core.world,
                self.last_cursor_pos.0,
                self.last_cursor_pos.1,
                idx,
                state == ElementState::Pressed,
                is_paused,
            )
        });
        if button == MouseButton::Left && !is_paused {
            let scale = self.window.scale_factor().max(1e-4) as f32;
            let logical = [
                self.last_cursor_pos.0 as f32 / scale,
                self.last_cursor_pos.1 as f32 / scale,
            ];
            ae_app::simulation_host::ui::handle_pointer_drag_and_drop(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                LocalPlayerId(0),
                state == ElementState::Pressed,
                ui_hit_entity,
                logical,
            );
        }
        if button == MouseButton::Left
            && !is_paused
            && !self.is_cursor_grabbed
            && let Some(edge) = self
                .platform_state
                .update_xr_press_state(state == ElementState::Pressed)
        {
            let ray = self.camera_xr_ray();
            let _ = self.dispatch_xr_ray(&ray, Some(edge));
        }
        let ui_hit = ui_hit_entity.is_some();
        if button == MouseButton::Left
            && state == ElementState::Pressed
            && !ui_hit
            && !self.is_cursor_grabbed
            && self
                .sim
                .camera_wants_cursor_lock(&self.core.world, self.world_info.is_2d)
            && !is_paused
        {
            self.set_cursor_grab(true);
        }
        if !ui_hit {
            self.core.input.process_mouse_button_event(button, state);
        }
    }
}
