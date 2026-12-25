// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-window GPU surface, empty retained [`UiTree`], and optional frameless OS chrome host
//! backing one detached window while sharing the host application's single `wgpu::Device`/`Queue`.
//!
//! Zero built-in headers, buttons, or widget chrome are injected: applications render their entire
//! custom titlebar and content declaratively inside the blank flex-column root [`UiScope`].

use irisui_core::{IrisSurfaceFrameFlags, Point, Rect, Size, SurfaceRefreshMode, Theme, UiTree};
use irisui_text::TextSystem;
use irisui_wgpu::{IrisSurfaceHost, IrisSurfaceRenderParams};
use irisui_widgets::UiScope;
use irisui_winit::{
    FramelessWindowHost, SecondaryWindowEventOutcome, SecondaryWindowId, SecondaryWindowSpec,
    WindowChromeMode, WindowDragHost, WinitState, dispatch_secondary_window_event,
    widget_cursor_to_winit,
};
use std::sync::Arc;
use winit::event::WindowEvent;
use winit::window::{Fullscreen, Window};

/// Live per-frame context exposed to the consumer building a detached window's custom UI tree.
#[derive(Debug, Clone)]
pub struct SecondaryWindowFrameCtx {
    /// Current logical viewport size `(width, height)` in UI points.
    pub logical_size: Size,
    /// Active HiDPI display scale factor applied to this OS window.
    pub zoom_factor: f32,
    /// Latest logical pointer position inside this window.
    pub cursor_pos: Point,
    /// Current caret blink visibility flag sampled from the window text system.
    pub blink_caret: bool,
    /// Whether this OS window is currently maximized.
    pub is_maximized: bool,
    /// Whether this OS window is currently in borderless fullscreen mode.
    pub is_fullscreen: bool,
    /// Whether this window uses application-drawn frameless chrome (`decorations = false`).
    pub is_frameless: bool,
    /// Optional draggable titlebar region (logical coordinates) used by `CustomFrameless` mode.
    drag_region: Option<Rect>,
    /// Optional window control request emitted declaratively during tree build.
    window_action: SecondaryWindowAction,
}

/// Optional OS window lifecycle action requested declaratively inside a secondary window frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecondaryWindowAction {
    /// No window control action requested.
    #[default]
    None,
    /// Minimizes the detached OS window.
    Minimize,
    /// Toggles maximized/restored state on the detached OS window.
    ToggleMaximize,
    /// Toggles borderless fullscreen mode on the detached OS window.
    ToggleFullscreen,
    /// Requests closing the detached OS window (never exits the main application).
    Close,
}

impl SecondaryWindowFrameCtx {
    /// Creates a frame context for a detached window pass (also usable in headless layout tests).
    #[must_use]
    pub const fn new(
        logical_size: Size,
        zoom_factor: f32,
        cursor_pos: Point,
        is_frameless: bool,
    ) -> Self {
        Self {
            logical_size,
            zoom_factor,
            cursor_pos,
            blink_caret: true,
            is_maximized: false,
            is_fullscreen: false,
            is_frameless,
            drag_region: None,
            window_action: SecondaryWindowAction::None,
        }
    }

    /// Registers the interactive titlebar drag rectangle (excluding control buttons) so left-click
    /// drags move the frameless OS window across monitors and double-clicks toggle maximize.
    pub fn set_drag_region(&mut self, rect: Option<Rect>) {
        self.drag_region = rect;
    }

    /// Returns the registered drag region for this frame, if any.
    #[must_use]
    pub const fn drag_region(&self) -> Option<Rect> {
        self.drag_region
    }

    /// Requests minimizing this OS window after the frame builds.
    pub fn request_minimize(&mut self) {
        self.window_action = SecondaryWindowAction::Minimize;
    }

    /// Requests toggling maximized state on this OS window after the frame builds.
    pub fn request_toggle_maximize(&mut self) {
        self.window_action = SecondaryWindowAction::ToggleMaximize;
    }

    /// Requests toggling borderless fullscreen mode on this OS window after the frame builds.
    pub fn request_toggle_fullscreen(&mut self) {
        self.window_action = SecondaryWindowAction::ToggleFullscreen;
    }

    /// Requests closing this OS window without exiting the main application.
    pub fn request_close(&mut self) {
        self.window_action = SecondaryWindowAction::Close;
    }

    /// Takes the pending window action requested during this frame build.
    pub const fn take_window_action(&mut self) -> SecondaryWindowAction {
        let action = self.window_action;
        self.window_action = SecondaryWindowAction::None;
        action
    }
}

/// Independent OS window paired with its own `wgpu::Surface`, blank [`UiTree`], and
/// [`IrisSurfaceHost`], plus optional frameless drag and 8-way resize hosts.
pub struct SecondaryWindowSurface {
    /// Application-assigned stable window handle.
    pub id: SecondaryWindowId,
    /// Selected chrome mode (`CustomFrameless` by default, or opt-in `NativeOs`).
    pub chrome: WindowChromeMode,
    /// Native platform OS window instance.
    pub window: Arc<Window>,
    /// Dedicated swapchain surface sharing the host `wgpu::Device`.
    pub surface: wgpu::Surface<'static>,
    /// Active surface swapchain configuration kept synchronized with window resizes.
    pub config: wgpu::SurfaceConfiguration,
    /// GPU UI renderer and retained draw-list host for this OS window.
    pub ui_host: IrisSurfaceHost,
    /// Retained widget tree isolated to this OS window.
    pub tree: UiTree,
    /// Text shaping and font state for this OS window.
    pub text_system: TextSystem,
    /// Input, pointer, HiDPI scale, and modifier state for this OS window.
    pub winit_state: WinitState,
    /// 8-directional edge resize host active only in [`WindowChromeMode::CustomFrameless`].
    frameless_host: FramelessWindowHost,
    /// Titlebar drag / double-click maximize host active only in [`WindowChromeMode::CustomFrameless`].
    drag_host: WindowDragHost,
    /// Last custom titlebar drag rectangle registered by the consumer during rendering.
    drag_region: Option<Rect>,
    /// Active color/typography theme applied to root background and clear pass.
    pub theme: Theme,
    /// Whether this window should be re-rendered on the next redraw cycle.
    pub needs_redraw: bool,
}

/// Selects a non-blocking swapchain present mode for secondary OS windows so a secondary
/// monitor's lower refresh rate never stalls the primary application window or FPS profiler.
#[must_use]
pub const fn select_secondary_present_mode(base_mode: wgpu::PresentMode) -> wgpu::PresentMode {
    match base_mode {
        wgpu::PresentMode::Mailbox | wgpu::PresentMode::Immediate => base_mode,
        _ => wgpu::PresentMode::AutoNoVsync,
    }
}

/// Returns `true` when `next_w x next_h` is valid and differs from the active swapchain extent.
#[must_use]
pub const fn should_reconfigure_surface(
    curr_w: u32,
    curr_h: u32,
    next_w: u32,
    next_h: u32,
) -> bool {
    next_w > 0 && next_h > 0 && (curr_w != next_w || curr_h != next_h)
}

/// Resolves the OS cursor icon for a secondary window, falling back to hit-testing `tree`
/// (and ultimately [`irisui_core::node::WidgetCursor::Default`]) so button/input cursors
/// never remain stuck after the pointer moves onto empty background regions.
#[must_use]
pub fn resolve_secondary_cursor(
    dispatched: Option<irisui_core::node::WidgetCursor>,
    tree: &UiTree,
    cursor_pos: Option<Point>,
) -> irisui_core::node::WidgetCursor {
    dispatched.unwrap_or_else(|| {
        cursor_pos.map_or(irisui_core::node::WidgetCursor::Default, |pos| {
            tree.cursor_at(pos)
        })
    })
}

impl SecondaryWindowSurface {
    /// Creates and configures a GPU surface for an already-created OS `window`.
    pub fn new(
        window: Arc<Window>,
        surface: wgpu::Surface<'static>,
        base_config: &wgpu::SurfaceConfiguration,
        device: &wgpu::Device,
        spec: &SecondaryWindowSpec,
        theme: Theme,
    ) -> Self {
        let phys = window.inner_size();
        let mut config = base_config.clone();
        config.width = phys.width.max(1);
        config.height = phys.height.max(1);
        // Never force blocking VSync on secondary windows: a slower side monitor would
        // throttle the single-threaded main loop and distort primary frame pacing.
        config.present_mode = select_secondary_present_mode(base_config.present_mode);
        surface.configure(device, &config);

        let scale = window.scale_factor();
        let mut tree = UiTree::new();
        tree.theme = theme;
        let mut ui_host = IrisSurfaceHost::new(device, config.format);
        ui_host.set_surface_cache_enabled(false);

        let is_frameless = matches!(spec.chrome, WindowChromeMode::CustomFrameless);
        let frameless_host = FramelessWindowHost::new()
            .with_enabled(is_frameless)
            .with_scale_factor(scale);
        let drag_host = WindowDragHost::new()
            .with_enabled(is_frameless)
            .with_scale_factor(scale);

        Self {
            id: spec.id,
            chrome: spec.chrome,
            window,
            surface,
            config,
            ui_host,
            tree,
            text_system: TextSystem::new(),
            winit_state: WinitState::new(scale),
            frameless_host,
            drag_host,
            drag_region: None,
            theme,
            needs_redraw: true,
        }
    }

    /// Updates native window title text.
    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    /// Requests keyboard/window focus on this OS window.
    pub fn focus(&self) {
        self.window.focus_window();
    }

    /// Minimizes this OS window.
    pub fn minimize(&self) {
        self.window.set_minimized(true);
    }

    /// Toggles maximized state on this OS window.
    pub fn toggle_maximize(&self) {
        self.window.set_maximized(!self.window.is_maximized());
    }

    /// Toggles borderless fullscreen state on the monitor currently hosting this OS window.
    pub fn toggle_fullscreen(&self) {
        let next = if self.window.fullscreen().is_some() {
            None
        } else {
            Some(Fullscreen::Borderless(self.window.current_monitor()))
        };
        self.window.set_fullscreen(next);
    }

    /// Reconfigures the swapchain safely only when the OS window dimensions actually changed.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if !should_reconfigure_surface(self.config.width, self.config.height, width, height) {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);
        self.needs_redraw = true;
    }

    /// Dispatches a platform [`WindowEvent`] against frameless chrome hosts (when enabled),
    /// [`UiTree`], and [`WinitState`].
    pub fn handle_event(
        &mut self,
        device: &wgpu::Device,
        event: &WindowEvent,
    ) -> SecondaryWindowEventOutcome {
        let logical_size = self.logical_size();
        let is_frameless = matches!(self.chrome, WindowChromeMode::CustomFrameless)
            && self.window.fullscreen().is_none();
        self.frameless_host.enabled = is_frameless;
        self.drag_host.enabled = is_frameless;

        if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
            self.frameless_host.set_scale_factor(*scale_factor);
            self.drag_host.set_scale_factor(*scale_factor);
        }

        if is_frameless {
            let mut win_ref = Arc::clone(&self.window);
            if self
                .frameless_host
                .handle_window_event(&mut win_ref, event, logical_size)
            {
                return SecondaryWindowEventOutcome {
                    dispatch: irisui_core::dispatch::DispatchResult::ignored(),
                    close_requested: false,
                    resized: None,
                    scale_factor_changed: None,
                    needs_redraw: false,
                };
            }
            let drag_rect = self.drag_region.unwrap_or_default();
            if self
                .drag_host
                .handle_window_event(&mut win_ref, event, drag_rect)
            {
                return SecondaryWindowEventOutcome {
                    dispatch: irisui_core::dispatch::DispatchResult::ignored(),
                    close_requested: false,
                    resized: None,
                    scale_factor_changed: None,
                    needs_redraw: true,
                };
            }
        }

        let outcome = dispatch_secondary_window_event(&mut self.tree, &mut self.winit_state, event);
        if let Some((w, h)) = outcome.resized {
            self.resize(device, w, h);
        }
        if !self.frameless_host.is_hovering_border()
            && (outcome.dispatch.cursor.is_some()
                || matches!(
                    event,
                    WindowEvent::CursorMoved { .. }
                        | WindowEvent::MouseInput { .. }
                        | WindowEvent::MouseWheel { .. }
                ))
        {
            let cursor = resolve_secondary_cursor(
                outcome.dispatch.cursor,
                &self.tree,
                self.winit_state.cursor_pos(),
            );
            self.window.set_cursor(widget_cursor_to_winit(cursor));
        }
        if outcome.needs_redraw {
            self.needs_redraw = true;
        }
        outcome
    }

    /// Computes logical viewport size `(width, height)` respecting active OS scale factor.
    #[must_use]
    pub fn logical_size(&self) -> Size {
        let scale = self.window.scale_factor().max(0.25) as f32;
        Size::new(
            (self.config.width as f32 / scale).max(1.0),
            (self.config.height as f32 / scale).max(1.0),
        )
    }

    /// Rebuilds this window's blank flex-column [`UiTree`] via `build_fn` and presents one frame
    /// onto its swapchain. Returns any OS window control action requested by the consumer.
    pub fn render_frame<F>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        build_fn: F,
    ) -> Result<SecondaryWindowAction, String>
    where
        F: FnOnce(&mut UiScope<'_>, &mut SecondaryWindowFrameCtx),
    {
        if self.config.width == 0 || self.config.height == 0 {
            return Ok(SecondaryWindowAction::None);
        }
        let scale = self.window.scale_factor().max(0.25) as f32;
        let logical = self.logical_size();
        self.tree.theme = self.theme;
        // Capture previous hover tag BEFORE clear_children drops the previous frame's nodes,
        // so declarative scope.is_tag_hovered(tag) reflects hover immediately on every frame.
        let hovered_tag_before = self
            .tree
            .event_state
            .hovered
            .and_then(|id| self.tree.get(id).map(|n| n.tag))
            .filter(|t| *t != 0);
        let root = match self.tree.root() {
            Some(r) => {
                let _ = self.tree.clear_children(r);
                r
            }
            None => match self.tree.create_root() {
                Ok(r) => r,
                Err(_) => return Ok(SecondaryWindowAction::None),
            },
        };
        if let Some(root_node) = self.tree.get_mut(root) {
            root_node.interactive = false;
            root_node.style = irisui_core::Style::new()
                .flex_col()
                .width(logical.width)
                .height(logical.height)
                .background(self.theme.panel_bg);
        }

        let had_interaction = self.tree.event_state.frame_clicked_tag.is_some()
            || self.tree.event_state.frame_popups_dismissed
            || self.tree.event_state.frame_key.is_some()
            || self.tree.event_state.frame_scrolled_tag.is_some()
            || self.tree.event_state.last_completed_text_edit.is_some();
        let popup_before = self
            .tree
            .event_state
            .active_context_menu
            .map(|p| (p.owner_id, p.owner_tag));
        let hovered_before = self.tree.event_state.hovered;
        let mut frame_ctx = SecondaryWindowFrameCtx {
            logical_size: logical,
            zoom_factor: scale,
            cursor_pos: self.winit_state.cursor_pos().unwrap_or_default(),
            blink_caret: true,
            is_maximized: self.window.is_maximized(),
            is_fullscreen: self.window.fullscreen().is_some(),
            is_frameless: matches!(self.chrome, WindowChromeMode::CustomFrameless),
            drag_region: self.drag_region,
            window_action: SecondaryWindowAction::None,
        };
        {
            let mut scope =
                UiScope::with_tagged_interactions(&mut self.tree, root, &[], hovered_tag_before);
            build_fn(&mut scope, &mut frame_ctx);
            scope.finish_layout(Rect::new(0.0, 0.0, logical.width, logical.height));
        }
        let popup_after = self
            .tree
            .event_state
            .active_context_menu
            .map(|p| (p.owner_id, p.owner_tag));
        let needs_settle_frame = had_interaction
            || popup_before != popup_after
            || hovered_before != self.tree.event_state.hovered;
        // Consume single-frame clicks immediately so resize/redraw passes never re-fire
        // window controls (e.g. toggling fullscreen back off on the resulting Resized event).
        self.tree.clear_frame_clicks();
        self.drag_region = frame_ctx.drag_region;
        self.drag_host.set_drag_rect(frame_ctx.drag_region);

        let hovered_tag = self
            .tree
            .event_state
            .hovered
            .and_then(|id| self.tree.get(id).map(|n| n.tag))
            .filter(|t| *t != 0);
        self.ui_host.apply_frame_flags(
            &mut self.tree,
            false,
            hovered_tag,
            IrisSurfaceFrameFlags {
                mode: SurfaceRefreshMode::StructuralRebuild {
                    is_full_shell: true,
                },
                needs_quad_reupload: true,
                needs_text_prepare: true,
                volatile_needs_text_prepare: true,
                caret_blink_redraw: false,
            },
            None,
        );

        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(device, &self.config);
                self.needs_redraw = true;
                // Do not dispatch window transitions (fullscreen/maximize) on a lost swapchain.
                let _ = frame_ctx.take_window_action();
                return Ok(SecondaryWindowAction::None);
            }
            other => {
                return Err(format!(
                    "Secondary window surface acquire failed: {other:?}"
                ));
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("IrisSecondaryWindowEncoder"),
        });
        let bg = self.theme.panel_bg.to_linear();
        {
            let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("IrisSecondaryWindowClear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg.r),
                            g: f64::from(bg.g),
                            b: f64::from(bg.b),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.ui_host.render_to_view(
            &mut self.tree,
            &mut self.text_system,
            hovered_tag,
            IrisSurfaceRenderParams {
                device,
                queue,
                encoder: &mut encoder,
                target_view: &view,
                physical_screen_size: (self.config.width, self.config.height),
                zoom_factor: scale,
                extra_text_occluders: &[],
            },
        );
        queue.submit(std::iter::once(encoder.finish()));
        queue.present(output);

        let action = frame_ctx.take_window_action();
        let is_wm_transition = matches!(
            action,
            SecondaryWindowAction::ToggleFullscreen
                | SecondaryWindowAction::ToggleMaximize
                | SecondaryWindowAction::Minimize
        );
        // Hybrid declarative widgets mutate state / close popups while drawing the old frame.
        // Schedule an immediate settle frame whenever interaction or popup state changed so
        // highlights and dropdown closures reflect immediately without requiring mouse movement.
        // Avoid racing async WM transitions (fullscreen/maximize) with an extra redraw request;
        // the window manager delivers `Resized` once the transition commits.
        if needs_settle_frame && !is_wm_transition {
            self.needs_redraw = true;
            self.window.request_redraw();
        } else {
            self.needs_redraw = false;
        }
        match action {
            SecondaryWindowAction::Minimize => self.minimize(),
            SecondaryWindowAction::ToggleMaximize => self.toggle_maximize(),
            SecondaryWindowAction::ToggleFullscreen => self.toggle_fullscreen(),
            SecondaryWindowAction::None | SecondaryWindowAction::Close => {}
        }
        Ok(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_select_secondary_present_mode_never_blocks_on_vsync() {
        assert_eq!(
            select_secondary_present_mode(wgpu::PresentMode::AutoVsync),
            wgpu::PresentMode::AutoNoVsync
        );
        assert_eq!(
            select_secondary_present_mode(wgpu::PresentMode::Fifo),
            wgpu::PresentMode::AutoNoVsync
        );
        assert_eq!(
            select_secondary_present_mode(wgpu::PresentMode::Mailbox),
            wgpu::PresentMode::Mailbox
        );
        assert_eq!(
            select_secondary_present_mode(wgpu::PresentMode::Immediate),
            wgpu::PresentMode::Immediate
        );
    }

    #[test]
    fn test_should_reconfigure_surface_skips_zero_and_unchanged_sizes() {
        assert!(!should_reconfigure_surface(1920, 1080, 0, 1080));
        assert!(!should_reconfigure_surface(1920, 1080, 1920, 0));
        assert!(!should_reconfigure_surface(1920, 1080, 1920, 1080));
        assert!(should_reconfigure_surface(720, 480, 1920, 1080));
        assert!(should_reconfigure_surface(1920, 1080, 1920, 1048));
    }

    #[test]
    fn test_resolve_secondary_cursor_resets_to_default_over_empty_area() {
        use irisui_core::node::WidgetCursor;
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let btn = tree.create_node();
        if let Some(n) = tree.get_mut(btn) {
            n.interactive = true;
            n.cursor = Some(WidgetCursor::Pointer);
            n.computed_rect = Rect::new(10.0, 10.0, 80.0, 28.0);
        }
        tree.add_child(root, btn).expect("add child");
        if let Some(r) = tree.get_mut(root) {
            r.interactive = false;
            r.computed_rect = Rect::new(0.0, 0.0, 300.0, 200.0);
        }

        assert_eq!(
            resolve_secondary_cursor(
                Some(WidgetCursor::Text),
                &tree,
                Some(Point::new(200.0, 100.0))
            ),
            WidgetCursor::Text
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, Some(Point::new(25.0, 20.0))),
            WidgetCursor::Pointer
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, Some(Point::new(200.0, 100.0))),
            WidgetCursor::Default
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, None),
            WidgetCursor::Default
        );
    }

    #[test]
    fn test_resolve_secondary_cursor_resets_to_default_over_empty_area() {
        use irisui_core::node::WidgetCursor;
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let btn = tree.create_node();
        if let Some(n) = tree.get_mut(btn) {
            n.interactive = true;
            n.cursor = Some(WidgetCursor::Pointer);
            n.computed_rect = Rect::new(10.0, 10.0, 80.0, 28.0);
        }
        tree.add_child(root, btn).expect("add child");
        if let Some(r) = tree.get_mut(root) {
            r.interactive = false;
            r.computed_rect = Rect::new(0.0, 0.0, 300.0, 200.0);
        }

        assert_eq!(
            resolve_secondary_cursor(Some(WidgetCursor::Text), &tree, Some(Point::new(200.0, 100.0))),
            WidgetCursor::Text
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, Some(Point::new(25.0, 20.0))),
            WidgetCursor::Pointer
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, Some(Point::new(200.0, 100.0))),
            WidgetCursor::Default
        );
        assert_eq!(
            resolve_secondary_cursor(None, &tree, None),
            WidgetCursor::Default
        );
    }
}
