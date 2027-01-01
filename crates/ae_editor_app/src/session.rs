// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular desktop studio session composing [`ae_app`] core/render/simulation hosts with
//! cohesive editor-only gizmo, I/O, and window state groups.

use ae_app::{CoreWorld, RenderHost, SimulationHost};
use ae_core::modules::EngineMode;
use ae_editor::editor_state::EditorState;
use ae_editor::undo_redo::Command;
use ae_renderer::render::RenderState;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc::Receiver};
use winit::window::Window;

/// Dimension-isolated editor gizmos facade re-exported for session callers.
pub use crate::gizmos_host::{EditorGizmos, EditorGizmos2D, EditorGizmos3D, EditorGizmosMode};
/// Re-exported operational mode shared with editor UI panels.
pub use ae_core::modules::EngineMode as ActiveEngineMode;

/// Asynchronous asset import, scene load/export channels, VFS mount, autosave, and texture watcher.
pub struct EditorHostIo {
    /// Unified background dialog picker and `rayon` model/FBX import channels.
    pub import_receivers: Vec<Receiver<ae_assets::AsyncImportResult>>,
    /// Async partitioned world loading receiver.
    pub scene_rx: Option<Receiver<Result<ae_assets::PendingSceneData, String>>>,
    /// Async standalone project export event receiver.
    pub export_rx: Option<Receiver<ae_export::ExportPipelineEvent>>,
    /// Cooperative cancellation flag shared with the running export worker thread.
    pub export_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// When `true`, launches the staged desktop runtime binary after export succeeds.
    pub export_run_after: bool,
    /// Async OS file/folder picker receivers for export output dir, icon, and keystore paths.
    pub export_folder_rx: Vec<Receiver<(crate::actions::export::ExportPickerKind, PathBuf)>>,
    /// Cached GPU texture preview for the detached Export window `App Icon (PNG)` slot.
    pub export_icon_preview: crate::actions::export::ExportIconPreviewCache,
    /// Live texture file modification watcher for Edit-mode hot reload.
    pub texture_watcher: ae_texture::BackgroundTextureWatcher,
    /// Active partitioned `.aeworld` directory for differential `.aechunk` saves.
    pub saved_world_dir: Option<PathBuf>,
    /// Last persisted per-cell CRC32 hashes for differential save skipping.
    pub last_saved_cell_crcs: HashMap<ae_world::SpatialCellCoord, u32>,
    /// Background periodic Edit-mode autosave state.
    pub autosave: ae_scene::EditorAutosaveState,
    /// Active Virtual File System provider.
    pub active_vfs: Option<Arc<dyn ae_world::VfsProvider>>,
    /// TCP/LAN `AETP` sender transmitting live UI hot-reload payloads to a running player.
    pub live_push: crate::live_push_tcp::TcpLivePushTransport,
    /// Monotonic revision counter stamped on outgoing `AETP` live-push payloads.
    pub live_push_revision: u64,
}

/// Cached heavy telemetry readouts throttled to ~30 Hz when the Stats panel is open.
#[derive(Debug, Default, Clone, Copy)]
pub struct CachedHeavyTelemetry {
    /// Timestamp of the last heavy pacing/VRAM/asset-memory computation.
    pub last_sync: Option<std::time::Instant>,
    /// Cached frame pacing percentiles and jitter metrics.
    pub pacing_stats: ae_diagnostic::FramePacingStats,
    /// Cached GPU buffer/texture VRAM breakdown.
    pub vram_stats: ae_diagnostic::VramStats,
    /// Cached resident model memory in megabytes.
    pub memory_models_mb: f32,
    /// Cached resident texture memory in megabytes.
    pub memory_textures_mb: f32,
}

/// Platform window handle, input arbitration, telemetry profiling, mode transitions, and optional MCP inspection.
pub struct EditorWindowState {
    /// Host OS window managed directly by the editor application shell.
    pub window: Arc<Window>,
    /// Current Edit / Play / Pause execution mode.
    pub mode: EngineMode,
    /// Previous frame mode for detecting clean Edit ↔ Play transitions.
    pub previous_mode: EngineMode,
    /// Pointer capture arbiter routing window events between UI overlays and the 3D viewport.
    pub input_arbiter: crate::events::InputArbiter,
    /// Winit-to-IrisUI coordinate and DPI event translator.
    pub winit_state: irisui::winit::WinitState,
    /// Frame timing and CPU/GPU telemetry profiler.
    pub profiler: ae_diagnostic::Profiler,
    /// Cached heavy telemetry readouts avoiding per-frame sort/asset scans when idle.
    pub heavy_telemetry: CachedHeavyTelemetry,
    /// Cached hardware cursor lock state preventing duplicate OS grab/visibility calls.
    pub is_cursor_grabbed: bool,
    /// Last OS viewport cursor icon set by editor navigation/gizmo state to skip duplicate IPC calls.
    pub last_viewport_cursor: Option<winit::window::CursorIcon>,
    /// Optional registered OS custom bitmap cursors keyed by UI texture slot ID.
    pub custom_cursors: std::collections::HashMap<u64, winit::window::CustomCursor>,
    /// Deferred flag requesting OS custom cursor registration on the next `about_to_wait`.
    pub pending_load_custom_cursors: bool,
    /// Native HiDPI scale factor of the detached `Viewport` OS window when open.
    pub detached_viewport_scale: Option<f32>,
    /// Optional localhost JSON-RPC UI/world inspection server (`--inspect`).
    #[cfg(feature = "mcp")]
    pub mcp: Option<ae_mcp::McpSession>,
}

/// Top-level desktop studio composition uniting shared [`ae_app`] hosts with editor subsystems.
pub struct EditorSession {
    /// Authoritative ECS world, resources, events, frame clock, input, and world GUID.
    pub core: CoreWorld,
    /// Shared 3D/2D rendering, spatial grid culling, asset cache, and camera host.
    pub render: RenderHost,
    /// Shared physics, spatial audio, state machine, HUD, plugins, and chunk streaming host.
    pub sim: SimulationHost,
    /// Editor selection, snapping, configuration, scene flags, and Undo/Redo history.
    pub editor: EditorState,
    /// Temporary `+1` GPU asset refcount pins preserving Edit-scene assets across Play transitions.
    pub play_session_pins: ae_scene::StagingAssetPins,
    /// Declarative Iris UI editor workbench coordinator.
    pub ui: ae_editor_ui::ui::EngineUi,
    /// Shared unified runtime UI pass rendering ECS [`UiCanvas`] trees inside the Play viewport.
    pub runtime_ui_pass: ae_ui::UnifiedRuntimeUiPass,
    /// Viewport gizmo, entity icon billboard, and debug collider wireframe overlays.
    pub gizmos: EditorGizmos,
    /// Async I/O queues, differential world tracking, VFS, and hot-reload file watchers.
    pub host_io: EditorHostIo,
    /// Scripting runtime backend selector, live WASM compiler watcher, and `$EDITOR` launcher.
    pub scripting: crate::scripting::EditorScriptingHost,
    /// Shared OS clipboard (`arboard`) and UI audio/haptic feedback services (`U3.2b`).
    pub ui_platform: ae_app::UiPlatformServices,
    /// Shared accessibility host (dyslexia profile, Switch-Access, TTS, AccessKit updates).
    pub ui_a11y: ae_app::UiAccessibilityHost,
    /// Desktop OS screen-reader adapter (`accesskit_winit`) bound to the editor window.
    pub screen_reader: ae_ui_platform_a11y::OsScreenReaderAdapter,
    /// Desktop OS text-to-speech backend (`tts`) fed by UI live regions.
    pub os_tts: ae_ui_platform_a11y::OsTtsBackend,
    /// Window input arbiter, profiling, active mode, cursor grab, and optional MCP server.
    pub window: EditorWindowState,
}

impl EditorSession {
    /// Advances any active multi-frame MCP inspection sequences and drains queued RPC calls.
    pub fn poll_inspect_requests(&mut self) {
        #[cfg(feature = "mcp")]
        if let Some(mut session) = self.window.mcp.take() {
            session.tick(self);
            self.window.mcp = Some(session);
        }
    }

    /// Pushes a command onto editor Undo history.
    pub fn push_undo(&mut self, cmd: Command) {
        ae_editor::history::push_undo(&mut self.editor, cmd);
    }

    /// Borrows the injected desktop clipboard driver (`arboard`) for runtime UI inputs.
    pub fn ui_clipboard_mut(&mut self) -> &mut dyn ae_ui_core::UiClipboard {
        &mut self.ui_platform.clipboard
    }

    /// Asynchronously initializes WGPU rendering, Iris UI, starter 2D/3D scene, editor overlays,
    /// native workspace plugin host, and optional live inspection server.
    ///
    /// # Errors
    /// Returns a diagnostic string when GPU initialization or `--inspect` setup fails.
    pub async fn new(
        event_loop: &winit::event_loop::ActiveEventLoop,
        window: Arc<Window>,
        cli_args: crate::cli::CliArgs,
    ) -> Result<Self, String> {
        let init_size = window.inner_size();
        let enable_3d = !cli_args.mode.is_2d();
        let (render_state, camera) = RenderState::new(
            Arc::clone(&window),
            init_size.width,
            init_size.height,
            enable_3d,
        )
        .await?;
        let mut ui = ae_editor_ui::ui::EngineUi::new(
            &render_state.device,
            &render_state.queue,
            render_state.config.format,
            window.scale_factor() as f32,
        );
        ui.on_window_resized(init_size.width, init_size.height);
        let mut runtime_ui_pass =
            ae_ui::UnifiedRuntimeUiPass::new(&render_state.device, &render_state.queue);
        ae_ui::preload_system_fonts_in_background();
        let shared_ui_registry = ae_app::simulation_host::ui::app_ui_widget_registry();
        ui.set_ui_widget_registry(Arc::clone(&shared_ui_registry));
        runtime_ui_pass.set_widget_registry(shared_ui_registry);

        let debug_format = if cli_args.mode.is_2d() {
            render_state.config.format
        } else {
            render_state.scene_format()
        };
        let gizmos = EditorGizmos::new(
            &render_state.device,
            &render_state.queue,
            render_state.config.format,
            render_state.editor_overlay_msaa_samples(),
            debug_format,
            render_state.scene_msaa_samples(),
            cli_args.mode.is_2d(),
        );

        let mut core = CoreWorld::new();
        if cli_args.mode == ae_2d::mode::ActiveDimensionMode::Mode2D {
            ae_scene::spawn_default_2d_scene(&mut core.world);
            core.resources
                .insert(ae_plugin_api::Physics2DSettings::default());
        } else {
            ae_scene::spawn_default_3d_scene(&mut core.world);
        }

        let editor = EditorState {
            is_2d: cli_args.mode.is_2d(),
            component_registry: ae_scene::scene_component_registry(),
            ..EditorState::default()
        };
        core.time.set_fixed_hz(editor.config.physics_hz);

        let render = RenderHost::new(
            render_state,
            ae_renderer::asset::AssetManager::new(),
            camera,
            200.0,
            cli_args.mode,
        );

        #[cfg(feature = "mcp")]
        let mcp = cli_args
            .inspect_addr
            .as_deref()
            .map(|addr| {
                ae_mcp::McpSession::start(
                    addr,
                    &render.render_state.device,
                    render.render_state.config.format,
                )
            })
            .transpose()?;
        #[cfg(feature = "mcp")]
        if let Some(ref session) = mcp {
            log::info!(
                "🔌 Live inspection server listening on http://{}",
                session.bound_addr()
            );
        }
        #[cfg(not(feature = "mcp"))]
        if cli_args.inspect_addr.is_some() {
            return Err("ae_editor_app was compiled without the 'mcp' feature".to_string());
        }

        let active_vfs: Arc<dyn ae_world::VfsProvider> =
            Arc::new(ae_world::DiskVfsProvider::new("."));
        let mut audio_manager = ae_audio::AudioManager::new();
        audio_manager.set_vfs_provider(Some(Arc::clone(&active_vfs)));

        let mut sim = SimulationHost::new(audio_manager, None, !cli_args.mode.is_2d());
        sim.set_vfs_provider(Some(Arc::clone(&active_vfs)));
        sim.physics_sync_dirty = true;
        let mut scripting = crate::scripting::EditorScriptingHost::new();
        scripting.initialize(&mut sim);

        let mut session = Self {
            core,
            render,
            sim,
            editor,
            play_session_pins: ae_scene::StagingAssetPins::new(),
            ui,
            runtime_ui_pass,
            gizmos,
            host_io: EditorHostIo {
                import_receivers: Vec::new(),
                scene_rx: None,
                export_rx: None,
                export_cancel: None,
                export_run_after: false,
                export_folder_rx: Vec::new(),
                export_icon_preview: crate::actions::export::ExportIconPreviewCache::default(),
                texture_watcher: ae_texture::BackgroundTextureWatcher::default(),
                saved_world_dir: None,
                last_saved_cell_crcs: HashMap::new(),
                autosave: ae_scene::EditorAutosaveState::default(),
                active_vfs: Some(active_vfs),
                live_push: crate::live_push_tcp::TcpLivePushTransport::new(
                    resolve_live_push_target(cli_args.live_push_addr.as_deref()),
                ),
                live_push_revision: 0,
            },
            scripting,
            ui_platform: ae_app::UiPlatformServices::new(),
            ui_a11y: ae_app::UiAccessibilityHost::new(),
            screen_reader: ae_ui_platform_a11y::OsScreenReaderAdapter::new(event_loop, &window),
            os_tts: ae_ui_platform_a11y::OsTtsBackend::new(),
            window: EditorWindowState {
                winit_state: irisui::winit::WinitState::new(window.scale_factor()),
                window,
                mode: EngineMode::Edit,
                previous_mode: EngineMode::Edit,
                input_arbiter: crate::events::InputArbiter::new(),
                profiler: ae_diagnostic::Profiler::with_warmup_frames(4),
                heavy_telemetry: CachedHeavyTelemetry::default(),
                is_cursor_grabbed: false,
                last_viewport_cursor: None,
                custom_cursors: std::collections::HashMap::new(),
                pending_load_custom_cursors: false,
                detached_viewport_scale: None,
                #[cfg(feature = "mcp")]
                mcp,
            },
        };

        if let Ok(cwd) = std::env::current_dir() {
            crate::actions::scene_io::sync_recent_scenes_for_project_root(&mut session, &cwd);
        }
        if cli_args.project_path.is_some()
            && let Some(entry_world) = resolve_project_entry_world(std::path::Path::new("."))
            && let Ok(rx) = ae_scene::begin_async_scene_load(&entry_world, cli_args.mode.is_2d())
        {
            // Keep startup non-blocking so the editor window paints immediately while the
            // entry world parses on rayon; `poll_async_scene_load_result` applies it once ready.
            session.editor.pending_load_path = Some(entry_world);
            session.editor.is_loading_assets = true;
            session.host_io.scene_rx = Some(rx);
        }
        crate::actions::ui_designer::scan_workspace_templates_and_flows(&mut session);

        Ok(session)
    }
}

fn resolve_live_push_target(override_addr: Option<&str>) -> std::net::SocketAddr {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
    if let Some(addr) = override_addr.and_then(|s| s.to_socket_addrs().ok()?.next()) {
        return addr;
    }
    SocketAddr::new(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        crate::live_push_tcp::DEFAULT_LIVE_PUSH_PORT,
    )
}

fn resolve_project_entry_world(project_root: &std::path::Path) -> Option<PathBuf> {
    let manifest_path = project_root.join("aeon_project.json");
    if let Ok(raw) = std::fs::read_to_string(manifest_path)
        && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(entry_rel) = parsed
            .get("entry_scene")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        let candidate = project_root.join(entry_rel);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let fallback = project_root.join(ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL);
    fallback.exists().then_some(fallback)
}

#[cfg(test)]
mod tests {
    use super::resolve_project_entry_world;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn test_resolve_project_entry_world_reads_manifest_and_rejects_missing() {
        let seq = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("ae_session_entry_{seq}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Worlds/CustomWorld")).expect("mkdir custom");

        assert!(resolve_project_entry_world(&root).is_none());

        let custom_world = root.join("Worlds/CustomWorld/world.aeworld");
        fs::write(&custom_world, b"AEWRLD").expect("write dummy world");
        fs::write(
            root.join("aeon_project.json"),
            r#"{"entry_scene":"Worlds/CustomWorld/world.aeworld"}"#,
        )
        .expect("write manifest");

        assert_eq!(resolve_project_entry_world(&root), Some(custom_world));
        let _ = fs::remove_dir_all(&root);
    }
}
