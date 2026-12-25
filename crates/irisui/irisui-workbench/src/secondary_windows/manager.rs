// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-window OS manager owning all active detached [`SecondaryWindowSurface`] instances and
//! routing `winit` events by `WindowId` without coupling callers to per-window GPU plumbing.

use super::surface::{SecondaryWindowAction, SecondaryWindowFrameCtx, SecondaryWindowSurface};
use irisui_core::Theme;
use irisui_widgets::UiScope;
use irisui_winit::{SecondaryWindowCommand, SecondaryWindowId, SecondaryWindowSpec};
use std::collections::BTreeMap;
use std::sync::Arc;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

/// Borrowed shared GPU handles reused across all secondary OS windows (single device/queue).
pub struct SecondaryWindowGpuHandles<'a> {
    /// Shared `wgpu::Instance` creating per-window swapchain surfaces.
    pub instance: &'a wgpu::Instance,
    /// Shared `wgpu::Device` configuring surfaces and allocating UI buffers.
    pub device: &'a wgpu::Device,
    /// Shared `wgpu::Queue` submitting rendered frames.
    pub queue: &'a wgpu::Queue,
    /// Baseline surface configuration cloned and resized per window.
    pub base_config: &'a wgpu::SurfaceConfiguration,
}

/// Outcome emitted when [`SecondaryWindowManager::dispatch_window_event`] handles one OS event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondaryWindowDispatch {
    /// Event belonged to the main window or an unknown ID.
    Unmatched,
    /// Secondary window handled the event normally.
    Handled {
        /// Owning detached secondary window ID.
        id: SecondaryWindowId,
        /// `true` when the secondary window's UI widgets/chrome consumed the event.
        ui_consumed: bool,
    },
    /// Secondary window requested closing (must not exit the main application).
    CloseRequested(SecondaryWindowId),
    /// Secondary window requested a frame repaint.
    RedrawRequested(SecondaryWindowId),
}

/// Owns every open detached OS window and maps native `winit::window::WindowId` handles back to
/// stable [`SecondaryWindowId`] values.
#[derive(Default)]
pub struct SecondaryWindowManager {
    windows: BTreeMap<SecondaryWindowId, SecondaryWindowSurface>,
    winit_id_map: BTreeMap<WindowId, SecondaryWindowId>,
}

impl SecondaryWindowManager {
    /// Creates an empty secondary window manager.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when `id` corresponds to a live secondary OS window.
    #[must_use]
    pub fn contains(&self, id: SecondaryWindowId) -> bool {
        self.windows.contains_key(&id)
    }

    /// Returns the number of currently open detached OS windows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Returns `true` when no detached OS windows are open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Maps a native `winit` `WindowId` to its owning [`SecondaryWindowId`], if managed here.
    #[must_use]
    pub fn lookup_by_winit_id(&self, winit_id: WindowId) -> Option<SecondaryWindowId> {
        self.winit_id_map.get(&winit_id).copied()
    }

    /// Iterates all live [`SecondaryWindowId`] handles in deterministic order.
    pub fn window_ids(&self) -> impl Iterator<Item = SecondaryWindowId> + '_ {
        self.windows.keys().copied()
    }

    /// Applies one queued [`SecondaryWindowCommand`] against `event_loop` and shared GPU handles.
    pub fn apply_command(
        &mut self,
        event_loop: &ActiveEventLoop,
        gpu: &SecondaryWindowGpuHandles<'_>,
        theme: &Theme,
        command: SecondaryWindowCommand,
    ) -> Result<Option<SecondaryWindowId>, String> {
        match command {
            SecondaryWindowCommand::Open(spec) => {
                self.open_or_focus(event_loop, gpu, &spec, *theme).map(Some)
            }
            SecondaryWindowCommand::Close(id) => {
                self.close(id);
                Ok(None)
            }
            SecondaryWindowCommand::Focus(id) => {
                if let Some(win) = self.windows.get(&id) {
                    win.focus();
                }
                Ok(Some(id))
            }
            SecondaryWindowCommand::SetTitle { id, title } => {
                if let Some(win) = self.windows.get(&id) {
                    win.set_title(&title);
                }
                Ok(Some(id))
            }
        }
    }

    /// Opens a detached OS window for `spec`, or focuses it if `spec.id` is already open.
    pub fn open_or_focus(
        &mut self,
        event_loop: &ActiveEventLoop,
        gpu: &SecondaryWindowGpuHandles<'_>,
        spec: &SecondaryWindowSpec,
        theme: Theme,
    ) -> Result<SecondaryWindowId, String> {
        if let Some(existing) = self.windows.get_mut(&spec.id) {
            existing.set_title(&spec.title);
            existing.focus();
            existing.needs_redraw = true;
            existing.window.request_redraw();
            return Ok(spec.id);
        }
        let window = event_loop
            .create_window(spec.to_window_attributes())
            .map(Arc::new)
            .map_err(|err| {
                format!(
                    "Failed creating secondary OS window '{}': {err}",
                    spec.title
                )
            })?;
        let surface = gpu
            .instance
            .create_surface(Arc::clone(&window))
            .map_err(|err| format!("Failed creating GPU surface for '{}': {err}", spec.title))?;
        let winit_id = window.id();
        let entry = SecondaryWindowSurface::new(
            Arc::clone(&window),
            surface,
            gpu.base_config,
            gpu.device,
            spec,
            theme,
        );
        window.set_visible(true);
        window.request_redraw();
        self.winit_id_map.insert(winit_id, spec.id);
        self.windows.insert(spec.id, entry);
        Ok(spec.id)
    }

    /// Returns a mutable handle to the [`irisui_wgpu::IrisSurfaceHost`] backing `id`, enabling
    /// hosts to register icon atlases or external textures on newly created OS windows.
    #[must_use]
    pub fn ui_host_mut(
        &mut self,
        id: SecondaryWindowId,
    ) -> Option<&mut irisui_wgpu::IrisSurfaceHost> {
        self.windows.get_mut(&id).map(|w| &mut w.ui_host)
    }

    /// Closes and drops a single secondary OS window (its swapchain tears down before return).
    pub fn close(&mut self, id: SecondaryWindowId) -> bool {
        let Some(entry) = self.windows.remove(&id) else {
            return false;
        };
        self.winit_id_map.remove(&entry.window.id());
        drop(entry);
        true
    }

    /// Closes and drops every open secondary OS window (call before dropping the shared `Device`).
    pub fn close_all(&mut self) {
        self.winit_id_map.clear();
        self.windows.clear();
    }

    /// Toggles maximized state on `id` if open.
    pub fn toggle_maximize(&self, id: SecondaryWindowId) {
        if let Some(win) = self.windows.get(&id) {
            win.toggle_maximize();
        }
    }

    /// Toggles borderless fullscreen state on `id` if open.
    pub fn toggle_fullscreen(&self, id: SecondaryWindowId) {
        if let Some(win) = self.windows.get(&id) {
            win.toggle_fullscreen();
        }
    }

    /// Updates theme on all open secondary OS windows when changed and marks them for redraw.
    pub fn set_theme(&mut self, theme: &Theme) {
        for win in self.windows.values_mut() {
            if win.theme != *theme {
                win.theme = *theme;
                win.needs_redraw = true;
                win.window.request_redraw();
            }
        }
    }

    /// Marks one specific open secondary window dirty for repaint.
    pub fn mark_dirty(&mut self, id: SecondaryWindowId) {
        if let Some(win) = self.windows.get_mut(&id) {
            win.needs_redraw = true;
        }
    }

    /// Marks every open secondary window matching `predicate` dirty (zero heap allocations).
    pub fn mark_dirty_where(&mut self, mut predicate: impl FnMut(SecondaryWindowId) -> bool) {
        for (&id, win) in &mut self.windows {
            if predicate(id) {
                win.needs_redraw = true;
            }
        }
    }

    /// Marks every open secondary window dirty.
    pub fn mark_all_dirty(&mut self) {
        for win in self.windows.values_mut() {
            win.needs_redraw = true;
        }
    }

    /// Requests OS repaint on every open secondary window currently flagged dirty.
    pub fn request_pending_redraws(&self) {
        for win in self.windows.values() {
            if win.needs_redraw {
                win.window.request_redraw();
            }
        }
    }

    /// Routes an incoming `winit` [`WindowEvent`] to its owning secondary window if matched.
    pub fn dispatch_window_event(
        &mut self,
        winit_id: WindowId,
        device: &wgpu::Device,
        event: &WindowEvent,
    ) -> SecondaryWindowDispatch {
        let Some(&id) = self.winit_id_map.get(&winit_id) else {
            return SecondaryWindowDispatch::Unmatched;
        };
        let Some(win) = self.windows.get_mut(&id) else {
            return SecondaryWindowDispatch::Unmatched;
        };
        let outcome = win.handle_event(device, event);
        if outcome.close_requested {
            SecondaryWindowDispatch::CloseRequested(id)
        } else if matches!(event, WindowEvent::RedrawRequested) {
            SecondaryWindowDispatch::RedrawRequested(id)
        } else {
            if outcome.needs_redraw {
                win.window.request_redraw();
            }
            SecondaryWindowDispatch::Handled {
                id,
                ui_consumed: outcome.dispatch.is_consumed(),
            }
        }
    }

    /// Rebuilds and presents one frame for secondary window `id` via `build_fn`.
    /// Returns any [`SecondaryWindowAction`] requested by the consumer.
    pub fn render_window<F>(
        &mut self,
        id: SecondaryWindowId,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        build_fn: F,
    ) -> Result<SecondaryWindowAction, String>
    where
        F: FnOnce(&mut UiScope<'_>, &mut SecondaryWindowFrameCtx),
    {
        let Some(win) = self.windows.get_mut(&id) else {
            return Ok(SecondaryWindowAction::None);
        };
        win.render_frame(device, queue, build_fn)
    }
}
