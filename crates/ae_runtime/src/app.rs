// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone editor-free desktop player shell executing compiled worlds from `.aepak`
//! or workspace folders over shared [`ae_app::RenderHost`] and [`ae_app::SimulationHost`].

use crate::world_loader::{
    LoadedRuntimeWorld, RuntimeLaunchArgs, discover_vfs_and_entry, load_world_into_runtime,
};
use ae_2d::ActiveDimensionMode;
use ae_app::{
    CoreWorld, PauseTransition, PlayFrameParams, RenderHost, SimulationHost, prepare_2d_overlay,
};
use ae_audio::AudioManager;
use ae_camera::ViewportRect;
use ae_input::{ActionMap, InputManager, KeyCode};
use ae_physics::PhysicsWorld;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::{OverlayRenderer, RenderFrameParams, RenderOptions, RenderState};
use ae_time::FramePacer;
use ae_ui::{OverlayTouchPhase, RuntimeHudOverlay, RuntimePauseAction};
use std::collections::HashSet;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorGrabMode, Window, WindowAttributes, WindowId};

/// Complete editor-free runtime game session composed from [`ae_app`] modular hosts.
pub struct RuntimeSession {
    core: CoreWorld,
    render: RenderHost,
    sim: SimulationHost,
    window: Arc<Window>,
    hud_overlay: RuntimeHudOverlay,
    ui_platform: ae_app::UiPlatformServices,
    platform_state: crate::platform_bridge::RuntimePlatformState,
    world_info: LoadedRuntimeWorld,
    mouse_sensitivity: f32,
    start_instant: std::time::Instant,
    script_cursor_lock_override: Option<bool>,
    is_cursor_grabbed: bool,
    last_cursor_pos: (f64, f64),
    should_exit: bool,
}

impl RuntimeSession {
    /// Initializes WGPU rendering, mounts VFS/PAK resources, spawns the entry world,
    /// and attaches statically linked gameplay logic.
    ///
    /// # Errors
    /// Returns an error string if graphics adapter initialization or world decoding fails.
    pub async fn new(
        window: Arc<Window>,
        args: &RuntimeLaunchArgs,
        embedded_pak: Option<&'static [u8]>,
    ) -> Result<Self, String> {
        let win_size = window.inner_size();
        let (mut render_state, camera) =
            RenderState::new(Arc::clone(&window), win_size.width, win_size.height, false).await?;
        let scale = window.scale_factor() as f32;
        render_state.graphics_settings.fps_limit =
            ae_renderer::graphics_settings::FpsLimit::Limit60;
        let mut hud_overlay = RuntimeHudOverlay::new(
            &render_state.device,
            &render_state.queue,
            render_state.config.format,
            (win_size.width, win_size.height),
            scale,
        );
        hud_overlay
            .unified_ui_mut()
            .player_router_mut()
            .bind_keyboard_mouse(ae_ui::flow::LocalPlayerId(0));

        let (vfs, entry_world, save_games_dir) = discover_vfs_and_entry(args, embedded_pak)?;
        let mut world = ae_ecs::World::new();
        let mut asset_manager = AssetManager::new();
        let mut physics_world: Option<PhysicsWorld> = None;

        let (world_info, streaming) = load_world_into_runtime(
            vfs,
            &entry_world,
            save_games_dir,
            crate::world_loader::RuntimeWorldLoadParams {
                render_state: &mut render_state,
                camera: &camera,
                asset_manager: &mut asset_manager,
                world: &mut world,
                physics_world: &mut physics_world,
            },
        )?;

        let dimension_mode = if world_info.is_2d {
            ActiveDimensionMode::Mode2D
        } else {
            ActiveDimensionMode::Mode3D
        };

        let render = RenderHost::new(
            render_state,
            asset_manager,
            camera,
            world_info.cell_size,
            dimension_mode,
        );

        let mut input = InputManager::new();
        input.set_touch_viewport(win_size.width, win_size.height, f64::from(scale));
        if let Ok(raw_input) = streaming.vfs().read_bytes("Config/input.json") {
            match std::str::from_utf8(&raw_input)
                .map_err(|e| e.to_string())
                .and_then(ActionMap::from_json)
            {
                Ok(action_map) => {
                    log::info!("Loaded custom ActionMap '{}'", action_map.name);
                    input.action_map = action_map;
                }
                Err(err) => log::warn!("Ignoring invalid Config/input.json: {err}"),
            }
        }

        let mut audio_manager = AudioManager::new();
        audio_manager.set_vfs_provider(Some(Arc::clone(streaming.vfs())));
        let mask_report = ae_app::load_hit_masks_from_vfs(
            streaming.vfs().as_ref(),
            hud_overlay.unified_ui_mut().alpha_masks_mut(),
        );
        if mask_report.loaded > 0 || mask_report.failed > 0 {
            log::info!(
                "Loaded {} CPU alpha hit mask(s) from VFS ({} failed)",
                mask_report.loaded,
                mask_report.failed
            );
        }

        let mut sim = SimulationHost::new(audio_manager, Some(streaming), !world_info.is_2d);
        ae_app::configure_script_backends(&mut sim, ae_app::WasmVmPreference::Wasmi);
        sim.physics_world = physics_world;

        let profile = if cfg!(target_os = "android") {
            ae_app::PlatformUiProfile::AndroidMobile
        } else {
            ae_app::PlatformUiProfile::Desktop
        };
        let mut platform_state = crate::platform_bridge::RuntimePlatformState::new(
            profile,
            [win_size.width, win_size.height],
            scale,
        );
        platform_state.handle_window_resize(
            u64::from(window.id()),
            [win_size.width, win_size.height],
            f64::from(scale),
        );
        hud_overlay
            .unified_ui_mut()
            .set_safe_area(platform_state.display.effective_safe_area());

        let core = CoreWorld::with_loaded(world, input, world_info.world_guid);

        Ok(Self {
            core,
            render,
            sim,
            window,
            hud_overlay,
            ui_platform: ae_app::UiPlatformServices::new(),
            platform_state,
            world_info,
            mouse_sensitivity: 0.005,
            start_instant: std::time::Instant::now(),
            script_cursor_lock_override: None,
            is_cursor_grabbed: false,
            last_cursor_pos: (0.0, 0.0),
            should_exit: false,
        })
    }

    fn sync_platform_safe_area(&mut self) {
        self.hud_overlay
            .unified_ui_mut()
            .set_safe_area(self.platform_state.display.effective_safe_area());
    }

    fn set_cursor_grab(&mut self, grabbed: bool) {
        if self.is_cursor_grabbed == grabbed {
            return;
        }
        let mode = if grabbed {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        if self.window.set_cursor_grab(mode).is_err() && grabbed {
            let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
        }
        self.window.set_cursor_visible(!grabbed);
        self.is_cursor_grabbed = grabbed;
    }

    fn step_frame(&mut self) {
        if self.render.render_state.size.width == 0 || self.render.render_state.size.height == 0 {
            return;
        }
        self.core.time.tick();

        let _ = self
            .sim
            .step_fixed_physics(&mut self.core, &self.render, true);
        self.sim
            .sync_dirty_physics(&mut self.core.world, &mut self.render);

        let play_secs = self.start_instant.elapsed().as_secs();
        let pause_transition = self.sim.step_play_frame(
            &mut self.core,
            &mut self.render,
            &PlayFrameParams {
                mouse_sensitivity: self.mouse_sensitivity,
                save_games_dir: &self.world_info.save_games_dir,
                cell_size: self.world_info.cell_size,
                play_time_secs: play_secs,
                streaming_budget_per_frame: 4,
                tick_scripts: true,
            },
        );

        if let Some(locked) = self.sim.take_script_cursor_lock_request() {
            self.script_cursor_lock_override = Some(locked);
            if !pause_transition.is_paused() {
                self.set_cursor_grab(locked);
            }
        }

        match pause_transition {
            PauseTransition::EnteredPause => self.set_cursor_grab(false),
            PauseTransition::ExitedPause => {
                let locked = self.script_cursor_lock_override.unwrap_or_else(|| {
                    self.sim
                        .camera_wants_cursor_lock(&self.core.world, self.world_info.is_2d)
                });
                self.set_cursor_grab(locked);
            }
            PauseTransition::Unchanged { .. } => {}
        }

        self.render_frame();
        let _ = self.ui_platform.flush(&mut self.sim.audio_manager);
        self.sim.flush_script_logs_to_log();
        self.core.input.end_frame();
    }

    /// Borrows the injected desktop/Android clipboard driver for runtime UI text inputs.
    pub fn ui_clipboard_mut(&mut self) -> &mut dyn ae_ui_core::UiClipboard {
        &mut self.ui_platform.clipboard
    }

    /// Borrows platform display metrics, safe-area insets, IME buffer, and XR ray projection.
    pub fn platform_state(&self) -> &crate::platform_bridge::RuntimePlatformState {
        &self.platform_state
    }

    /// Mutably borrows platform display metrics, safe-area insets, IME buffer, and XR ray projection.
    pub fn platform_state_mut(&mut self) -> &mut crate::platform_bridge::RuntimePlatformState {
        &mut self.platform_state
    }

    fn render_frame(&mut self) {
        let live_size = self.window.inner_size();
        if live_size.width > 0
            && live_size.height > 0
            && (live_size.width != self.render.render_state.size.width
                || live_size.height != self.render.render_state.size.height)
        {
            self.render
                .resize_dimensions(live_size.width, live_size.height);
        }
        let empty_selected = HashSet::new();
        let prepared = self.render.prepare_scene(ae_app::PrepareSceneParams {
            world: &mut self.core.world,
            resources: &mut self.core.resources,
            event_bus: &self.core.event_bus,
            selected_entities: &empty_selected,
            primary_selected: None,
            physics_active: !self.sim.state_manager.is_paused(),
            wireframe_enabled: false,
        });
        if !self.sim.physics_sync_dirty {
            let rev_before = self.core.world.structural_revision();
            ae_transform::clear_transform_dirty(&mut self.core.world);
            if self.core.world.structural_revision() != rev_before {
                self.render
                    .render_state
                    .acknowledge_marker_cleanup_if_3d(self.core.world.structural_revision());
            }
        }

        let is_paused = self.sim.state_manager.is_paused();
        let pause_action = self
            .hud_overlay
            .prepare_and_poll_action(&self.core.world, is_paused);

        let sprite_overlay = prepare_2d_overlay(
            self.render.sprite_2d.as_mut(),
            &self.render.render_state,
            &self.core.world,
            &self.render.camera,
            &self.render.asset_manager,
            prepared.render_enabled,
            prepared.is_2d,
        );

        let mut overlays: Vec<&dyn OverlayRenderer> = Vec::new();
        if let Some(ref ov) = sprite_overlay {
            overlays.push(ov);
        }

        let options = RenderOptions {
            grid_enabled: false,
            grid_scale: 1.0,
            wireframe_enabled: false,
            scale_factor: self.window.scale_factor() as f32,
            delta_time: self.core.time.delta_time,
            is_2d_mode: prepared.is_2d,
        };

        let sz = self.window.inner_size();
        let sc = self.window.scale_factor().max(1e-4) as f32;
        let _ = self.sim.ui_runtime.sync_pass_layer_and_anchors(
            &mut self.core.world,
            self.hud_overlay.unified_ui_mut(),
            self.render.camera.build_view_projection_matrix().into(),
            ae_plugin_api::UiRect::new(0.0, 0.0, sz.width as f32 / sc, sz.height as f32 / sc),
        );
        if let Some(&a11y) = self
            .core
            .resources
            .get::<ae_ui::core::UiAccessibilitySettings>()
        {
            self.hud_overlay.unified_ui_mut().set_accessibility(a11y);
        }
        if !self.render.asset_manager.texture_path_map.is_empty() {
            let vfs_ref = self.sim.streaming.as_ref().map(|s| s.vfs().as_ref());
            let _ = ae_app::sync_ui_textures_and_sprite_guids(
                &self.render.render_state.device,
                &self.render.asset_manager,
                vfs_ref,
                self.hud_overlay.unified_ui_mut(),
            );
        }
        let gs = self.render.render_state.graphics_settings;
        let ui_quality = ae_ui::ui_quality_tier_from_render_flags(
            gs.msaa_samples,
            gs.shadow_enabled,
            gs.bloom_enabled,
        );
        let ui_hdr = ae_ui::ui_hdr_for_format(self.render.render_state.config.format);

        let hud_overlay = &mut self.hud_overlay;
        let world_ref = &self.core.world;
        let mut ui_cb = |device: &wgpu::Device,
                         queue: &wgpu::Queue,
                         encoder: &mut wgpu::CommandEncoder,
                         surface_view: &wgpu::TextureView,
                         viewport_target: Option<&ae_renderer::render::ViewportTexture>,
                         _surface_size: (u32, u32)| {
            hud_overlay.render(
                device,
                queue,
                encoder,
                surface_view,
                world_ref,
                ae_ui::OverlayRenderConfig {
                    quality_tier: ui_quality,
                    hdr: ui_hdr,
                    color_texture: viewport_target.map(|vt| &vt.texture),
                },
            );
            // Zero rect keeps rendering directly onto surface_view without offscreen viewport allocation
            ViewportRect::default()
        };

        let render_res = self.render.render_state.render(RenderFrameParams {
            scene: &mut self.render.reusable_scene,
            camera: &self.render.camera,
            overlays: &overlays,
            editor_overlays: &[],
            viewport_passes: &[],
            asset_manager: &self.render.asset_manager,
            enabled_modules: &self.core.event_bus.enabled_modules,
            options: &options,
            ui_renderer: Some(&mut ui_cb),
        });
        if render_res.is_ok() {
            self.hud_overlay.unified_ui_mut().notify_submitted();
        }
        for (ent, kind, _player) in self.hud_overlay.drain_pending_events() {
            let name = match kind {
                ae_ui::flow::UiEventKind::Click { .. } => "click",
                ae_ui::flow::UiEventKind::PointerDown { .. } => "pointer_down",
                ae_ui::flow::UiEventKind::PointerUp { .. } => "pointer_up",
                _ => continue,
            };
            ae_app::simulation_host::ui::dispatch_ui_pointer_action(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                ent.to_bits().get(),
                name.to_owned(),
            );
        }
        drop(overlays);

        match pause_action {
            RuntimePauseAction::Resume => {
                self.sim.state_manager.pop();
                let mut cmd = ae_ecs::EntityCommandBuffer::new();
                self.sim.state_manager.update(
                    &mut self.core.world,
                    &mut self.core.event_bus,
                    &mut cmd,
                    0.0,
                );
                cmd.apply(&mut self.core.world);
                if self
                    .sim
                    .camera_wants_cursor_lock(&self.core.world, prepared.is_2d)
                {
                    self.set_cursor_grab(true);
                }
                self.core.input.clear_mouse_delta();
            }
            RuntimePauseAction::Exit => {
                self.should_exit = true;
            }
            RuntimePauseAction::None => {}
        }
    }
}

struct DesktopPlayerApp {
    args: RuntimeLaunchArgs,
    embedded_pak: Option<&'static [u8]>,
    #[cfg(target_os = "android")]
    android_app: Option<android_activity::AndroidApp>,
    session: Option<RuntimeSession>,
    frame_pacer: FramePacer,
}

impl ApplicationHandler for DesktopPlayerApp {
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(session) = self.session.as_mut() {
            session.core.input.clear_pressed_keys();
            session.set_cursor_grab(false);
            session.render.suspend_surface();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(session) = self.session.as_mut() {
            if session.render.has_surface() {
                return;
            }
            let attrs = WindowAttributes::default()
                .with_title("Aeon Engine Runtime")
                .with_maximized(!cfg!(target_os = "android"));
            let Ok(win) = event_loop.create_window(attrs) else {
                event_loop.exit();
                return;
            };
            let window = Arc::new(win);
            let size = window.inner_size();
            let scale = window.scale_factor();
            if let Err(err) =
                session
                    .render
                    .recreate_surface(Arc::clone(&window), size.width, size.height)
            {
                log::error!("Failed to recreate WGPU surface on resume: {err}");
                event_loop.exit();
                return;
            }
            session
                .hud_overlay
                .resize((size.width, size.height), scale as f32);
            session
                .core
                .input
                .set_touch_viewport(size.width, size.height, scale);
            session.window = window;
            session.window.request_redraw();
            self.frame_pacer.reset();
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("Aeon Engine Runtime")
            .with_maximized(!cfg!(target_os = "android"));
        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let window = Arc::new(win);
        match pollster::block_on(RuntimeSession::new(window, &self.args, self.embedded_pak)) {
            Ok(session) => {
                self.session = Some(session);
                self.frame_pacer.reset();
            }
            Err(err) => {
                log::error!("Runtime initialization failed: {err}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let is_paused = session.sim.state_manager.is_paused();
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                let scale = session.window.scale_factor();
                #[cfg(target_os = "android")]
                if let Some(ref android_app) = self.android_app {
                    session.platform_state.sync_from_android_app(android_app);
                }
                session.platform_state.handle_window_resize(
                    u64::from(session.window.id()),
                    [size.width, size.height],
                    scale,
                );
                session.sync_platform_safe_area();
                session.render.resize_dimensions(size.width, size.height);
                session
                    .hud_overlay
                    .resize((size.width, size.height), scale as f32);
                session
                    .core
                    .input
                    .set_touch_viewport(size.width, size.height, scale);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let size = session.window.inner_size();
                session
                    .platform_state
                    .handle_scale_factor_changed(u64::from(session.window.id()), scale_factor);
                session.sync_platform_safe_area();
                session
                    .hud_overlay
                    .resize((size.width, size.height), scale_factor as f32);
                session
                    .core
                    .input
                    .set_touch_viewport(size.width, size.height, scale_factor);
            }
            WindowEvent::Ime(ime) => {
                session.platform_state.handle_winit_ime(ime);
            }
            WindowEvent::Focused(false) => {
                session.platform_state.display.clear_soft_keyboard();
                session.core.input.clear_pressed_keys();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    if code == KeyCode::Escape && event.state == ElementState::Pressed {
                        session.set_cursor_grab(false);
                    }
                    session.core.input.process_key_event(code, event.state);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                session.last_cursor_pos = (position.x, position.y);
                let _hovered = session.hud_overlay.handle_runtime_pointer_moved(
                    &session.core.world,
                    position.x,
                    position.y,
                    is_paused,
                );
                session.window.set_cursor(map_ui_cursor_icon(
                    session.hud_overlay.unified_ui_mut().active_cursor().shape,
                ));
                session
                    .core
                    .input
                    .process_cursor_moved(position.x, position.y);
            }
            WindowEvent::Touch(touch) => {
                let size = session.window.inner_size();
                let scale = session.window.scale_factor();
                session
                    .core
                    .input
                    .set_touch_viewport(size.width, size.height, scale);
                let consumed_ui = session
                    .hud_overlay
                    .handle_runtime_touch_event(
                        &session.core.world,
                        to_overlay_touch_phase(touch.phase),
                        touch.id,
                        touch.location.x,
                        touch.location.y,
                        is_paused,
                    )
                    .is_some();
                if !is_paused && !consumed_ui {
                    session.core.input.process_touch_event(touch);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                    winit::event::MouseScrollDelta::PixelDelta(pos) => {
                        (pos.x as f32 * 0.02, pos.y as f32 * 0.02)
                    }
                };
                session.core.input.process_mouse_wheel(dx, dy);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button_idx = match button {
                    winit::event::MouseButton::Left => Some(0_u8),
                    winit::event::MouseButton::Right => Some(1_u8),
                    winit::event::MouseButton::Middle => Some(2_u8),
                    _ => None,
                };
                let ui_hit = if let Some(idx) = button_idx {
                    session
                        .hud_overlay
                        .handle_runtime_mouse_button(
                            &session.core.world,
                            session.last_cursor_pos.0,
                            session.last_cursor_pos.1,
                            idx,
                            state == ElementState::Pressed,
                            is_paused,
                        )
                        .is_some()
                } else {
                    false
                };
                if button == winit::event::MouseButton::Left
                    && state == ElementState::Pressed
                    && !ui_hit
                    && !session.is_cursor_grabbed
                    && session
                        .sim
                        .camera_wants_cursor_lock(&session.core.world, session.world_info.is_2d)
                    && !is_paused
                {
                    session.set_cursor_grab(true);
                }
                if !ui_hit {
                    session.core.input.process_mouse_button_event(button, state);
                }
            }
            WindowEvent::RedrawRequested => {
                session.step_frame();
                if session.should_exit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let Some(session) = self.session.as_mut()
            && let DeviceEvent::MouseMotion { delta } = event
        {
            session
                .core
                .input
                .add_mouse_delta(delta.0 as f32, delta.1 as f32);
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(session) = self.session.as_ref() {
            let target_fps = session
                .render
                .render_state
                .graphics_settings
                .fps_limit
                .target_hz();
            if let Some(remaining) = self.frame_pacer.remaining_sleep_for_fps(target_fps) {
                spin_sleep::sleep(remaining);
            }
            self.frame_pacer.reset();
            session.window.request_redraw();
        }
    }
}

/// Runs the standalone editor-free desktop player window event loop.
///
/// # Errors
/// Returns a diagnostic string if `winit` event loop creation or execution fails.
pub fn run_desktop_player(
    args: RuntimeLaunchArgs,
    embedded_pak: Option<&'static [u8]>,
) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("EventLoop init failed: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = DesktopPlayerApp {
        args,
        embedded_pak,
        #[cfg(target_os = "android")]
        android_app: None,
        session: None,
        frame_pacer: FramePacer::new(),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("EventLoop error: {e}"))
}

/// Runs the standalone Android `GameActivity` player event loop backed by `AssetManager` VFS
/// and internal storage save routing.
///
/// # Errors
/// Returns a diagnostic string if APK asset loading, event loop construction, or execution fails.
#[cfg(target_os = "android")]
pub fn run_android_player(
    android_app: android_activity::AndroidApp,
    embedded_pak: Option<&'static [u8]>,
) -> Result<(), String> {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let args = crate::world_loader::launch_args_from_android_app(&android_app)?;
    let event_loop = EventLoop::builder()
        .with_android_app(android_app.clone())
        .build()
        .map_err(|e| format!("Android EventLoop init failed: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = DesktopPlayerApp {
        args,
        embedded_pak,
        android_app: Some(android_app),
        session: None,
        frame_pacer: FramePacer::new(),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("Android EventLoop error: {e}"))
}

#[inline]
const fn to_overlay_touch_phase(phase: TouchPhase) -> OverlayTouchPhase {
    match phase {
        TouchPhase::Started => OverlayTouchPhase::Started,
        TouchPhase::Moved => OverlayTouchPhase::Moved,
        TouchPhase::Ended => OverlayTouchPhase::Ended,
        TouchPhase::Cancelled => OverlayTouchPhase::Cancelled,
    }
}

#[inline]
const fn map_ui_cursor_icon(shape: ae_ui::core::UiCursorShape) -> winit::window::CursorIcon {
    use ae_ui::core::UiCursorShape;
    use winit::window::CursorIcon;
    match shape {
        UiCursorShape::Default | UiCursorShape::Custom(_) => CursorIcon::Default,
        UiCursorShape::Pointer => CursorIcon::Pointer,
        UiCursorShape::Text => CursorIcon::Text,
        UiCursorShape::ResizeHorizontal => CursorIcon::EwResize,
        UiCursorShape::ResizeVertical => CursorIcon::NsResize,
        UiCursorShape::ResizeDiagonal => CursorIcon::NwseResize,
        UiCursorShape::Grab => CursorIcon::Grab,
        UiCursorShape::Grabbing => CursorIcon::Grabbing,
        UiCursorShape::Crosshair => CursorIcon::Crosshair,
        UiCursorShape::NotAllowed => CursorIcon::NotAllowed,
    }
}
