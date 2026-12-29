// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::path::PathBuf;
use std::sync::Arc;

use irisui::core::geometry::{Point, Rect, Size};
use irisui::core::tree::UiTree;
use irisui::layout::LayoutEngine;
use irisui::text::{TextRenderer, TextSystem};
use irisui::wgpu_backend::{DrawCommandList, IrisRenderer};
use irisui::winit::{FramelessWindowHost, WindowDragHost, WindowInterface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::app_render::populate_commands_and_text;
use crate::project::{
    ProjectRegistry, load_project_config, open_in_file_manager, validate_new_project_form,
};
use crate::spawner::launch_engine_and_exit;
use crate::ui::{LAUNCHER_TITLE_BAR_HEIGHT, LauncherAction, LauncherUiState, build_launcher_ui};

/// Main application controller managing Winit event loop, WGPU surface, and Iris UI rendering for the launcher.
pub struct LauncherApp {
    window: Option<Arc<Window>>,
    device: Option<wgpu::Device>,
    queue: Option<wgpu::Queue>,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,

    tree: UiTree,
    layout_engine: LayoutEngine,
    renderer: Option<IrisRenderer>,
    svg_icon_cache: Option<irisui::wgpu_backend::SvgIconCache>,
    text_system: TextSystem,
    text_renderer: Option<TextRenderer>,
    command_list: DrawCommandList,

    cursor_pos: Point,
    screen_size: glam::Vec2,

    registry: ProjectRegistry,
    state: LauncherUiState,
    start_time: std::time::Instant,
    winit_state: irisui::winit::state::WinitState,
    frameless_host: FramelessWindowHost,
    drag_host: WindowDragHost,
    pending_exit: bool,
}

impl Default for LauncherApp {
    fn default() -> Self {
        Self {
            window: None,
            device: None,
            queue: None,
            surface: None,
            surface_config: None,

            tree: UiTree::new(),
            layout_engine: LayoutEngine::new(),
            renderer: None,
            svg_icon_cache: None,
            text_system: TextSystem::new(),
            text_renderer: None,
            command_list: DrawCommandList::new(),

            cursor_pos: Point::new(-1000.0, -1000.0),
            screen_size: glam::Vec2::new(920.0, 580.0),

            registry: ProjectRegistry::load_from_disk(),
            state: LauncherUiState::default(),
            start_time: std::time::Instant::now(),
            winit_state: irisui::winit::state::WinitState::new(1.0),
            frameless_host: FramelessWindowHost::new(),
            drag_host: WindowDragHost::new(),
            pending_exit: false,
        }
    }
}

impl LauncherApp {
    /// Runs the launcher application with an explicit Winit event loop.
    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let event_loop = EventLoop::new()?;
        let mut app = LauncherApp::default();
        event_loop.run_app(&mut app)?;
        Ok(())
    }

    fn init_wgpu(&mut self, window: Arc<Window>) {
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .expect("Failed to create WGPU surface for launcher window");

        let (adapter, device, queue) = pollster::block_on(
            crate::adapter::request_launcher_adapter_and_device(&instance, &surface),
        )
        .unwrap_or_else(|err| {
            panic!("{err}");
        });

        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::AutoVsync) {
            wgpu::PresentMode::AutoVsync
        } else if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Srgb,
        };
        surface.configure(&device, &config);

        let icon_format = irisui::wgpu_backend::IconAtlasFormat::select_for_adapter(&adapter);
        let mut renderer = IrisRenderer::new_with_icon_format(&device, format, icon_format);
        let dpi_scale = window.scale_factor() as f32;
        let mut svg_icon_cache = irisui::wgpu_backend::SvgIconCache::new(
            &device,
            &queue,
            &renderer.icon_pipeline,
            dpi_scale,
        );
        svg_icon_cache.register_catalog(
            ae_icons::IconId::ALL
                .iter()
                .map(|&id| (id as u32, id.svg_bytes())),
        );
        renderer.set_icon_bind_group(Some(svg_icon_cache.bind_group().clone()));
        self.svg_icon_cache = Some(svg_icon_cache);

        let text_renderer = TextRenderer::new(&device, &queue, format);

        self.screen_size = glam::Vec2::new(width as f32, height as f32);
        self.window = Some(window);
        self.device = Some(device);
        self.queue = Some(queue);
        self.surface = Some(surface);
        self.surface_config = Some(config);
        self.renderer = Some(renderer);
        self.text_renderer = Some(text_renderer);
    }

    /// Calculates the appropriate mouse cursor icon based on current cursor position and active UI tab.
    ///
    /// Returns `CursorIcon::Text` when hovering over editable text inputs, `CursorIcon::Pointer` when
    /// hovering over clickable cards/buttons, and `CursorIcon::Default` elsewhere.
    fn compute_cursor_icon(&self) -> winit::window::CursorIcon {
        if let Some(target) = self.tree.hit_test_target(self.cursor_pos) {
            match target.role {
                irisui::core::WidgetRole::Button => winit::window::CursorIcon::Pointer,
                irisui::core::WidgetRole::TextInput => winit::window::CursorIcon::Text,
                _ => winit::window::CursorIcon::Default,
            }
        } else {
            winit::window::CursorIcon::Default
        }
    }

    fn handle_click(&mut self) {
        if let Some(target) = self.tree.hit_test_target(self.cursor_pos) {
            self.tree.event_state.frame_clicked_tag = Some(target.tag);
        }
    }

    fn handle_action(&mut self, action: LauncherAction) {
        match action {
            LauncherAction::None => {}
            LauncherAction::MinimizeWindow => {
                if let Some(ref mut win) = self.window {
                    WindowInterface::minimize(win);
                }
            }
            LauncherAction::ToggleMaximizeWindow => {
                if let Some(ref mut win) = self.window {
                    WindowInterface::toggle_maximize(win);
                    self.state.is_maximized = WindowInterface::is_maximized(win);
                }
            }
            LauncherAction::CloseWindow => {
                self.pending_exit = true;
            }
            LauncherAction::SwitchTab(tab) => {
                self.state.active_tab = tab;
                self.state.is_name_focused = false;
                self.state.projects_status_message = None;
                self.state.status_message = None;
            }
            LauncherAction::BrowseDirectory => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.state.new_project_dir = folder.to_string_lossy().to_string();
                    self.state.status_message = None;
                }
            }
            LauncherAction::OpenExistingProject => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    match load_project_config(&folder) {
                        Ok(config) => {
                            let mode = config.dimension_mode.clone();
                            self.state.projects_status_message = None;
                            self.registry.add_or_touch(config);
                            let _ = launch_engine_and_exit(&folder, &mode);
                        }
                        Err(err) => {
                            self.state.projects_status_message = Some(err);
                        }
                    }
                }
            }
            LauncherAction::RevealInFolder(path) => {
                if let Err(err) = open_in_file_manager(&path) {
                    self.state.projects_status_message = Some(format!("Cannot open folder: {err}"));
                } else {
                    self.state.projects_status_message = None;
                }
            }
            LauncherAction::OpenProject(path, mode) => match load_project_config(&path) {
                Ok(config) => {
                    let launch_mode = config.dimension_mode.clone();
                    self.state.projects_status_message = None;
                    self.registry.add_or_touch(config);
                    let _ = launch_engine_and_exit(&path, &launch_mode);
                }
                Err(_) if !path.join("aeon_project.json").is_file() => {
                    self.state.projects_status_message = Some(format!(
                        "Project not found on disk ({}). Remove it or locate its folder.",
                        path.display()
                    ));
                }
                Err(err) => {
                    self.state.projects_status_message = Some(format!("{err} ({mode})"));
                }
            },
            LauncherAction::CreateAndLaunch {
                name,
                parent_dir,
                mode,
            } => {
                if let Err(err) = validate_new_project_form(&name, &parent_dir) {
                    self.state.status_message = Some(err);
                    return;
                }
                match ProjectRegistry::create_project(&name, &parent_dir, &mode) {
                    Ok(config) => {
                        self.state.status_message = None;
                        self.registry.add_or_touch(config.clone());
                        let path = PathBuf::from(&config.path);
                        let _ = launch_engine_and_exit(&path, &config.dimension_mode);
                    }
                    Err(e) => {
                        self.state.status_message = Some(format!("Error: {e}"));
                    }
                }
            }
            LauncherAction::FocusNameInput(focused) => {
                self.state.is_name_focused = focused;
                self.state.cursor_blink_visible = true;
            }
            LauncherAction::SelectDimensionMode {
                mode,
                status_message,
            } => {
                self.state.selected_mode = mode;
                self.state.status_message = status_message;
            }
            LauncherAction::RemoveRecent(path) => {
                self.registry.remove(&path);
                self.state.projects_status_message = None;
            }
        }
    }

    fn render(&mut self) {
        // Compute cursor blink phase: 530ms visible, 530ms hidden (~1Hz pulse)
        self.state.cursor_blink_visible =
            (self.start_time.elapsed().as_millis() / 530).is_multiple_of(2);

        self.tree.clear();
        let action = build_launcher_ui(
            &mut self.tree,
            &mut self.state,
            &self.registry,
            self.screen_size,
            self.cursor_pos,
        );

        let _ = self.layout_engine.compute_layout(
            &mut self.tree,
            Size::new(self.screen_size.x, self.screen_size.y),
        );

        if action != LauncherAction::None {
            self.handle_action(action);
            self.tree.clear();
            let _ = build_launcher_ui(
                &mut self.tree,
                &mut self.state,
                &self.registry,
                self.screen_size,
                self.cursor_pos,
            );
            let _ = self.layout_engine.compute_layout(
                &mut self.tree,
                Size::new(self.screen_size.x, self.screen_size.y),
            );
            if let Some(ref win) = self.window {
                win.request_redraw();
            }
        }

        self.tree.clear_frame_clicks();

        let (Some(device), Some(queue), Some(surface), Some(renderer), Some(text_renderer)) = (
            self.device.as_ref(),
            self.queue.as_ref(),
            self.surface.as_ref(),
            self.renderer.as_mut(),
            self.text_renderer.as_mut(),
        ) else {
            return;
        };

        let output = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost => {
                if let (Some(device), Some(config)) =
                    (self.device.as_ref(), self.surface_config.as_ref())
                {
                    surface.configure(device, config);
                }
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Timeout => return,
            _ => return,
        };

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Collect quads and text sections with live hover state resolved after layout.
        self.command_list.clear();
        let hovered_target = self.tree.hit_test_target(self.cursor_pos);
        let hovered_id = hovered_target.as_ref().map(|t| t.id);
        let hovered_tag = hovered_target.map(|t| t.tag).filter(|&tag| tag != 0);
        let mut sections = Vec::new();
        if let Some(root_id) = self.tree.root() {
            populate_commands_and_text(
                &self.tree,
                root_id,
                hovered_id,
                hovered_tag,
                &mut self.command_list,
                &mut sections,
            );
        }

        let screen_dim = [self.screen_size.x, self.screen_size.y];
        let (phys_w, phys_h) = self
            .surface_config
            .as_ref()
            .map(|c| (c.width, c.height))
            .unwrap_or((self.screen_size.x as u32, self.screen_size.y as u32));
        let dpi_scale = self
            .window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(1.0);
        let target_is_srgb = self
            .surface_config
            .as_ref()
            .is_some_and(|c| c.format.is_srgb());
        if let Some(cache) = self.svg_icon_cache.as_mut() {
            let grew = irisui::wgpu_backend::resolve_svg_icons_in_command_list(
                device,
                queue,
                &renderer.icon_pipeline,
                cache,
                &mut self.command_list,
                irisui::wgpu_backend::IconResolveParams {
                    dpi_scale,
                    static_icon_layer_limit: ae_icons::FIRST_THUMBNAIL_LAYER,
                    target_is_srgb,
                },
            );
            if grew {
                renderer.set_icon_bind_group(Some(cache.bind_group().clone()));
            }
        }
        renderer.update_icon_physical_screen_size(queue, [phys_w as f32, phys_h as f32]);
        renderer.prepare_command_list(device, queue, screen_dim, &self.command_list);
        text_renderer.prepare(
            device,
            queue,
            &mut self.text_system,
            (self.screen_size.x as u32, self.screen_size.y as u32),
            1.0,
            &sections,
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Launcher Render Encoder"),
        });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Launcher Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.055,
                            g: 0.063,
                            b: 0.086,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            renderer.render_command_list(
                &mut rpass,
                &self.command_list,
                (self.screen_size.x as u32, self.screen_size.y as u32),
            );
            text_renderer.render(&mut rpass);
        }

        queue.submit(Some(encoder.finish()));
        queue.present(output);
    }
}

impl ApplicationHandler for LauncherApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        const AEON_ICON_BYTES: &[u8] = include_bytes!("../../ae_editor_app/assets/icon/aeicon.png");
        let icon = crate::icon::load_icon_from_memory(AEON_ICON_BYTES);

        #[cfg(target_os = "linux")]
        crate::icon::ensure_xdg_desktop_integration(AEON_ICON_BYTES);

        let attributes = Window::default_attributes()
            .with_title("Aeon Engine Hub")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(920.0, 580.0))
            .with_min_inner_size(LogicalSize::new(800.0, 500.0))
            .with_window_icon(icon);

        #[cfg(any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd"
        ))]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;

            let attr = WindowAttributesExtWayland::with_name(
                attributes,
                "com.aeonengine.Launcher",
                "com.aeonengine.Launcher",
            );
            WindowAttributesExtX11::with_name(
                attr,
                "com.aeonengine.Launcher",
                "com.aeonengine.Launcher",
            )
        };

        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .expect("Failed to create launcher window"),
        );
        let scale = window.scale_factor();
        self.frameless_host.set_scale_factor(scale);
        self.drag_host.set_scale_factor(scale);
        self.state.is_maximized = window.is_maximized();
        self.init_wgpu(window.clone());
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let mut frameless_consumed = false;
        let mut drag_consumed = false;
        let is_over_button = matches!(
            self.tree.hit_test_target(self.cursor_pos),
            Some(target) if target.role == irisui::core::WidgetRole::Button
        );

        if let Some(ref mut win) = self.window {
            frameless_consumed = self
                .frameless_host
                .handle_window_event_for_window(win, &event);
            if !frameless_consumed {
                let logical_size = WindowInterface::logical_size(win);
                let drag_rect = Rect::new(0.0, 0.0, logical_size.width, LAUNCHER_TITLE_BAR_HEIGHT);
                if matches!(event, WindowEvent::MouseInput { .. }) && is_over_button {
                    drag_consumed = false;
                } else {
                    drag_consumed = self.drag_host.handle_window_event(win, &event, drag_rect);
                }
            }
        }

        if let Some(ref ui_ev) = self.winit_state.on_window_event(&event) {
            let dispatch = self.tree.dispatch_event(ui_ev);
            if (dispatch.is_consumed() || self.tree.event_state.active_text_edit.is_some())
                && let Some(ref win) = self.window
            {
                win.request_redraw();
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.frameless_host.set_scale_factor(scale_factor);
                self.drag_host.set_scale_factor(scale_factor);
            }
            WindowEvent::Resized(physical_size) => {
                if physical_size.width > 0 && physical_size.height > 0 {
                    let w = physical_size.width;
                    let h = physical_size.height;
                    self.screen_size = glam::Vec2::new(w as f32, h as f32);
                    if let (Some(surface), Some(device), Some(config)) = (
                        self.surface.as_ref(),
                        self.device.as_ref(),
                        self.surface_config.as_mut(),
                    ) && (config.width != w || config.height != h)
                    {
                        config.width = w;
                        config.height = h;
                        surface.configure(device, config);
                    }
                    if let Some(ref win) = self.window {
                        self.state.is_maximized = win.is_maximized();
                        win.request_redraw();
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_pos = Point::new(-1000.0, -1000.0);
                if let Some(ref win) = self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = Point::new(position.x as f32, position.y as f32);
                if !frameless_consumed {
                    let cursor_icon = self.compute_cursor_icon();
                    if let Some(ref win) = self.window {
                        Window::set_cursor(win, cursor_icon);
                    }
                }
                if let Some(ref win) = self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if !frameless_consumed && !drag_consumed {
                    self.handle_click();
                }
                if !frameless_consumed {
                    let cursor_icon = self.compute_cursor_icon();
                    if let Some(ref win) = self.window {
                        Window::set_cursor(win, cursor_icon);
                    }
                }
                if let Some(ref win) = self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(ref win) = self.window {
                    self.state.is_maximized = win.is_maximized();
                    win.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render();
                if self.pending_exit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    /// Event loop pacing and idle control.
    ///
    /// When the text input box is focused, wakes up every 100ms to drive the smooth ~1Hz text cursor
    /// blink animation. When unfocused, drops to `ControlFlow::Wait` for zero CPU consumption.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.tree.event_state.active_text_edit.is_some() || self.state.is_name_focused {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                std::time::Instant::now() + std::time::Duration::from_millis(100),
            ));
            if let Some(ref win) = self.window {
                win.request_redraw();
            }
        } else {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        }
    }
}
