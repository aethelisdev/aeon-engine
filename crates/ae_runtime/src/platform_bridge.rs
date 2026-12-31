// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone runtime platform bridge uniting `winit::event::Ime`, fractional DPI resize tracking,
//! Android `content_rect()` / soft-keyboard shifting, multi-window HUD surface isolation, and
//! XR `WorldSpace` ray-plane projection (`U4.4b`).

use ae_app::{
    PlatformContentRect, PlatformDisplayState, PlatformUiProfile, UiMultiWindowSurfaceRegistry,
};
use ae_plugin_api::UiRect;
use ae_ui::core::UiImeEvent;
use ae_ui::flow::events::{
    WorldSpaceCanvasPlane, WorldSpaceRay, WorldSpaceRayHit, project_world_ray_to_canvas_px,
};
use winit::event::Ime;

/// Converts a platform `winit::event::Ime` notification into headless [`UiImeEvent`].
#[must_use]
pub fn map_winit_ime(event: Ime) -> UiImeEvent {
    match event {
        Ime::Enabled => UiImeEvent::Enabled,
        Ime::Preedit(text, cursor_bytes) => UiImeEvent::Preedit { text, cursor_bytes },
        Ime::Commit(text) => UiImeEvent::Commit(text),
        Ime::Disabled => UiImeEvent::Disabled,
    }
}

/// Cohesive platform UI bridge owned by [`crate::app::RuntimeSession`].
#[derive(Debug, Clone)]
pub struct RuntimePlatformState {
    /// Active display metrics, safe-area insets, hinge split, and soft-keyboard state.
    pub display: PlatformDisplayState,
    /// Per-window surface registry isolating secondary HUD windows and monitors.
    pub windows: UiMultiWindowSurfaceRegistry,
    /// Pending IME lifecycle events awaiting consumption by focused runtime text inputs.
    pub pending_ime: Vec<UiImeEvent>,
    /// Indicates whether the OS IME composition channel is currently active.
    pub ime_enabled: bool,
    /// Optional active XR `WorldSpace` canvas plane receiving controller/hand rays.
    pub active_xr_plane: Option<WorldSpaceCanvasPlane>,
    /// Tracks whether the primary XR trigger/pointer button is currently pressed.
    pub xr_primary_pressed: bool,
}

impl Default for RuntimePlatformState {
    fn default() -> Self {
        Self::new(PlatformUiProfile::Desktop, [1280, 720], 1.0)
    }
}

impl RuntimePlatformState {
    /// Constructs platform UI tracking state for `profile`, initial surface size, and DPI factor.
    #[must_use]
    pub fn new(profile: PlatformUiProfile, physical_size: [u32; 2], scale_factor: f32) -> Self {
        Self {
            display: PlatformDisplayState::new(profile, physical_size, scale_factor),
            windows: UiMultiWindowSurfaceRegistry::new(),
            pending_ime: Vec::new(),
            ime_enabled: false,
            active_xr_plane: None,
            xr_primary_pressed: false,
        }
    }

    /// Constructs platform UI tracking state for `profile`, applies default foldable hinge
    /// metrics when `profile == Foldable`, and registers the primary window surface.
    #[must_use]
    pub fn new_for_window(
        profile: PlatformUiProfile,
        window_id: u64,
        physical_size: [u32; 2],
        scale_factor: f32,
    ) -> Self {
        let mut state = Self::new(profile, physical_size, scale_factor);
        if profile == PlatformUiProfile::Foldable {
            let log_w = (physical_size[0] as f32 / scale_factor).max(64.0);
            let log_h = (physical_size[1] as f32 / scale_factor).max(64.0);
            let mid_x = log_w * 0.5;
            state.display.foldable_hinge = Some(ae_app::platform_display::FoldableHingeRegion {
                rect: UiRect::new(mid_x - 16.0, 0.0, mid_x + 16.0, log_h),
                vertical: true,
                occluding: true,
            });
        }
        state.handle_window_resize(window_id, physical_size, f64::from(scale_factor));
        state
    }

    /// Updates primary display metrics and records the window inside [`Self::windows`].
    pub fn handle_window_resize(
        &mut self,
        window_id: u64,
        physical_size: [u32; 2],
        scale_factor: f64,
    ) {
        let scale = scale_factor as f32;
        self.display.update_metrics(physical_size, scale);
        self.windows.upsert(
            window_id,
            physical_size,
            scale,
            self.display.effective_safe_area(),
        );
    }

    /// Updates fractional DPI scaling after monitor migration and returns the new logical size.
    pub fn handle_scale_factor_changed(&mut self, window_id: u64, scale_factor: f64) -> [f32; 2] {
        let scale = scale_factor as f32;
        self.display
            .update_metrics(self.display.physical_size, scale);
        self.windows.upsert(
            window_id,
            self.display.physical_size,
            scale,
            self.display.effective_safe_area(),
        );
        self.display.logical_size()
    }

    /// Applies OS usable bounds (such as Android `content_rect()`) in physical pixels.
    pub fn apply_content_rect(&mut self, rect: PlatformContentRect) {
        self.display.set_os_content_rect(Some(rect));
    }

    /// Translates and buffers a `winit::event::Ime` event while updating [`Self::ime_enabled`].
    pub fn handle_winit_ime(&mut self, event: Ime) {
        let mapped = map_winit_ime(event);
        match mapped {
            UiImeEvent::Enabled => self.ime_enabled = true,
            UiImeEvent::Disabled => self.ime_enabled = false,
            UiImeEvent::Preedit { .. } | UiImeEvent::Commit(_) => {}
        }
        self.pending_ime.push(mapped);
    }

    /// Drains buffered IME events in FIFO order.
    pub fn drain_ime_events(&mut self) -> impl Iterator<Item = UiImeEvent> + '_ {
        self.pending_ime.drain(..)
    }

    /// Updates soft-keyboard visibility and returns the vertical shift keeping `focused_rect` clear.
    pub fn update_text_input_focus(
        &mut self,
        focused: bool,
        focused_rect: UiRect,
        keyboard_height_px: f32,
        margin_px: f32,
    ) -> f32 {
        let on_screen_keyboard =
            focused && matches!(self.display.profile, PlatformUiProfile::AndroidMobile);
        self.display
            .set_soft_keyboard(on_screen_keyboard, keyboard_height_px);
        self.display
            .focused_input_viewport_shift(focused_rect, margin_px)
    }

    /// Assigns or clears the active XR `WorldSpace` canvas plane receiving pointer rays.
    pub fn set_xr_plane(&mut self, plane: Option<WorldSpaceCanvasPlane>) {
        self.active_xr_plane = plane;
        if self.active_xr_plane.is_none() {
            self.xr_primary_pressed = false;
        }
    }

    /// Transitions [`Self::xr_primary_pressed`] and returns `Some(true)` on press,
    /// `Some(false)` on release, or `None` when unchanged or when no XR plane is bound.
    pub fn update_xr_press_state(&mut self, pressed: bool) -> Option<bool> {
        if self.active_xr_plane.is_none() || self.xr_primary_pressed == pressed {
            return None;
        }
        self.xr_primary_pressed = pressed;
        Some(pressed)
    }

    /// Projects a 3D XR controller or hand ray against [`Self::active_xr_plane`] by delegating
    /// directly to [`project_world_ray_to_canvas_px`].
    #[must_use]
    pub fn project_xr_ray(&self, ray: &WorldSpaceRay) -> Option<WorldSpaceRayHit> {
        let plane = self.active_xr_plane.as_ref()?;
        project_world_ray_to_canvas_px(ray, plane)
    }

    /// Synchronizes OS IME window allowance/cursor area, soft-keyboard shift, and scroll views
    /// for the currently focused `UiTextInput` entity (if any).
    pub fn sync_text_input_ime_and_viewport(
        &mut self,
        window: &winit::window::Window,
        world: &mut ae_ecs::World,
        ui_runtime: &mut ae_app::simulation_host::ui::UiRuntimeState,
    ) -> bool {
        let focus_ent = ui_runtime
            .focus
            .focused_entity(ae_ui::flow::LocalPlayerId(0));
        let text_focus = focus_ent.filter(|&e| world.has::<ae_plugin_api::UiTextInput>(e));
        let focus_rect = text_focus
            .and_then(|e| ui_runtime.layout.get(e).map(|n| n.rect))
            .unwrap_or_else(|| UiRect::new(0.0, 0.0, 0.0, 0.0));
        window.set_ime_allowed(text_focus.is_some());
        if text_focus.is_some() && focus_rect.width() > 0.0 && focus_rect.height() > 0.0 {
            let sc = f64::from(window.scale_factor().max(1e-4) as f32);
            window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(
                    f64::from(focus_rect.min_x) / sc,
                    f64::from(focus_rect.min_y) / sc,
                ),
                winit::dpi::LogicalSize::new(
                    f64::from(focus_rect.width()) / sc,
                    f64::from(focus_rect.height()) / sc,
                ),
            );
        }
        let was_kbd = self.display.soft_keyboard_open;
        let shift = self.update_text_input_focus(text_focus.is_some(), focus_rect, 320.0, 12.0);
        if shift > 0.0
            && let Some(ent) = text_focus
            && let Ok(p) = world.inspect::<ae_plugin_api::Parent, _>(ent, |p| p.0)
        {
            ae_app::simulation_host::ui::apply_mouse_wheel_to_scrollviews(
                world,
                ui_runtime,
                0.0,
                -(shift / 48.0),
                Some(p),
            );
        }
        was_kbd != self.display.soft_keyboard_open
    }

    /// Reads the live Android `content_rect()` bounds directly into [`Self::display`].
    #[cfg(target_os = "android")]
    pub fn sync_from_android_app(&mut self, android_app: &android_activity::AndroidApp) {
        let r = android_app.content_rect();
        self.apply_content_rect(PlatformContentRect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        });
    }
}

/// Converts a `winit` touch phase into an overlay touch phase for HUD dispatching.
#[inline]
#[must_use]
pub const fn to_overlay_touch_phase(phase: winit::event::TouchPhase) -> ae_ui::OverlayTouchPhase {
    match phase {
        winit::event::TouchPhase::Started => ae_ui::OverlayTouchPhase::Started,
        winit::event::TouchPhase::Moved => ae_ui::OverlayTouchPhase::Moved,
        winit::event::TouchPhase::Ended => ae_ui::OverlayTouchPhase::Ended,
        winit::event::TouchPhase::Cancelled => ae_ui::OverlayTouchPhase::Cancelled,
    }
}

/// Converts a `winit` touch phase into a `MultiTouchGestureRecognizer` contact phase.
#[inline]
#[must_use]
pub const fn to_gesture_touch_phase(phase: winit::event::TouchPhase) -> ae_ui::flow::UiTouchPhase {
    match phase {
        winit::event::TouchPhase::Started => ae_ui::flow::UiTouchPhase::Down,
        winit::event::TouchPhase::Moved => ae_ui::flow::UiTouchPhase::Move,
        winit::event::TouchPhase::Ended => ae_ui::flow::UiTouchPhase::Up,
        winit::event::TouchPhase::Cancelled => ae_ui::flow::UiTouchPhase::Cancel,
    }
}

/// Converts a `winit::event::Touch` sample (including normalized or calibrated stylus force)
/// into a sanitized [`ae_ui::core::StylusInputState`].
///
/// When hardware force metadata is present, classifies the contact as
/// [`ae_ui::core::StylusPointerKind::PenTip`]; otherwise reports `Touch` with full contact
/// pressure (`1.0` for `Started`/`Moved`, `0.0` for `Ended`/`Cancelled`).
pub use ae_app::ui_cursor::{
    map_ui_cursor_icon, resolve_runtime_cursor_icon, to_stylus_input_state,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_android_content_rect_ime_keyboard_dpi_and_xr_bridge() {
        let mut platform =
            RuntimePlatformState::new(PlatformUiProfile::AndroidMobile, [1080, 2400], 1.5);
        platform.handle_window_resize(42, [1080, 2400], 1.5);
        platform.apply_content_rect(PlatformContentRect {
            left: 0,
            top: 90,
            right: 1080,
            bottom: 2340,
        });
        assert!((platform.display.effective_safe_area().top - 60.0).abs() < 1e-4);

        // Simulate winit IME composition lifecycle.
        platform.handle_winit_ime(Ime::Enabled);
        assert!(platform.ime_enabled);
        platform.handle_winit_ime(Ime::Preedit("にほ".to_string(), Some((0, 6))));
        platform.handle_winit_ime(Ime::Commit("日本".to_string()));
        platform.handle_winit_ime(Ime::Disabled);
        assert!(!platform.ime_enabled);
        let events: Vec<_> = platform.drain_ime_events().collect();
        assert_eq!(events.len(), 4);
        assert_eq!(events[2], UiImeEvent::Commit("日本".to_string()));

        // Focusing a low text input lifts viewport cleanly above the 500px keyboard.
        let shift = platform.update_text_input_focus(
            true,
            UiRect::new(20.0, 1180.0, 700.0, 1240.0),
            500.0,
            16.0,
        );
        assert!((shift - 156.0).abs() < 1e-4);
        assert_eq!(
            platform.update_text_input_focus(false, UiRect::new(0.0, 0.0, 0.0, 0.0), 500.0, 16.0),
            0.0
        );

        // Fractional DPI migration updates logical dimensions deterministically.
        let logical = platform.handle_scale_factor_changed(42, 1.25);
        assert!((logical[0] - 864.0).abs() < 1e-3);
        assert!((logical[1] - 1920.0).abs() < 1e-3);
        assert!(platform.windows.get(42).is_some());

        // XR WorldSpace ray projection (normal = right x down = [0, 0, -1] faces camera at origin).
        platform.active_xr_plane = Some(WorldSpaceCanvasPlane {
            top_left_world: [-1.0, 1.0, 2.0],
            right_axis: [1.0, 0.0, 0.0],
            down_axis: [0.0, -1.0, 0.0],
            canvas_size_px: [400.0, 400.0],
            pixels_per_unit: 200.0,
            double_sided: false,
        });
        let hit = platform
            .project_xr_ray(&WorldSpaceRay {
                origin: [0.0, 0.0, 0.0],
                direction: [0.0, 0.0, 1.0],
                max_distance: 10.0,
            })
            .expect("center XR ray hits plane");
        assert!((hit.canvas_px[0] - 200.0).abs() < 1e-3);
        assert!((hit.canvas_px[1] - 200.0).abs() < 1e-3);
        assert!(
            platform
                .project_xr_ray(&WorldSpaceRay {
                    origin: [0.0, 0.0, 0.0],
                    direction: [f32::NAN, 0.0, -1.0],
                    max_distance: 10.0,
                })
                .is_none()
        );
    }

    #[test]
    fn stylus_force_and_custom_cursor_resolution() {
        let touch_norm = winit::event::Touch {
            device_id: winit::event::DeviceId::dummy(),
            phase: winit::event::TouchPhase::Moved,
            location: winit::dpi::PhysicalPosition::new(10.0, 20.0),
            force: Some(winit::event::Force::Normalized(0.65)),
            id: 1,
        };
        let s = to_stylus_input_state(&touch_norm);
        assert_eq!(s.kind, ae_ui::core::StylusPointerKind::PenTip);
        assert!((s.pressure - 0.65).abs() < 1e-4);

        // Zero max_possible_force degrades cleanly to Touch contact pressure without NaN/Inf.
        let touch_bad_cal = winit::event::Touch {
            device_id: winit::event::DeviceId::dummy(),
            phase: winit::event::TouchPhase::Ended,
            location: winit::dpi::PhysicalPosition::new(10.0, 20.0),
            force: Some(winit::event::Force::Calibrated {
                force: 1.0,
                max_possible_force: 0.0,
                altitude_angle: None,
            }),
            id: 2,
        };
        let sb = to_stylus_input_state(&touch_bad_cal);
        assert_eq!(sb.kind, ae_ui::core::StylusPointerKind::Touch);
        assert_eq!(sb.pressure, 0.0);

        let custom = ae_ui::core::UiCustomCursorSpec::new(
            ae_ui::core::UiCursorShape::Custom(99),
            [4.0, 4.0],
        );
        let (icon, slot) = resolve_runtime_cursor_icon(&custom);
        assert_eq!(icon, winit::window::CursorIcon::Default);
        assert_eq!(slot, Some(99));
    }

    #[test]
    fn desktop_text_focus_never_shifts_viewport_for_soft_keyboard() {
        let mut desktop = RuntimePlatformState::new(PlatformUiProfile::Desktop, [1280, 720], 1.0);
        let bottom_input = UiRect::new(40.0, 620.0, 440.0, 660.0);
        let desktop_shift = desktop.update_text_input_focus(true, bottom_input, 320.0, 12.0);
        assert_eq!(desktop_shift, 0.0);
        assert!(!desktop.display.soft_keyboard_open);

        let mut android =
            RuntimePlatformState::new(PlatformUiProfile::AndroidMobile, [1280, 720], 1.0);
        let android_shift = android.update_text_input_focus(true, bottom_input, 320.0, 12.0);
        assert!(android_shift > 0.0);
        assert!(android.display.soft_keyboard_open);
    }

    #[test]
    fn xr_plane_press_transitions_emit_edges_and_reset_when_cleared() {
        let mut platform = RuntimePlatformState::new(PlatformUiProfile::Desktop, [1280, 720], 1.0);
        // Without a bound XR plane, press/release transitions safely return None.
        assert_eq!(platform.update_xr_press_state(true), None);
        assert!(!platform.xr_primary_pressed);

        platform.set_xr_plane(Some(WorldSpaceCanvasPlane {
            top_left_world: [-1.0, 0.5, -2.0],
            right_axis: [1.0, 0.0, 0.0],
            down_axis: [0.0, -1.0, 0.0],
            pixels_per_unit: 100.0,
            canvas_size_px: [200.0, 100.0],
            double_sided: true,
        }));
        assert_eq!(platform.update_xr_press_state(true), Some(true));
        assert_eq!(platform.update_xr_press_state(true), None);
        assert_eq!(platform.update_xr_press_state(false), Some(false));
        assert_eq!(platform.update_xr_press_state(true), Some(true));

        // Clearing the XR plane resets pressed state cleanly.
        platform.set_xr_plane(None);
        assert!(!platform.xr_primary_pressed);
        assert_eq!(platform.update_xr_press_state(false), None);
    }
}
