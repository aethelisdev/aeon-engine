// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Window and Platform Input Event Arbitration Subsystem.

use crate::session::EditorSession;
use ae_core::modules::EngineMode;
use ae_editor_ui::ui::EngineUiAction;
use ae_input::{ElementState, KeyCode, MouseButton};
use winit::event::{KeyEvent, MouseScrollDelta, WindowEvent};
use winit::keyboard::PhysicalKey;

/// Logical UI scroll pixels per discrete mouse wheel notch (matches `irisui-winit` line step).
pub const LOGICAL_PIXELS_PER_SCROLL_NOTCH: f32 = 32.0;

/// Represents which subsystem currently holds exclusive pointer capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerCapture {
    /// No subsystem currently holds exclusive pointer capture.
    #[default]
    None,
    /// UI overlay holds pointer capture (slider, scrollbar, floating window).
    Ui(MouseButton),
    /// 3D viewport canvas holds pointer capture (camera orbit or gizmo drag).
    Viewport(MouseButton),
}

/// Coordinates platform window event routing between UI panels and 3D viewport interactions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputArbiter {
    pointer_capture: PointerCapture,
}

impl InputArbiter {
    /// Creates a new `InputArbiter` with no active pointer capture.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pointer_capture: PointerCapture::None,
        }
    }

    /// Returns the currently active pointer capture state.
    #[must_use]
    pub fn pointer_capture(&self) -> PointerCapture {
        self.pointer_capture
    }

    /// Explicitly resets pointer capture to [`PointerCapture::None`].
    pub fn reset_pointer_capture(&mut self) {
        self.pointer_capture = PointerCapture::None;
    }

    /// Dispatches an incoming Winit window event to the appropriate editor subsystem.
    pub fn dispatch(&mut self, session: &mut EditorSession, event: &WindowEvent) {
        let ui_dispatched_pointer = !matches!(self.pointer_capture, PointerCapture::Viewport(_))
            && matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            );
        let consumed = self.determine_ui_consumption(session, event);
        if ui_dispatched_pointer {
            // `Workbench::handle_event` resets the OS cursor via `outcome.cursor.unwrap_or(Default)`
            // on uncaptured pointer events; reconcile our cache before `sync_viewport_cursor`.
            session.window.last_viewport_cursor = if consumed {
                None
            } else {
                Some(winit::window::CursorIcon::Default)
            };
        }

        match event {
            WindowEvent::Resized(physical_size) => session.resize(*physical_size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if session.window.mode == EngineMode::Play {
                    let vp = session.render.render_state.last_viewport_rect;
                    session.sim.ui_runtime.sync_viewport_and_dpi(
                        ae_plugin_api::UiRect::new(vp.min_x, vp.min_y, vp.max_x, vp.max_y),
                        *scale_factor as f32,
                    );
                }
            }
            _ => self.dispatch_shared_input(session, event, consumed, false),
        }
        session.sync_viewport_cursor(true);
    }

    /// Dispatches input events arriving from a detached OS `Viewport` window into the shared
    /// camera/picking/input pipeline without consulting the main window's UI hit-test state.
    pub fn dispatch_detached_viewport(
        &mut self,
        session: &mut EditorSession,
        event: &WindowEvent,
        ui_consumed: bool,
    ) {
        let effective_consumed = if matches!(self.pointer_capture, PointerCapture::Viewport(_))
            && matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            ) {
            false
        } else {
            ui_consumed
        };
        self.dispatch_shared_input(session, event, effective_consumed, true);
    }

    fn dispatch_shared_input(
        &mut self,
        session: &mut EditorSession,
        event: &WindowEvent,
        consumed: bool,
        from_detached_viewport: bool,
    ) {
        match event {
            WindowEvent::Ime(ime) => {
                if session.window.mode == EngineMode::Play {
                    let mapped = match ime {
                        winit::event::Ime::Enabled => ae_app::UiImeEvent::Enabled,
                        winit::event::Ime::Preedit(text, cursor_bytes) => {
                            ae_app::UiImeEvent::Preedit {
                                text: text.clone(),
                                cursor_bytes: *cursor_bytes,
                            }
                        }
                        winit::event::Ime::Commit(text) => ae_app::UiImeEvent::Commit(text.clone()),
                        winit::event::Ime::Disabled => ae_app::UiImeEvent::Disabled,
                    };
                    session.sim.ui_runtime.push_ime_event(mapped);
                }
            }
            WindowEvent::KeyboardInput {
                event: key_event, ..
            } => {
                self.handle_keyboard_input_inner(
                    session,
                    key_event,
                    consumed,
                    from_detached_viewport,
                );
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.handle_mouse_wheel_inner(session, delta, consumed, from_detached_viewport);
            }
            WindowEvent::Touch(touch) => {
                if !consumed && session.window.mode == EngineMode::Play {
                    session.handle_play_touch_event(*touch);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.handle_mouse_input_inner(
                    session,
                    *button,
                    *state,
                    consumed,
                    from_detached_viewport,
                );
            }
            WindowEvent::CursorMoved { position, .. } => {
                session
                    .core
                    .input
                    .process_cursor_moved(position.x, position.y);
                if !consumed || matches!(self.pointer_capture, PointerCapture::Viewport(_)) {
                    session.handle_cursor_moved();
                }
            }
            WindowEvent::Focused(focused) => {
                if !*focused {
                    self.pointer_capture = PointerCapture::None;
                }
                session.handle_focus_change(*focused);
            }
            _ => {}
        }
    }

    fn determine_ui_consumption(&self, session: &mut EditorSession, event: &WindowEvent) -> bool {
        if matches!(self.pointer_capture, PointerCapture::Viewport(_)) {
            return false;
        }

        let zoom = session.ui.scale_factor();
        session.window.winit_state.set_scale_factor(zoom as f64);
        let Some(ui_event) = session.window.winit_state.on_window_event(event) else {
            return false;
        };

        if session.window.mode == EngineMode::Play
            && session.window.is_cursor_grabbed
            && matches!(
                event,
                WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. }
            )
        {
            return false;
        }

        Self::dispatch_ui_hit_test(session, &ui_event)
    }

    fn dispatch_ui_hit_test(
        session: &mut EditorSession,
        ui_event: &irisui::prelude::UiEvent,
    ) -> bool {
        session.ui.handle_ui_event(&session.window.window, ui_event)
    }

    /// Dispatches a translated or synthetic [`irisui::prelude::UiEvent`] through UI hit-testing
    /// and forwards unconsumed viewport pointer, scroll, look-drag, and gizmo interactions through
    /// the unified [`InputArbiter`] state machine.
    pub fn dispatch_ui_event(
        session: &mut EditorSession,
        ui_event: &irisui::prelude::UiEvent,
    ) -> bool {
        let mut arbiter = std::mem::take(&mut session.window.input_arbiter);
        let consumed = arbiter.dispatch_synthetic_ui_event(session, ui_event);
        session.window.input_arbiter = arbiter;
        consumed
    }

    fn dispatch_synthetic_ui_event(
        &mut self,
        session: &mut EditorSession,
        ui_event: &irisui::prelude::UiEvent,
    ) -> bool {
        let capture_viewport = matches!(self.pointer_capture, PointerCapture::Viewport(_));
        let consumed = if capture_viewport {
            false
        } else {
            session.ui.handle_ui_event(&session.window.window, ui_event)
        };
        let zoom = session.ui.scale_factor().max(0.1) as f64;

        match ui_event {
            irisui::prelude::UiEvent::MouseMove { point } => {
                let phys_x = point.x as f64 * zoom;
                let phys_y = point.y as f64 * zoom;
                let (prev_x, prev_y) = session.core.input.cursor_pos();
                session.core.input.process_cursor_moved(phys_x, phys_y);

                if session.editor.viewport_camera_look_active
                    || (session.window.mode == EngineMode::Play
                        && session.window.is_cursor_grabbed
                        && !session.sim.state_manager.is_paused()
                        && !session.render.is_2d())
                {
                    let dx = (phys_x - prev_x) as f32;
                    let dy = (phys_y - prev_y) as f32;
                    if dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0) {
                        session.core.input.add_mouse_delta(dx, dy);
                    }
                }
                if !consumed || capture_viewport {
                    session.handle_cursor_moved();
                }
            }
            irisui::prelude::UiEvent::MouseDown { point, button } => {
                session
                    .core
                    .input
                    .process_cursor_moved(point.x as f64 * zoom, point.y as f64 * zoom);
                let winit_btn = Self::to_winit_mouse_button(*button);
                self.handle_mouse_input(session, winit_btn, ElementState::Pressed, consumed);
            }
            irisui::prelude::UiEvent::MouseUp { point, button } => {
                session
                    .core
                    .input
                    .process_cursor_moved(point.x as f64 * zoom, point.y as f64 * zoom);
                let winit_btn = Self::to_winit_mouse_button(*button);
                self.handle_mouse_input(session, winit_btn, ElementState::Released, consumed);
            }
            irisui::prelude::UiEvent::MouseScroll {
                delta_x,
                delta_y,
                point,
            } => {
                session
                    .core
                    .input
                    .process_cursor_moved(point.x as f64 * zoom, point.y as f64 * zoom);
                if !consumed && !matches!(self.pointer_capture, PointerCapture::Ui(_)) {
                    let notches_x = Self::logical_pixels_to_wheel_notches(*delta_x);
                    let notches_y = Self::logical_pixels_to_wheel_notches(*delta_y);
                    session.core.input.process_mouse_wheel(notches_x, notches_y);
                    if session.window.mode == EngineMode::Play
                        && !session.sim.is_simulation_paused()
                    {
                        ae_app::simulation_host::ui::apply_mouse_wheel_to_scrollviews(
                            &mut session.core.world,
                            &mut session.sim.ui_runtime,
                            notches_x,
                            notches_y,
                            session.runtime_ui_pass.hovered_entity(),
                        );
                    }
                    if session.window.mode == EngineMode::Play || !session.ui.wants_pointer_input()
                    {
                        session.handle_mouse_scroll(notches_y);
                    }
                }
            }
            _ => {}
        }

        consumed
    }

    #[inline]
    const fn to_winit_mouse_button(btn: irisui::core::MouseButton) -> MouseButton {
        match btn {
            irisui::core::MouseButton::Left => MouseButton::Left,
            irisui::core::MouseButton::Right => MouseButton::Right,
            irisui::core::MouseButton::Middle => MouseButton::Middle,
            irisui::core::MouseButton::Other(code) => MouseButton::Other(code),
        }
    }

    fn handle_keyboard_input_inner(
        &mut self,
        session: &mut EditorSession,
        key_event: &KeyEvent,
        consumed: bool,
        from_detached_viewport: bool,
    ) {
        let PhysicalKey::Code(key) = key_event.physical_key else {
            return;
        };
        let state = key_event.state;

        if key == KeyCode::Escape
            && state == ElementState::Pressed
            && session.window.mode == EngineMode::Play
        {
            session.sim.ui_runtime.interaction.cancel_drag(
                ae_ui::flow::LocalPlayerId(0),
                ae_ui::flow::UiDragCancelReason::EscapeOrCancel,
                &mut session.sim.ui_runtime.feedback_queue,
            );
        }

        let mut transitioned = false;
        if let Some(next_mode) =
            Self::mode_transition_for_key(session.window.mode, key, state, key_event.repeat)
        {
            self.pointer_capture = PointerCapture::None;
            session.process_ui_actions(vec![EngineUiAction::ChangeMode(next_mode)]);
            transitioned = true;
        }

        if !consumed
            && (from_detached_viewport
                || key == KeyCode::Escape
                || session.window.mode == EngineMode::Play
                || !session.ui.wants_keyboard_input())
        {
            if !transitioned && session.handle_line_edit_key(key, state) {
                return;
            }
            session.core.input.process_key_event(key, state);
            if session.window.mode == EngineMode::Play && state == ElementState::Pressed {
                if ae_app::simulation_host::ui::capture_listening_keybinds(
                    &mut session.core.world,
                    &mut session.sim.ui_runtime,
                    key,
                ) {
                    return;
                }
                if session
                    .sim
                    .ui_runtime
                    .interaction
                    .active_text_entity
                    .is_some()
                {
                    let mods = ae_app::simulation_host::ui::shortcut_modifiers_from_input(
                        &session.core.input,
                    );
                    let ctrl_or_cmd = (mods.0
                        & (ae_ui::core::UiShortcutModifiers::CTRL.0
                            | ae_ui::core::UiShortcutModifiers::META.0))
                        != 0;
                    let shift = (mods.0 & ae_ui::core::UiShortcutModifiers::SHIFT.0) != 0;
                    let text_cmd = ae_app::simulation_host::ui::map_key_to_text_command(
                        key,
                        shift,
                        ctrl_or_cmd,
                    )
                    .or_else(|| {
                        (!ctrl_or_cmd)
                            .then_some(key_event.text.as_deref())
                            .flatten()
                            .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                            .map(|s| {
                                ae_ui::core::text_edit::UiTextInputCommand::InsertText(s.to_owned())
                            })
                    });
                    if let Some(cmd) = text_cmd {
                        let _ = session.sim.ui_runtime.interaction.dispatch_text_command(
                            &mut session.core.world,
                            cmd,
                            &mut session.ui_platform.clipboard,
                            &mut session.sim.ui_runtime.feedback_queue,
                        );
                        return;
                    }
                }
                let _ = session.sim.ui_runtime.dispatch_shortcut_key(
                    &mut session.core.world,
                    &session.runtime_ui_pass,
                    &session.core.input,
                    0,
                    key as u32,
                );
            }
        }
    }

    /// Normalizes a native Winit [`MouseScrollDelta`] into discrete wheel-notch units,
    /// scaling high-precision [`MouseScrollDelta::PixelDelta`] consistently across DPI scales.
    ///
    /// Non-finite components safely sanitize to `0.0`.
    #[must_use]
    pub fn normalize_wheel_notches(delta: &MouseScrollDelta, scale_factor: f32) -> (f32, f32) {
        let safe_scale = if scale_factor.is_finite() && scale_factor >= 0.1 {
            scale_factor as f64
        } else {
            1.0
        };
        let px_per_notch = (LOGICAL_PIXELS_PER_SCROLL_NOTCH as f64) * safe_scale;
        let sanitize = |v: f32| if v.is_finite() { v } else { 0.0 };
        match delta {
            MouseScrollDelta::LineDelta(x, y) => (sanitize(*x), sanitize(*y)),
            MouseScrollDelta::PixelDelta(pos) => (
                sanitize((pos.x / px_per_notch) as f32),
                sanitize((pos.y / px_per_notch) as f32),
            ),
        }
    }

    /// Converts logical pixel scroll delta from synthetic [`irisui::prelude::UiEvent::MouseScroll`]
    /// into normalized wheel-notch units (`0.0` for non-finite values).
    #[must_use]
    pub fn logical_pixels_to_wheel_notches(delta_px: f32) -> f32 {
        if delta_px.is_finite() {
            delta_px / LOGICAL_PIXELS_PER_SCROLL_NOTCH
        } else {
            0.0
        }
    }

    fn handle_mouse_wheel_inner(
        &self,
        session: &mut EditorSession,
        delta: &MouseScrollDelta,
        consumed: bool,
        from_detached_viewport: bool,
    ) {
        if consumed || matches!(self.pointer_capture, PointerCapture::Ui(_)) {
            return;
        }

        let (dx, dy) = Self::normalize_wheel_notches(delta, session.ui.scale_factor());
        session.core.input.process_mouse_wheel(dx, dy);

        if session.window.mode == EngineMode::Play && !session.sim.is_simulation_paused() {
            ae_app::simulation_host::ui::apply_mouse_wheel_to_scrollviews(
                &mut session.core.world,
                &mut session.sim.ui_runtime,
                dx,
                dy,
                session.runtime_ui_pass.hovered_entity(),
            );
        }
        if from_detached_viewport
            || session.window.mode == EngineMode::Play
            || !session.ui.wants_pointer_input()
        {
            session.handle_mouse_scroll(dy);
        }
    }

    fn handle_mouse_input(
        &mut self,
        session: &mut EditorSession,
        button: MouseButton,
        state: ElementState,
        consumed: bool,
    ) {
        self.handle_mouse_input_inner(session, button, state, consumed, false);
    }

    fn handle_mouse_input_inner(
        &mut self,
        session: &mut EditorSession,
        button: MouseButton,
        state: ElementState,
        consumed: bool,
        from_detached_viewport: bool,
    ) {
        match state {
            ElementState::Pressed => {
                if consumed {
                    self.pointer_capture = PointerCapture::Ui(button);
                    Self::clear_editor_pressed_state(session, button);
                } else {
                    let should_handle = if from_detached_viewport {
                        true
                    } else if session.window.mode == EngineMode::Play {
                        session.window.is_cursor_grabbed || !session.ui.wants_pointer_input()
                    } else {
                        !session.ui.wants_pointer_input()
                    };

                    if should_handle {
                        self.pointer_capture = PointerCapture::Viewport(button);
                        session.handle_mouse_click(button, state);
                    } else {
                        self.pointer_capture = PointerCapture::None;
                        Self::clear_editor_pressed_state(session, button);
                    }
                }
            }
            ElementState::Released => match self.pointer_capture {
                PointerCapture::Viewport(captured_button) => {
                    session.handle_mouse_click(button, state);
                    if button == captured_button {
                        self.pointer_capture = PointerCapture::None;
                    }
                }
                PointerCapture::Ui(captured_button) => {
                    Self::clear_editor_pressed_state(session, button);
                    if button == captured_button {
                        self.pointer_capture = PointerCapture::None;
                    }
                }
                PointerCapture::None => {
                    Self::clear_editor_pressed_state(session, button);
                    let should_handle = if from_detached_viewport {
                        true
                    } else if session.window.mode == EngineMode::Play {
                        session.window.is_cursor_grabbed || !session.ui.wants_pointer_input()
                    } else {
                        !session.ui.wants_pointer_input()
                    };
                    if should_handle {
                        session.handle_mouse_click(button, state);
                    }
                }
            },
        }
    }

    /// Computes whether a non-repeating key press triggers an Edit ↔ Play mode transition.
    #[must_use]
    pub fn mode_transition_for_key(
        current_mode: EngineMode,
        key: KeyCode,
        state: ElementState,
        is_repeat: bool,
    ) -> Option<EngineMode> {
        if is_repeat || state != ElementState::Pressed {
            return None;
        }
        match key {
            KeyCode::F5 => Some(if current_mode == EngineMode::Play {
                EngineMode::Edit
            } else {
                EngineMode::Play
            }),
            KeyCode::Escape if current_mode == EngineMode::Play => Some(EngineMode::Edit),
            _ => None,
        }
    }

    fn clear_editor_pressed_state(session: &mut EditorSession, button: MouseButton) {
        if button == MouseButton::Right {
            session.editor.viewport_camera_look_active = false;
        }
        if button == MouseButton::Middle
            || (button == MouseButton::Left
                && session.editor.gizmo_mode == ae_gizmos::GizmoMode::Pan)
        {
            session.editor.viewport_camera_pan_active = false;
        }
    }
}

impl EditorSession {
    /// Dispatches and arbitrates incoming window events via [`InputArbiter`].
    pub fn process_window_event(&mut self, event: &WindowEvent) {
        self.screen_reader.process_event(&self.window.window, event);
        let mut arbiter = std::mem::take(&mut self.window.input_arbiter);
        arbiter.dispatch(self, event);
        self.window.input_arbiter = arbiter;
    }

    /// Dispatches input events arriving from a detached OS `Viewport` window into the shared
    /// camera, picking, gizmo, and keyboard input pipeline.
    pub fn process_detached_viewport_event(&mut self, event: &WindowEvent, ui_consumed: bool) {
        let mut arbiter = std::mem::take(&mut self.window.input_arbiter);
        arbiter.dispatch_detached_viewport(self, event, ui_consumed);
        self.window.input_arbiter = arbiter;
    }
}
