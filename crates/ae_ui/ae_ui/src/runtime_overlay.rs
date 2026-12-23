// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone WGPU runtime HUD overlay renderer decoupled from `winit` and editor crates.
//!
//! Renders ECS HUD components and the interactive Pause Menu directly on top of the
//! standalone runtime swapchain surface via [`SimpleUiHost`].

use crate::iris_builder::{
    TAG_PLAY_EXIT, TAG_PLAY_RESUME, build_in_game_pause_menu, build_ingame_ecs_ui,
};
use crate::runtime_ui_pass::{RuntimeUiRenderTarget, UnifiedRuntimeUiPass, world_has_ui_canvas};
use ae_ui_core::{UiHdrConfig, UiQualityTier};
use irisui_core::MouseButton;
use irisui_widgets::SimpleUiHost;

/// Active render fidelity and HDR output parameters for [`RuntimeHudOverlay::render`].
#[derive(Clone, Copy)]
pub struct OverlayRenderConfig<'a> {
    /// Active UI rendering fidelity tier controlling blur, shadows, and particle budgets.
    pub quality_tier: UiQualityTier,
    /// Color-space / paper-white HDR output configuration.
    pub hdr: UiHdrConfig,
    /// Optional underlying `COPY_SRC` scene texture enabling root-level `BackdropBlur`.
    pub color_texture: Option<&'a wgpu::Texture>,
}

/// Action returned by [`RuntimeHudOverlay::prepare_and_poll_action`] when a pause menu button is clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimePauseAction {
    /// No pause menu button was clicked this frame.
    None,
    /// User clicked the Resume button.
    Resume,
    /// User clicked the Exit button.
    Exit,
}

/// Pointer-agnostic touch lifecycle phase forwarded to [`RuntimeHudOverlay::handle_touch_event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTouchPhase {
    /// Touch contact began on screen.
    Started,
    /// Touch contact moved across the screen.
    Moved,
    /// Touch contact lifted cleanly.
    Ended,
    /// Touch sequence aborted by the OS.
    Cancelled,
}

/// Standalone runtime HUD overlay uniting [`UnifiedRuntimeUiPass`] for ECS [`UiCanvas`] trees
/// with an Iris UI pause menu host for exported / standalone runtime players.
pub struct RuntimeHudOverlay {
    host: SimpleUiHost,
    unified_ui: UnifiedRuntimeUiPass,
    active_touch_id: Option<u64>,
    target_format: wgpu::TextureFormat,
    physical_size: (u32, u32),
    scale_factor: f32,
}

impl RuntimeHudOverlay {
    /// Creates a new standalone HUD overlay renderer bound to the swapchain surface format.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        physical_size: (u32, u32),
        scale_factor: f32,
    ) -> Self {
        Self {
            host: SimpleUiHost::new(device, target_format, physical_size, scale_factor),
            unified_ui: UnifiedRuntimeUiPass::new(device, queue),
            active_touch_id: None,
            target_format,
            physical_size,
            scale_factor,
        }
    }

    /// Updates target surface dimensions and DPI scale factor after window resize.
    #[inline]
    pub fn resize(&mut self, physical_size: (u32, u32), scale_factor: f32) {
        self.physical_size = physical_size;
        self.scale_factor = scale_factor;
        self.host.resize(physical_size, scale_factor);
    }

    /// Borrows the underlying [`UnifiedRuntimeUiPass`] for read-only inspection.
    #[must_use]
    pub const fn unified_ui(&self) -> &UnifiedRuntimeUiPass {
        &self.unified_ui
    }

    /// Mutably borrows the underlying [`UnifiedRuntimeUiPass`] to configure split-screen layout,
    /// safe-area insets, VFS `.hitmask` registries, accessibility, or pointer ownership.
    pub fn unified_ui_mut(&mut self) -> &mut UnifiedRuntimeUiPass {
        &mut self.unified_ui
    }

    /// Drains queued DOM interaction events `(entity, kind, player_index)` emitted by active-play
    /// pointer/touch dispatches.
    pub fn drain_pending_events(&mut self) -> Vec<(ae_ecs::Entity, ae_ui_flow::UiEventKind, u8)> {
        self.unified_ui.drain_pending_events()
    }

    /// Updates logical pointer coordinates and dispatches hover motion while paused.
    #[inline]
    pub fn handle_pointer_moved(&mut self, physical_x: f64, physical_y: f64, is_paused: bool) {
        let _ = self
            .host
            .handle_pointer_moved(physical_x, physical_y, is_paused);
    }

    /// Forwards pointer motion to the pause menu while paused and to live [`UnifiedRuntimeUiPass`]
    /// `hit_test_advanced` + DOM `PointerMove` dispatch during active play.
    ///
    /// Returns the frontmost hit entity during active play, or `None` when paused/non-finite/miss.
    pub fn handle_runtime_pointer_moved(
        &mut self,
        world: &ae_ecs::World,
        physical_x: f64,
        physical_y: f64,
        is_paused: bool,
    ) -> Option<ae_ecs::Entity> {
        self.handle_pointer_moved(physical_x, physical_y, is_paused);
        if is_paused || !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        self.unified_ui
            .dispatch_pointer_event(
                world,
                ae_ui_flow::UiInputDeviceId::KeyboardMouse,
                logical,
                ae_ui_flow::UiEventKind::PointerMove,
            )
            .map(|(ent, _)| ent)
    }

    /// Dispatches primary/secondary/middle mouse press/release events through
    /// [`UnifiedRuntimeUiPass`] DOM propagation during active play.
    ///
    /// Returns the hit entity when an in-game UI element absorbed the button event.
    pub fn handle_runtime_mouse_button(
        &mut self,
        world: &ae_ecs::World,
        physical_x: f64,
        physical_y: f64,
        button_index: u8,
        pressed: bool,
        is_paused: bool,
    ) -> Option<ae_ecs::Entity> {
        if button_index == 0 {
            self.handle_left_mouse_input(pressed, is_paused);
        }
        if is_paused || !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        let kind = if pressed {
            ae_ui_flow::UiEventKind::PointerDown {
                button: button_index,
            }
        } else {
            ae_ui_flow::UiEventKind::PointerUp {
                button: button_index,
            }
        };
        self.unified_ui
            .dispatch_pointer_event(
                world,
                ae_ui_flow::UiInputDeviceId::KeyboardMouse,
                logical,
                kind,
            )
            .map(|(ent, _)| ent)
    }

    /// Forwards touch events to pause controls when paused and through live
    /// [`UnifiedRuntimeUiPass`] split-screen + DOM dispatch during active play.
    ///
    /// Returns the hit UI entity when an active-play touch event is absorbed.
    pub fn handle_runtime_touch_event(
        &mut self,
        world: &ae_ecs::World,
        phase: OverlayTouchPhase,
        finger_id: u64,
        physical_x: f64,
        physical_y: f64,
        is_paused: bool,
    ) -> Option<ae_ecs::Entity> {
        self.handle_touch_event(phase, finger_id, physical_x, physical_y, is_paused);
        if is_paused || !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        let device = ae_ui_flow::UiInputDeviceId::Touch(finger_id);
        let kind = match phase {
            OverlayTouchPhase::Started => ae_ui_flow::UiEventKind::PointerDown { button: 0 },
            OverlayTouchPhase::Moved => ae_ui_flow::UiEventKind::PointerMove,
            OverlayTouchPhase::Ended => ae_ui_flow::UiEventKind::PointerUp { button: 0 },
            OverlayTouchPhase::Cancelled => {
                self.unified_ui.cancel_active_press();
                return None;
            }
        };
        if self
            .unified_ui
            .player_router_mut()
            .owner_of(device)
            .is_none()
        {
            self.unified_ui
                .player_router_mut()
                .bind_device(device, ae_ui_flow::LocalPlayerId(0));
        }
        self.unified_ui
            .dispatch_pointer_event(world, device, logical, kind)
            .map(|(ent, _)| ent)
    }

    fn physical_to_logical(&self, physical_x: f64, physical_y: f64) -> [f32; 2] {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        [(physical_x as f32) / scale, (physical_y as f32) / scale]
    }

    /// Forwards primary left mouse press/release state to the pause overlay while paused.
    #[inline]
    pub fn handle_left_mouse_input(&mut self, pressed: bool, is_paused: bool) {
        if !is_paused {
            return;
        }
        let _ = self.host.handle_mouse_button(MouseButton::Left, pressed);
    }

    /// Maps single-finger touch contact transitions onto primary pointer move/click events
    /// for interactive HUD/pause menu controls using physical surface coordinates.
    ///
    /// Ignores non-finite coordinates and secondary simultaneous fingers while the primary
    /// touch contact remains active.
    pub fn handle_touch_event(
        &mut self,
        phase: OverlayTouchPhase,
        finger_id: u64,
        physical_x: f64,
        physical_y: f64,
        is_paused: bool,
    ) {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return;
        }
        match phase {
            OverlayTouchPhase::Started => {
                if is_paused && self.active_touch_id.is_none() {
                    self.active_touch_id = Some(finger_id);
                    self.handle_pointer_moved(physical_x, physical_y, true);
                    self.handle_left_mouse_input(true, true);
                }
            }
            OverlayTouchPhase::Moved => {
                if self.active_touch_id == Some(finger_id) {
                    self.handle_pointer_moved(physical_x, physical_y, is_paused);
                }
            }
            OverlayTouchPhase::Ended | OverlayTouchPhase::Cancelled => {
                if self.active_touch_id == Some(finger_id) {
                    self.handle_pointer_moved(physical_x, physical_y, is_paused);
                    self.handle_left_mouse_input(false, is_paused);
                    self.active_touch_id = None;
                }
            }
        }
    }

    /// Polls any Pause Menu button click from the last event dispatch, rebuilds the HUD tree,
    /// computes layout, and compiles GPU draw commands.
    pub fn prepare_and_poll_action(
        &mut self,
        world: &ae_ecs::World,
        is_paused: bool,
    ) -> RuntimePauseAction {
        let action = if !is_paused {
            RuntimePauseAction::None
        } else if self.host.is_tag_clicked(TAG_PLAY_RESUME) {
            RuntimePauseAction::Resume
        } else if self.host.is_tag_clicked(TAG_PLAY_EXIT) {
            RuntimePauseAction::Exit
        } else {
            RuntimePauseAction::None
        };

        let has_canvas = world_has_ui_canvas(world);
        self.host.prepare_frame(|scope, ctx| {
            if !has_canvas {
                build_ingame_ecs_ui(scope, world, ctx.viewport_rect, ctx.cursor_pos);
            }
            if is_paused {
                build_in_game_pause_menu(scope, ctx.viewport_rect, "Exit Game");
            }
        });

        action
    }

    /// Encodes the unified ECS [`UiCanvas`] render pass followed by the Iris UI Pause Menu
    /// (and legacy non-canvas fallback HUD when present) onto `target_view`.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        world: &ae_ecs::World,
        config: OverlayRenderConfig<'_>,
    ) {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        let logical_size = [
            self.physical_size.0 as f32 / scale,
            self.physical_size.1 as f32 / scale,
        ];
        if let Err(err) = self.unified_ui.render_world(
            device,
            queue,
            encoder,
            world,
            RuntimeUiRenderTarget {
                color_view: target_view,
                color_texture: config.color_texture,
                color_format: self.target_format,
                target_size: [self.physical_size.0, self.physical_size.1],
                logical_size,
                scale_factor: scale,
                quality_tier: config.quality_tier,
                hdr: config.hdr,
            },
        ) {
            log::warn!("UnifiedRuntimeUiPass render error: {err:?}");
        }
        self.host
            .render_to_view(device, queue, encoder, target_view);
    }
}
