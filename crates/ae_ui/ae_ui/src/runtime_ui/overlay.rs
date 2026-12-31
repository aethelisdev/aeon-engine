// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone WGPU runtime HUD overlay renderer decoupled from `winit` and editor crates.
//!
//! Renders both ECS [`UiCanvas`] HUD trees and the interactive Pause Menu exclusively through
//! [`UnifiedRuntimeUiPass`] (`UnifiedUiRenderer`) without legacy `SimpleUiHost` duplication.

use crate::pause_canvas::PauseMenuCanvas;
use crate::runtime_ui_pass::{RuntimeUiRenderTarget, UnifiedRuntimeUiPass};
use ae_ecs::Entity;
use ae_ui_core::{UiHdrConfig, UiQualityTier};
use ae_ui_flow::{LocalPlayerId, UiEventKind, UiInputDeviceId};

/// Active render fidelity, HDR output, and optional depth attachment for [`RuntimeHudOverlay::render`].
#[derive(Clone, Copy)]
pub struct OverlayRenderConfig<'a> {
    /// Active UI rendering fidelity tier controlling blur, shadows, and particle budgets.
    pub quality_tier: UiQualityTier,
    /// Color-space / paper-white HDR output configuration.
    pub hdr: UiHdrConfig,
    /// Optional underlying `COPY_SRC` scene texture enabling root-level `BackdropBlur`.
    pub color_texture: Option<&'a wgpu::Texture>,
    /// Optional single-sample `Depth32Float` attachment enabling `WorldSpace` depth testing.
    pub depth_view: Option<&'a wgpu::TextureView>,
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

/// Standalone runtime HUD overlay executing both in-game [`UiCanvas`] trees and modal Pause Menu
/// controls through a single [`UnifiedRuntimeUiPass`].
pub struct RuntimeHudOverlay {
    unified_ui: UnifiedRuntimeUiPass,
    pause_canvas: PauseMenuCanvas,
    pending_pause_action: RuntimePauseAction,
    is_paused_rendered: bool,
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
            unified_ui: UnifiedRuntimeUiPass::new(device, queue),
            pause_canvas: PauseMenuCanvas::new("Exit Game"),
            pending_pause_action: RuntimePauseAction::None,
            is_paused_rendered: false,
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
    pub fn drain_pending_events(&mut self) -> Vec<(Entity, UiEventKind, u8)> {
        self.unified_ui.drain_pending_events()
    }

    /// Drains queued hover transition pairs `(entity, entered, player_index)`.
    pub fn drain_hover_transitions(&mut self) -> Vec<(Entity, bool, u8)> {
        self.unified_ui.drain_hover_transitions()
    }

    /// Forwards pointer motion through live [`UnifiedRuntimeUiPass`] hit-testing and DOM dispatch
    /// (targeting the modal pause canvas while paused).
    ///
    /// Returns the frontmost hit entity during active play, or `None` when paused/non-finite/miss.
    pub fn handle_runtime_pointer_moved(
        &mut self,
        world: &ae_ecs::World,
        physical_x: f64,
        physical_y: f64,
        is_paused: bool,
    ) -> Option<Entity> {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        let active_world = if is_paused {
            &self.pause_canvas.world
        } else {
            world
        };
        let hit = self
            .unified_ui
            .dispatch_pointer_event(
                active_world,
                UiInputDeviceId::KeyboardMouse,
                logical,
                UiEventKind::PointerMove,
            )
            .map(|(ent, _)| ent);
        if is_paused { None } else { hit }
    }

    /// Dispatches primary/secondary/middle mouse press/release events through
    /// [`UnifiedRuntimeUiPass`] DOM propagation (activating pause buttons when paused).
    ///
    /// Returns the hit entity when an active-play UI element absorbed the button event.
    pub fn handle_runtime_mouse_button(
        &mut self,
        world: &ae_ecs::World,
        physical_x: f64,
        physical_y: f64,
        button_index: u8,
        pressed: bool,
        is_paused: bool,
    ) -> Option<Entity> {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        let kind = if pressed {
            UiEventKind::PointerDown {
                button: button_index,
            }
        } else {
            UiEventKind::PointerUp {
                button: button_index,
            }
        };
        let active_world = if is_paused {
            &self.pause_canvas.world
        } else {
            world
        };
        let hit = self
            .unified_ui
            .dispatch_pointer_event(active_world, UiInputDeviceId::KeyboardMouse, logical, kind)
            .map(|(ent, _)| ent);
        if is_paused {
            if !pressed && button_index == 0 {
                self.capture_pause_click();
            }
            None
        } else {
            hit
        }
    }

    /// Forwards touch events through live [`UnifiedRuntimeUiPass`] split-screen + DOM dispatch
    /// (activating pause buttons when paused).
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
    ) -> Option<Entity> {
        if !physical_x.is_finite() || !physical_y.is_finite() {
            return None;
        }
        let logical = self.physical_to_logical(physical_x, physical_y);
        let device = UiInputDeviceId::Touch(finger_id);
        let kind = match phase {
            OverlayTouchPhase::Started => UiEventKind::PointerDown { button: 0 },
            OverlayTouchPhase::Moved => UiEventKind::PointerMove,
            OverlayTouchPhase::Ended => UiEventKind::PointerUp { button: 0 },
            OverlayTouchPhase::Cancelled => {
                self.unified_ui.cancel_device_press(device);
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
                .bind_device(device, LocalPlayerId(0));
        }
        let active_world = if is_paused {
            &self.pause_canvas.world
        } else {
            world
        };
        let hit = self
            .unified_ui
            .dispatch_pointer_event(active_world, device, logical, kind)
            .map(|(ent, _)| ent);
        if is_paused {
            if matches!(phase, OverlayTouchPhase::Ended) {
                self.capture_pause_click();
            }
            None
        } else {
            hit
        }
    }

    fn capture_pause_click(&mut self) {
        let resume = self.pause_canvas.resume_entity;
        let exit = self.pause_canvas.exit_entity;
        for (ent, kind, _) in self.unified_ui.drain_pending_events() {
            if matches!(kind, UiEventKind::Click { .. }) {
                if ent == resume {
                    self.pending_pause_action = RuntimePauseAction::Resume;
                } else if ent == exit {
                    self.pending_pause_action = RuntimePauseAction::Exit;
                }
            }
        }
    }

    fn physical_to_logical(&self, physical_x: f64, physical_y: f64) -> [f32; 2] {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        [(physical_x as f32) / scale, (physical_y as f32) / scale]
    }

    /// Consumes any Pause Menu action triggered since the previous frame and latches `is_paused`
    /// for [`Self::render`].
    pub fn prepare_and_poll_action(
        &mut self,
        _world: &ae_ecs::World,
        is_paused: bool,
    ) -> RuntimePauseAction {
        self.is_paused_rendered = is_paused;
        if !is_paused {
            self.pending_pause_action = RuntimePauseAction::None;
            return RuntimePauseAction::None;
        }
        std::mem::replace(&mut self.pending_pause_action, RuntimePauseAction::None)
    }

    /// Encodes the unified ECS [`UiCanvas`] render pass (and modal pause canvas when paused) onto
    /// `target_view`.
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
        let active_world = if self.is_paused_rendered {
            &self.pause_canvas.world
        } else {
            world
        };
        if let Err(err) = self.unified_ui.render_world(
            device,
            queue,
            encoder,
            active_world,
            RuntimeUiRenderTarget {
                color_view: target_view,
                color_texture: config.color_texture,
                color_format: self.target_format,
                depth_view: config.depth_view,
                target_size: [self.physical_size.0, self.physical_size.1],
                logical_size,
                scale_factor: scale,
                quality_tier: config.quality_tier,
                hdr: config.hdr,
            },
        ) {
            log::warn!("UnifiedRuntimeUiPass render error: {err:?}");
        }
    }
}
