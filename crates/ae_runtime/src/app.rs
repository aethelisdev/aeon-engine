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
use ae_input::{ActionMap, InputManager};
use ae_physics::PhysicsWorld;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::{OverlayRenderer, RenderFrameParams, RenderOptions, RenderState};
use ae_time::FramePacer;
use ae_ui::{RuntimeHudOverlay, RuntimePauseAction};
use std::collections::HashSet;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

/// Complete editor-free runtime game session composed from [`ae_app`] modular hosts.
pub struct RuntimeSession {
    pub(crate) core: CoreWorld,
    pub(crate) render: RenderHost,
    pub(crate) sim: SimulationHost,
    pub(crate) window: Arc<Window>,
    pub(crate) hud_overlay: RuntimeHudOverlay,
    pub(crate) ui_platform: ae_app::UiPlatformServices,
    ui_a11y: ae_app::UiAccessibilityHost,
    screen_reader: ae_ui_platform_a11y::OsScreenReaderAdapter,
    os_tts: ae_ui_platform_a11y::OsTtsBackend,
    pub(crate) platform_state: crate::platform_bridge::RuntimePlatformState,
    pub(crate) live_push_receiver: Option<crate::live_push::TcpLivePushReceiver>,
    pub(crate) world_info: LoadedRuntimeWorld,
    mouse_sensitivity: f32,
    start_instant: std::time::Instant,
    script_cursor_lock_override: Option<bool>,
    pub(crate) is_cursor_grabbed: bool,
    pub(crate) last_cursor_pos: (f64, f64),
    pub(crate) active_custom_cursor_slot: Option<u64>,
    pub(crate) custom_cursors: std::collections::HashMap<u64, winit::window::CustomCursor>,
    pub(crate) secondary_hud_targets:
        std::collections::BTreeMap<u64, crate::secondary_hud::SecondaryWindowHudTarget>,
    secondary_hud_plans: Vec<ae_app::platform_display::SecondaryHudPassPlan>,
    should_exit: bool,
}

impl RuntimeSession {
    /// Initializes WGPU rendering, mounts VFS/PAK resources, spawns the entry world,
    /// and attaches statically linked gameplay logic.
    ///
    /// # Errors
    /// Returns an error string if graphics adapter initialization or world decoding fails.
    pub async fn new(
        event_loop: &winit::event_loop::ActiveEventLoop,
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
        ae_ui::preload_system_fonts_in_background();
        hud_overlay
            .unified_ui_mut()
            .set_widget_registry(ae_app::simulation_host::ui::app_ui_widget_registry());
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
        let mut sim = SimulationHost::new(audio_manager, Some(streaming), !world_info.is_2d);
        let mut ui_a11y = ae_app::UiAccessibilityHost::new();
        let loaded_a11y = crate::world_loader::load_runtime_ui_vfs_metadata(
            &mut hud_overlay,
            &mut sim,
            &mut world,
            (&render.render_state.device, &render.render_state.queue),
            &mut ui_a11y,
        );
        ae_app::configure_script_backends(&mut sim, ae_app::WasmVmPreference::Wasmi);
        sim.physics_world = physics_world;

        let profile = args.ui_profile.unwrap_or({
            if cfg!(target_os = "android") {
                ae_app::PlatformUiProfile::AndroidMobile
            } else {
                ae_app::PlatformUiProfile::Desktop
            }
        });
        let mut platform_state = crate::platform_bridge::RuntimePlatformState::new(
            profile,
            [win_size.width, win_size.height],
            scale,
        );
        if profile == ae_app::PlatformUiProfile::Foldable {
            let log_w = (win_size.width as f32 / scale).max(64.0);
            let log_h = (win_size.height as f32 / scale).max(64.0);
            let mid_x = log_w * 0.5;
            platform_state.display.foldable_hinge =
                Some(ae_app::platform_display::FoldableHingeRegion {
                    rect: ae_plugin_api::UiRect::new(mid_x - 16.0, 0.0, mid_x + 16.0, log_h),
                    vertical: true,
                    occluding: true,
                });
        }
        platform_state.handle_window_resize(
            u64::from(window.id()),
            [win_size.width, win_size.height],
            f64::from(scale),
        );
        hud_overlay
            .unified_ui_mut()
            .set_safe_area(platform_state.display.effective_safe_area());

        let mut core = CoreWorld::with_loaded(world, input, world_info.world_guid);
        if let Some(a11y_settings) = loaded_a11y {
            core.resources.insert(a11y_settings);
        }
        let live_push_receiver = if args.disable_live_push {
            None
        } else {
            let bind_addr = args.live_push_addr.clone().unwrap_or_else(|| {
                format!("127.0.0.1:{}", crate::live_push::DEFAULT_LIVE_PUSH_PORT)
            });
            match crate::live_push::TcpLivePushReceiver::bind(&bind_addr) {
                Ok(rx) => {
                    log::info!("AETP live-push receiver listening on {}", rx.local_addr());
                    Some(rx)
                }
                Err(err) => {
                    log::warn!("AETP live-push listener disabled on {bind_addr}: {err}");
                    None
                }
            }
        };

        let screen_reader = ae_ui_platform_a11y::OsScreenReaderAdapter::new(event_loop, &window);
        let os_tts = ae_ui_platform_a11y::OsTtsBackend::new();
        Ok(Self {
            core,
            render,
            sim,
            window,
            hud_overlay,
            ui_platform: ae_app::UiPlatformServices::new(),
            ui_a11y,
            screen_reader,
            os_tts,
            platform_state,
            live_push_receiver,
            world_info,
            mouse_sensitivity: 0.005,
            start_instant: std::time::Instant::now(),
            script_cursor_lock_override: None,
            is_cursor_grabbed: false,
            last_cursor_pos: (0.0, 0.0),
            active_custom_cursor_slot: None,
            custom_cursors: std::collections::HashMap::new(),
            secondary_hud_targets: std::collections::BTreeMap::new(),
            secondary_hud_plans: Vec::new(),
            should_exit: false,
        })
    }

    /// Polls incoming `AETP` hot-reload packets and applies valid updates to the active world.
    pub fn poll_live_push(&mut self) -> usize {
        self.poll_live_push_inner()
    }

    fn step_frame(&mut self) {
        if self.render.render_state.size.width == 0 || self.render.render_state.size.height == 0 {
            return;
        }
        self.core.time.tick();
        self.poll_live_push();

        let _ = self
            .sim
            .step_fixed_physics(&mut self.core, &self.render, true);
        self.sim
            .sync_dirty_physics(&mut self.core.world, &mut self.render);

        let a11y_settings = self
            .core
            .resources
            .get::<ae_ui::core::UiAccessibilitySettings>()
            .copied()
            .unwrap_or(ae_ui::core::UiAccessibilitySettings::DEFAULT);
        self.sim.ui_runtime.reduce_motion = a11y_settings.reduce_motion;
        self.sim.ui_runtime.pseudo_localization = a11y_settings.pseudo_localization;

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

        ae_app::simulation_host::ui::sync_layer_stack_bidirectional(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            self.hud_overlay.unified_ui_mut(),
        );
        self.render_frame();
        self.hud_overlay
            .unified_ui_mut()
            .clear_world_dirty_flags(&mut self.core.world);
        ae_app::simulation_host::ui::sync_all_players_focus(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            self.core.input.active_device(),
            self.hud_overlay.unified_ui(),
        );
        if self.platform_state.sync_text_input_ime_and_viewport(
            &self.window,
            &mut self.core.world,
            &mut self.sim.ui_runtime,
        ) {
            self.sync_platform_safe_area();
        }
        ae_app::simulation_host::ui::step_navigation_and_action_router(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            self.hud_overlay.unified_ui_mut(),
            &self.core.input,
            self.core.time.delta_time,
        );
        for ime in self.platform_state.drain_ime_events() {
            self.sim.ui_runtime.push_ime_event(ime);
        }
        let _ = self.sim.ui_runtime.interaction.drain_ime_events(
            &mut self.core.world,
            &mut self.sim.ui_runtime.pending_ime_events,
            &mut self.ui_platform.clipboard,
            &mut self.sim.ui_runtime.feedback_queue,
        );
        if !self.is_cursor_grabbed {
            let show_os = self.sim.ui_runtime.interaction.cursor_visible()
                && !self.active_custom_cursor_slot.is_some_and(|s| s != 0);
            self.window.set_cursor_visible(show_os);
        }
        let _ = self.ui_platform.flush_queue(
            &mut self.sim.ui_runtime.feedback_queue,
            &mut self.sim.audio_manager,
        );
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

        let sz = self.window.inner_size();
        let sprite_overlay = prepare_2d_overlay(
            self.render.sprite_2d.as_mut(),
            &self.render.render_state,
            &self.core.world,
            &self.render.camera,
            &self.render.asset_manager,
            ae_app::Prepare2DOverlayOptions::without_grid(
                prepared.render_enabled,
                prepared.is_2d,
                self.core.time.delta_time,
                sz.height.max(1),
            ),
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

        let sc = self.window.scale_factor().max(1e-4) as f32;
        self.sim
            .ui_runtime
            .sync_split_and_safe_area_to_pass(&self.core.world, self.hud_overlay.unified_ui_mut());
        self.sim
            .ui_runtime
            .sync_text_animators_to_pass(self.hud_overlay.unified_ui_mut());
        let _ = self.sim.ui_runtime.sync_pass_layer_and_anchors(
            &mut self.core.world,
            self.hud_overlay.unified_ui_mut(),
            self.render.camera.build_view_projection_matrix().into(),
            ae_plugin_api::UiRect::new(0.0, 0.0, sz.width as f32 / sc, sz.height as f32 / sc),
        );
        crate::world_loader::sync_runtime_accessibility(
            &mut self.core,
            &mut self.sim,
            &mut self.hud_overlay,
            &mut self.ui_a11y,
            &mut self.screen_reader,
            &mut self.os_tts,
        );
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
        self.sim.ui_runtime.quality_tier = ui_quality;
        let ui_hdr = ae_ui::ui_hdr_for_format(self.render.render_state.config.format);

        let hud_overlay = &mut self.hud_overlay;
        let world_ref = &self.core.world;
        let mut ui_cb = |frame: ae_renderer::render::UiRenderFrameInfo<'_>| {
            hud_overlay.unified_ui_mut().load_system_fonts();
            hud_overlay.render(
                frame.device,
                frame.queue,
                frame.encoder,
                frame.surface_view,
                world_ref,
                ae_ui::OverlayRenderConfig {
                    quality_tier: ui_quality,
                    hdr: ui_hdr,
                    color_texture: frame.viewport_target.map(|vt| &vt.texture),
                    depth_view: frame.scene_depth_view,
                },
            );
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
        let _ = crate::secondary_hud::sync_and_render_secondary_huds(
            u64::from(self.window.id()),
            &mut self.platform_state.windows,
            &mut self.secondary_hud_plans,
            &mut self.secondary_hud_targets,
            &mut self.hud_overlay,
            crate::secondary_hud::SecondaryHudRenderContext {
                device: &self.render.render_state.device,
                queue: &self.render.render_state.queue,
                world: &self.core.world,
                quality_tier: ui_quality,
                hdr: ui_hdr,
            },
        );
        let scale = self.window.scale_factor().max(1e-4) as f32;
        let ptr_pos = [
            self.last_cursor_pos.0 as f32 / scale,
            self.last_cursor_pos.1 as f32 / scale,
        ];
        let ui_events = self.hud_overlay.drain_pending_events();
        let ui_hovers = self.hud_overlay.drain_hover_transitions();
        ae_app::simulation_host::ui::process_pass_ui_events(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            ui_events,
            ui_hovers,
            ptr_pos,
        );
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
        match pollster::block_on(RuntimeSession::new(
            event_loop,
            window,
            &self.args,
            self.embedded_pak,
        )) {
            Ok(mut session) => {
                #[cfg(target_os = "android")]
                if let Some(ref android_app) = self.android_app {
                    session.platform_state.sync_from_android_app(android_app);
                    session.sync_platform_safe_area();
                }
                session.load_custom_cursors(event_loop);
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
        session.screen_reader.process_event(&session.window, &event);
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
                session.handle_keyboard_event(&event);
            }
            WindowEvent::CursorMoved { position, .. } => {
                session.handle_cursor_moved_event(position.x, position.y, is_paused);
            }
            WindowEvent::Touch(touch) => {
                session.handle_touch_event(touch, is_paused);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                session.handle_mouse_wheel_event(delta);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                session.handle_mouse_input_event(state, button, is_paused);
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
