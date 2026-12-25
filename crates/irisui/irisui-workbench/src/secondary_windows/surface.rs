// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-window GPU surface, retained [`UiTree`], and [`IrisSurfaceHost`] backing one detached OS
//! window. Shares the host application's single `wgpu::Device` and `wgpu::Queue`.

use irisui_core::{IrisSurfaceFrameFlags, Rect, Size, SurfaceRefreshMode, Theme, UiTree};
use irisui_text::TextSystem;
use irisui_wgpu::{IrisSurfaceHost, IrisSurfaceRenderParams};
use irisui_widgets::UiScope;
use irisui_winit::{
    SecondaryWindowEventOutcome, SecondaryWindowId, SecondaryWindowSpec, WinitState,
    dispatch_secondary_window_event, widget_cursor_to_winit,
};
use std::sync::Arc;
use winit::event::WindowEvent;
use winit::window::{Fullscreen, Window};

/// Independent OS window paired with its own `wgpu::Surface`, [`UiTree`], and [`IrisSurfaceHost`].
pub struct SecondaryWindowSurface {
    /// Application-assigned stable window handle.
    pub id: SecondaryWindowId,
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
    /// Active color/typography theme applied to root layout and clear pass.
    pub theme: Theme,
    /// Whether this window should be re-rendered on the next redraw cycle.
    pub needs_redraw: bool,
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
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(device, &config);

        let scale = window.scale_factor();
        let mut tree = UiTree::new();
        tree.theme = theme;
        let mut ui_host = IrisSurfaceHost::new(device, config.format);
        ui_host.set_surface_cache_enabled(false);

        Self {
            id: spec.id,
            window,
            surface,
            config,
            ui_host,
            tree,
            text_system: TextSystem::new(),
            winit_state: WinitState::new(scale),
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

    /// Toggles maximized state on this OS window.
    pub fn toggle_maximize(&self) {
        self.window.set_maximized(!self.window.is_maximized());
    }

    /// Toggles borderless fullscreen state on this OS window.
    pub fn toggle_fullscreen(&self) {
        let next = if self.window.fullscreen().is_some() {
            None
        } else {
            Some(Fullscreen::Borderless(None))
        };
        self.window.set_fullscreen(next);
    }

    /// Reconfigures the swapchain safely when the OS window resizes.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);
        self.needs_redraw = true;
    }

    /// Dispatches a platform [`WindowEvent`] against this window's [`UiTree`] and [`WinitState`].
    pub fn handle_event(
        &mut self,
        device: &wgpu::Device,
        event: &WindowEvent,
    ) -> SecondaryWindowEventOutcome {
        let outcome = dispatch_secondary_window_event(&mut self.tree, &mut self.winit_state, event);
        if let Some((w, h)) = outcome.resized {
            self.resize(device, w, h);
        }
        if let Some(cursor) = outcome.dispatch.cursor {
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

    /// Rebuilds the secondary window's [`UiTree`] declaratively via `build_fn` and presents one
    /// frame onto its independent swapchain surface.
    pub fn render_frame<F>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        build_fn: F,
    ) -> Result<(), String>
    where
        F: FnOnce(&mut UiScope<'_>, Size),
    {
        if self.config.width == 0 || self.config.height == 0 {
            return Ok(());
        }
        let scale = self.window.scale_factor().max(0.25) as f32;
        let logical = self.logical_size();
        self.tree.theme = self.theme;
        let root = match self.tree.root() {
            Some(r) => {
                let _ = self.tree.clear_children(r);
                r
            }
            None => match self.tree.create_root() {
                Ok(r) => r,
                Err(_) => return Ok(()),
            },
        };
        {
            let mut scope = UiScope::new(&mut self.tree, root);
            build_fn(&mut scope, logical);
            scope.finish_layout(Rect::new(0.0, 0.0, logical.width, logical.height));
        }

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
                return Ok(());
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
        let bg = self.theme.panel_bg;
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
        self.needs_redraw = false;
        Ok(())
    }
}
