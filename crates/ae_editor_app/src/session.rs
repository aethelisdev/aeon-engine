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

/// Re-exported operational mode shared with editor UI panels.
pub use ae_core::modules::EngineMode as ActiveEngineMode;

/// Cohesive container for viewport-only 3D gizmos, entity icons, and collider wireframes.
pub struct EditorGizmos {
    /// Interactive translation/rotation/scale gizmo state machine.
    pub transform: ae_gizmos::TransformGizmo,
    /// WGPU post-tonemap gizmo handle renderer targeting Pass 3 `editor_overlays`.
    pub renderer: ae_gizmos_render::GizmoRenderer,
    /// Editor sprite/light/camera icon billboard system targeting Pass 3 `editor_overlays`.
    pub billboards: ae_gizmos_render::BillboardSystem,
    /// Wireframe debug collider line renderer targeting Pass 1 depth-tested `overlays` (or 2D pass).
    pub debug: ae_gizmos_render::DebugRenderer,
    /// Render target format currently bound by `debug`'s pipeline (3D HDR vs 2D surface).
    debug_format: wgpu::TextureFormat,
    /// Depth attachment format bound by `debug`'s pipeline (`None` for 2D overlay passes).
    debug_depth: Option<wgpu::TextureFormat>,
    /// MSAA sample count currently bound by `debug`'s pipeline (`1` for 2D, `scene_msaa` for 3D).
    debug_msaa: u32,
    /// Authoritative `curr_isometry` 2D Physics Debugger toggles and selection filters.
    pub physics_2d_debug: ae_2d::physics::Physics2DDebugOptions,
    /// Reusable CPU snapshot extracted from `Physics2DWorld` (`curr_isometry`) for 2D debugging.
    pub physics_2d_snapshot: ae_2d::physics::Physics2DDebugSnapshot,
    /// Interactive 2D vertex & joint-anchor gizmo handles for Edit-mode viewport manipulation.
    pub physics_2d_handles: ae_gizmos::Physics2DGizmoTool,
    /// Enables Edit-mode 3D root-motion trajectory wireframe visualization.
    pub root_motion_preview: bool,
    /// Authored clip snapshot providing `RootMotionTrack` + `WarpWindowAsset` preview data.
    pub root_motion_clip: Option<ae_animation::AnimationClipAsset>,
    /// Normalized scrubbed cursor phase `[0.0, 1.0]` highlighted along the 3D root trail.
    pub root_motion_scrub_norm: f32,
    /// Persistent scratch buffer storing sampled world-space root-motion waypoints.
    pub root_motion_trail_scratch: Vec<ae_gizmos::RootMotionTrailPoint>,
    /// Persistent scratch buffer storing motion-warp target crosshairs along the path.
    pub root_motion_warp_scratch: Vec<ae_gizmos::RootMotionWarpGizmoMarker>,
    /// Persistent merged dynamic debug wireframe vertex buffer (scripts + root motion trail).
    pub debug_lines_scratch: Vec<ae_gizmos::DebugLineVertex>,
}

impl EditorGizmos {
    /// Allocates GPU gizmo and billboard renderers for `surface_format` with `overlay_msaa`
    /// (Pass 3 post-tonemap), and the depth-tested debug wireframe renderer for `debug_format`
    /// with `scene_msaa` (Pass 1 active 3D/2D target).
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        overlay_msaa: u32,
        debug_format: wgpu::TextureFormat,
        scene_msaa: u32,
        is_2d: bool,
    ) -> Self {
        let debug_depth = (!is_2d).then_some(wgpu::TextureFormat::Depth32Float);
        let debug_msaa = if is_2d { 1 } else { scene_msaa.max(1) };
        Self {
            transform: ae_gizmos::TransformGizmo::new(),
            renderer: ae_gizmos_render::GizmoRenderer::new(device, surface_format, overlay_msaa),
            billboards: ae_gizmos_render::BillboardSystem::new(
                device,
                queue,
                surface_format,
                overlay_msaa,
            ),
            debug: ae_gizmos_render::DebugRenderer::new_with_depth(
                device,
                debug_format,
                debug_depth,
                debug_msaa,
            ),
            debug_format,
            debug_depth,
            debug_msaa,
            physics_2d_debug: ae_2d::physics::Physics2DDebugOptions::default(),
            physics_2d_snapshot: ae_2d::physics::Physics2DDebugSnapshot::default(),
            physics_2d_handles: ae_gizmos::Physics2DGizmoTool::new(),
            root_motion_preview: true,
            root_motion_clip: None,
            root_motion_scrub_norm: 0.0,
            root_motion_trail_scratch: Vec::new(),
            root_motion_warp_scratch: Vec::new(),
            debug_lines_scratch: Vec::new(),
        }
    }

    /// Rebuilds the debug wireframe pipeline when color format, depth format, or MSAA samples change.
    pub fn ensure_debug_format(
        &mut self,
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
    ) {
        let target_msaa = msaa_samples.max(1);
        if self.debug_format != target_format
            || self.debug_depth != depth_format
            || self.debug_msaa != target_msaa
        {
            self.debug.rebuild_pipeline_with_depth(
                device,
                target_format,
                depth_format,
                target_msaa,
            );
            self.debug_format = target_format;
            self.debug_depth = depth_format;
            self.debug_msaa = target_msaa;
        }
    }

    /// Rebuilds MSAA-dependent editor overlay pipelines after graphics setting changes.
    pub fn rebuild_for_msaa(
        &mut self,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        overlay_msaa: u32,
        debug_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        debug_msaa: u32,
    ) {
        let target_msaa = debug_msaa.max(1);
        self.renderer
            .rebuild_pipeline(device, surface_format, overlay_msaa);
        self.billboards
            .rebuild_pipeline(device, surface_format, overlay_msaa);
        self.debug
            .rebuild_pipeline_with_depth(device, debug_format, depth_format, target_msaa);
        self.debug_format = debug_format;
        self.debug_depth = depth_format;
        self.debug_msaa = target_msaa;
    }
}

/// Asynchronous asset import, scene load/export channels, VFS mount, autosave, and texture watcher.
pub struct EditorHostIo {
    /// Unified background dialog picker and `rayon` model/FBX import channels.
    pub import_receivers: Vec<Receiver<ae_assets::AsyncImportResult>>,
    /// Async partitioned world loading receiver.
    pub scene_rx: Option<Receiver<Result<ae_assets::PendingSceneData, String>>>,
    /// Async standalone project export event receiver.
    pub export_rx: Option<Receiver<ae_export::ExportPipelineEvent>>,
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
    /// Declarative Iris UI editor workbench coordinator.
    pub ui: ae_editor_ui::ui::EngineUi,
    /// Viewport gizmo, entity icon billboard, and debug collider wireframe overlays.
    pub gizmos: EditorGizmos,
    /// Async I/O queues, differential world tracking, VFS, and hot-reload file watchers.
    pub host_io: EditorHostIo,
    /// Scripting runtime backend selector, live WASM compiler watcher, and `$EDITOR` launcher.
    pub scripting: crate::scripting::EditorScriptingHost,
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

    /// Asynchronously initializes WGPU rendering, Iris UI, starter 2D/3D scene, editor overlays,
    /// native workspace plugin host, and optional live inspection server.
    ///
    /// # Errors
    /// Returns a diagnostic string when GPU initialization or `--inspect` setup fails.
    pub async fn new(window: Arc<Window>, cli_args: crate::cli::CliArgs) -> Result<Self, String> {
        let init_size = window.inner_size();
        let (render_state, camera) =
            RenderState::new(Arc::clone(&window), init_size.width, init_size.height).await?;
        let mut ui =
            ae_editor_ui::ui::EngineUi::new(&render_state.device, render_state.config.format);
        ui.on_window_resized(init_size.width, init_size.height);

        let debug_format = if cli_args.mode.is_2d() {
            render_state.config.format
        } else {
            render_state.post_process.scene_format
        };
        let gizmos = EditorGizmos::new(
            &render_state.device,
            &render_state.queue,
            render_state.config.format,
            render_state.editor_overlay_msaa_samples(),
            debug_format,
            render_state.post_process.msaa_samples,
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

        let mut sim = SimulationHost::new(audio_manager, None);
        sim.set_vfs_provider(Some(Arc::clone(&active_vfs)));
        sim.physics_sync_dirty = true;
        let mut scripting = crate::scripting::EditorScriptingHost::new();
        scripting.initialize(&mut sim);

        let mut session = Self {
            core,
            render,
            sim,
            editor,
            ui,
            gizmos,
            host_io: EditorHostIo {
                import_receivers: Vec::new(),
                scene_rx: None,
                export_rx: None,
                texture_watcher: ae_texture::BackgroundTextureWatcher::default(),
                saved_world_dir: None,
                last_saved_cell_crcs: HashMap::new(),
                autosave: ae_scene::EditorAutosaveState::default(),
                active_vfs: Some(active_vfs),
            },
            scripting,
            window: EditorWindowState {
                winit_state: irisui::winit::WinitState::new(window.scale_factor()),
                window,
                mode: EngineMode::Edit,
                previous_mode: EngineMode::Edit,
                input_arbiter: crate::events::InputArbiter::new(),
                profiler: ae_diagnostic::Profiler::with_warmup_frames(4),
                heavy_telemetry: CachedHeavyTelemetry::default(),
                is_cursor_grabbed: false,
                #[cfg(feature = "mcp")]
                mcp,
            },
        };

        if cli_args.project_path.is_some()
            && let Some(entry_world) = resolve_project_entry_world(std::path::Path::new("."))
            && let Ok(rx) = ae_scene::begin_async_scene_load(&entry_world, cli_args.mode.is_2d())
            && let Ok(Ok(scene_data)) = rx.recv()
        {
            crate::actions::scene_io::apply_loaded_scene_to_session(
                &mut session,
                scene_data,
                Some(entry_world),
            );
        }

        Ok(session)
    }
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
