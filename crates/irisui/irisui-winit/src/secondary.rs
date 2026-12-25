// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Platform-independent secondary OS window descriptors, commands, and event routing contracts
//! enabling detached tool dialogs and tear-off dock panes to move outside the main window.

use irisui_core::dispatch::DispatchResult;
use irisui_core::tree::UiTree;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::window::WindowAttributes;

use crate::dispatch::dispatch_winit_event;
use crate::state::WinitState;

const MIN_VALID_EXTENT: f32 = 64.0;
const DEFAULT_WIDTH: f32 = 480.0;
const DEFAULT_HEIGHT: f32 = 360.0;

/// Stable application-defined identifier for a detached secondary OS window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecondaryWindowId(pub u64);

/// Visual window chrome strategy for a detached secondary OS window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowChromeMode {
    /// Borderless OS window (`decorations = false`) whose titlebar, controls, and resize
    /// borders are rendered and styled by the host application.
    #[default]
    CustomFrameless,
    /// Platform-native OS titlebar and window frame (`decorations = true`).
    NativeOs,
}

/// Creation descriptor for an independent secondary OS window (`winit::window::Window`).
#[derive(Debug, Clone, PartialEq)]
pub struct SecondaryWindowSpec {
    /// Unique identifier matching this window across open/close/focus commands.
    pub id: SecondaryWindowId,
    /// Native window title displayed in OS chrome and task switcher.
    pub title: String,
    /// Initial logical width in points (sanitized to `>= 64.0`).
    pub width: f32,
    /// Initial logical height in points (sanitized to `>= 64.0`).
    pub height: f32,
    /// Minimum logical width enforced by OS window manager.
    pub min_width: f32,
    /// Minimum logical height enforced by OS window manager.
    pub min_height: f32,
    /// Allows interactive resizing when `true`.
    pub resizable: bool,
    /// Opens maximized when `true`.
    pub maximized: bool,
    /// Selects custom application-drawn frameless chrome (default) or native OS chrome.
    pub chrome: WindowChromeMode,
    /// Displays native OS titlebar, minimize, maximize, and close chrome when `true`.
    pub decorations: bool,
}

fn sanitize_extent(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value >= MIN_VALID_EXTENT {
        value
    } else {
        fallback
    }
}

impl SecondaryWindowSpec {
    /// Constructs a resizable, frameless custom-drawn secondary OS window specification.
    ///
    /// Defaults to [`WindowChromeMode::CustomFrameless`] so applications render their own
    /// titlebar and controls while retaining full multi-monitor OS window behavior.
    /// Use [`.chrome(WindowChromeMode::NativeOs)`](Self::chrome) for native OS chrome.
    #[must_use]
    pub fn new(id: SecondaryWindowId, title: impl Into<String>, width: f32, height: f32) -> Self {
        let safe_w = sanitize_extent(width, DEFAULT_WIDTH);
        let safe_h = sanitize_extent(height, DEFAULT_HEIGHT);
        Self {
            id,
            title: title.into(),
            width: safe_w,
            height: safe_h,
            min_width: safe_w.clamp(MIN_VALID_EXTENT, 280.0),
            min_height: safe_h.clamp(MIN_VALID_EXTENT, 200.0),
            resizable: true,
            maximized: false,
            chrome: WindowChromeMode::CustomFrameless,
            decorations: false,
        }
    }

    /// Overrides the minimum logical window size (clamped safely against invalid values).
    #[must_use]
    pub fn min_size(mut self, min_width: f32, min_height: f32) -> Self {
        self.min_width = sanitize_extent(min_width, MIN_VALID_EXTENT);
        self.min_height = sanitize_extent(min_height, MIN_VALID_EXTENT);
        self.width = self.width.max(self.min_width);
        self.height = self.height.max(self.min_height);
        self
    }

    /// Controls whether the user may resize the OS window interactively.
    #[must_use]
    pub const fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Controls whether the OS window opens maximized.
    #[must_use]
    pub const fn maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }

    /// Selects whether this window uses custom frameless chrome or native OS decorations.
    #[must_use]
    pub const fn chrome(mut self, chrome: WindowChromeMode) -> Self {
        self.chrome = chrome;
        self.decorations = matches!(chrome, WindowChromeMode::NativeOs);
        self
    }

    /// Controls native OS window frame decorations (keeps [`Self::chrome`] synchronized).
    #[must_use]
    pub const fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self.chrome = if decorations {
            WindowChromeMode::NativeOs
        } else {
            WindowChromeMode::CustomFrameless
        };
        self
    }

    /// Converts this specification into sanitized [`WindowAttributes`] ready for `create_window`.
    #[must_use]
    pub fn to_window_attributes(&self) -> WindowAttributes {
        let safe_w = sanitize_extent(self.width, DEFAULT_WIDTH);
        let safe_h = sanitize_extent(self.height, DEFAULT_HEIGHT);
        let safe_min_w = sanitize_extent(self.min_width, MIN_VALID_EXTENT).min(safe_w);
        let safe_min_h = sanitize_extent(self.min_height, MIN_VALID_EXTENT).min(safe_h);
        WindowAttributes::default()
            .with_title(self.title.as_str())
            .with_inner_size(LogicalSize::new(f64::from(safe_w), f64::from(safe_h)))
            .with_min_inner_size(LogicalSize::new(
                f64::from(safe_min_w),
                f64::from(safe_min_h),
            ))
            .with_resizable(self.resizable)
            .with_maximized(self.maximized)
            .with_decorations(self.decorations)
    }
}

/// Lifecycle command queued by UI hosts and executed by the platform `ApplicationHandler`.
#[derive(Debug, Clone, PartialEq)]
pub enum SecondaryWindowCommand {
    /// Opens a new OS window for `spec.id`, or focuses it when already open.
    Open(SecondaryWindowSpec),
    /// Closes the OS window identified by the ID if present.
    Close(SecondaryWindowId),
    /// Brings an open OS window to front/focus.
    Focus(SecondaryWindowId),
    /// Updates an open OS window's native title bar text.
    SetTitle {
        /// Target window handle.
        id: SecondaryWindowId,
        /// Updated title text.
        title: String,
    },
}

/// Normalized result returned when routing a [`WindowEvent`] through a secondary OS window.
#[derive(Debug, Clone, PartialEq)]
pub struct SecondaryWindowEventOutcome {
    /// UI dispatch outcome produced by [`dispatch_winit_event`].
    pub dispatch: DispatchResult,
    /// `true` when the OS window requested closing (must not exit the main application).
    pub close_requested: bool,
    /// New physical size when the window was resized.
    pub resized: Option<(u32, u32)>,
    /// Updated HiDPI scale factor when the window moved across monitors.
    pub scale_factor_changed: Option<f64>,
    /// `true` when a redraw pass is required on this secondary window.
    pub needs_redraw: bool,
}

/// Translates and dispatches a [`WindowEvent`] against a secondary window's [`WinitState`] and
/// [`UiTree`], isolating close, resize, and scale-factor transitions cleanly.
pub fn dispatch_secondary_window_event(
    tree: &mut UiTree,
    state: &mut WinitState,
    event: &WindowEvent,
) -> SecondaryWindowEventOutcome {
    match event {
        WindowEvent::CloseRequested => SecondaryWindowEventOutcome {
            dispatch: DispatchResult::ignored(),
            close_requested: true,
            resized: None,
            scale_factor_changed: None,
            needs_redraw: false,
        },
        WindowEvent::Resized(size) => {
            let _ = state.on_window_event(event);
            SecondaryWindowEventOutcome {
                dispatch: DispatchResult::ignored(),
                close_requested: false,
                resized: Some((size.width, size.height)),
                scale_factor_changed: None,
                needs_redraw: true,
            }
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            let _ = state.on_window_event(event);
            SecondaryWindowEventOutcome {
                dispatch: DispatchResult::ignored(),
                close_requested: false,
                resized: None,
                scale_factor_changed: Some(*scale_factor),
                needs_redraw: true,
            }
        }
        WindowEvent::RedrawRequested => SecondaryWindowEventOutcome {
            dispatch: DispatchResult::ignored(),
            close_requested: false,
            resized: None,
            scale_factor_changed: None,
            needs_redraw: true,
        },
        other => {
            let dispatch = dispatch_winit_event(tree, state, other);
            let force_redraw = matches!(
                other,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::Ime(_)
                    | WindowEvent::Focused(_)
            );
            SecondaryWindowEventOutcome {
                needs_redraw: force_redraw || dispatch.needs_redraw || dispatch.is_consumed(),
                dispatch,
                close_requested: false,
                resized: None,
                scale_factor_changed: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_window_spec_clamps_invalid_and_tiny_dimensions() {
        let spec = SecondaryWindowSpec::new(SecondaryWindowId(7), "Test", f32::NAN, -10.0)
            .min_size(f32::INFINITY, 10.0);
        assert_eq!(spec.width, DEFAULT_WIDTH);
        assert_eq!(spec.height, DEFAULT_HEIGHT);
        assert_eq!(spec.min_width, MIN_VALID_EXTENT);
        assert_eq!(spec.min_height, MIN_VALID_EXTENT);
        assert!(spec.resizable && !spec.decorations && !spec.maximized);
        assert_eq!(spec.chrome, WindowChromeMode::CustomFrameless);
        let native = spec.chrome(WindowChromeMode::NativeOs);
        assert!(native.decorations);
        assert_eq!(native.chrome, WindowChromeMode::NativeOs);

        let tight = SecondaryWindowSpec::new(SecondaryWindowId(8), "Small", 120.0, 100.0)
            .min_size(300.0, 240.0);
        assert_eq!(tight.width, 300.0);
        assert_eq!(tight.height, 240.0);
    }

    #[test]
    fn dispatch_secondary_window_event_isolates_close_and_resize() {
        let mut tree = UiTree::new();
        let mut state = WinitState::new(1.0);

        let close =
            dispatch_secondary_window_event(&mut tree, &mut state, &WindowEvent::CloseRequested);
        assert!(close.close_requested);
        assert!(!close.needs_redraw);

        let resize = dispatch_secondary_window_event(
            &mut tree,
            &mut state,
            &WindowEvent::Resized(winit::dpi::PhysicalSize::new(640, 480)),
        );
        assert_eq!(resize.resized, Some((640, 480)));
        assert!(!resize.close_requested);
        assert!(resize.needs_redraw);
    }
}
