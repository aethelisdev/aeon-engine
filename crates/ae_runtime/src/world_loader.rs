// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor-free runtime world loader resolving `.aepak` archives, `aeon_project.json` entry
//! worlds, and partitioned `cells/*.aechunk` directories through [`ae_world::VfsProvider`].

use ae_ecs::component_type_hash;
use ae_physics::PhysicsWorld;
use ae_plugin_api::EntityGuid;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scene::{
    PrefixedWorldVfs, RuntimeStreamingManager, decode_world_document_from_vfs, spawn_world_records,
};
use ae_transform::update_hierarchy_transforms;
use ae_world::{
    DiskVfsProvider, PakFileVfsProvider, PakMemoryVfsProvider, ProjectWorkspaceLayout,
    SCENE_ASSET_BINDING_TYPE, SpatialCellCoord, VfsProvider, WORLD_MANIFEST_FILENAME,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Default streaming radius (in cubic cells) for standalone runtime playback.
pub const DEFAULT_RUNTIME_LOAD_RADIUS: i32 = 2;

/// Default hysteresis unload radius (in cubic cells) for standalone runtime playback.
pub const DEFAULT_RUNTIME_UNLOAD_RADIUS: i32 = 3;

#[derive(Deserialize)]
struct ProjectEntryConfig {
    entry_scene: Option<String>,
}

/// Runtime startup arguments accepted by the standalone `ae_runtime` executable or mobile host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeLaunchArgs {
    /// Optional explicit `.aepak` container path (`--pak <PATH>`).
    pub pak_path: Option<PathBuf>,
    /// Optional preloaded `.aepak` byte buffer (used by Android `AssetManager` and memory tests).
    pub pak_bytes: Option<Arc<[u8]>>,
    /// Optional explicit `.aeworld` virtual or filesystem path (`--world <PATH>`).
    pub world_path: Option<String>,
    /// Optional writable directory storing `.aesave` slots (`--save-dir <PATH>`).
    pub save_dir: Option<PathBuf>,
    /// Optional TCP bind address for `AETP` live hot-reload (`--live-push <ADDR>`).
    pub live_push_addr: Option<String>,
    /// Optional target [`ae_app::PlatformUiProfile`] (`--profile desktop|console|tv|foldable|android`).
    pub ui_profile: Option<ae_app::PlatformUiProfile>,
    /// Disables the `AETP` TCP live-push listener (`--no-live-push`).
    pub disable_live_push: bool,
}

/// Builds [`RuntimeLaunchArgs`] from an Android [`android_activity::AndroidApp`] by streaming
/// `game.aepak` from the APK's native `AssetManager` and directing `.aesave` writes into the app's
/// sandboxed internal storage (`internal_data_path`).
///
/// # Errors
/// Returns an error string if `game.aepak` fails to read from `AssetManager`.
#[cfg(target_os = "android")]
pub fn launch_args_from_android_app(
    app: &android_activity::AndroidApp,
) -> Result<RuntimeLaunchArgs, String> {
    use std::io::Read;

    let save_dir = app
        .internal_data_path()
        .map(|base| base.join("Saved").join("SaveGames"));
    let mut pak_bytes = None;
    if let Some(mut asset) = app.asset_manager().open(c"game.aepak") {
        let mut buf = Vec::with_capacity(asset.length());
        asset
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed to stream assets/game.aepak from APK: {e}"))?;
        pak_bytes = Some(Arc::from(buf));
    }

    Ok(RuntimeLaunchArgs {
        pak_path: None,
        pak_bytes,
        world_path: None,
        save_dir,
        live_push_addr: None,
        ui_profile: Some(ae_app::PlatformUiProfile::AndroidMobile),
        disable_live_push: false,
    })
}

impl RuntimeLaunchArgs {
    /// Parses CLI flags from `std::env::args()`.
    #[must_use]
    pub fn from_env() -> Self {
        let mut parsed = Self::default();
        let mut iter = std::env::args().skip(1);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--pak" => parsed.pak_path = iter.next().map(PathBuf::from),
                "--world" => parsed.world_path = iter.next(),
                "--save-dir" => parsed.save_dir = iter.next().map(PathBuf::from),
                "--live-push" => parsed.live_push_addr = iter.next(),
                "--no-live-push" => parsed.disable_live_push = true,
                "--profile" => {
                    parsed.ui_profile =
                        iter.next()
                            .and_then(|val| match val.to_ascii_lowercase().as_str() {
                                "desktop" => Some(ae_app::PlatformUiProfile::Desktop),
                                "console" | "console_safe_zone" => {
                                    Some(ae_app::PlatformUiProfile::ConsoleSafeZone)
                                }
                                "tv" | "tv_10ft" => Some(ae_app::PlatformUiProfile::Tv10Foot),
                                "foldable" => Some(ae_app::PlatformUiProfile::Foldable),
                                "android" | "mobile" => {
                                    Some(ae_app::PlatformUiProfile::AndroidMobile)
                                }
                                _ => None,
                            });
                }
                _ => {}
            }
        }
        parsed
    }
}

/// Synchronizes split-screen safe areas, text animators, anchors, and UI texture bindings
/// for one standalone runtime frame.
pub fn sync_runtime_ui_frame(
    core: &mut ae_app::CoreWorld,
    sim: &mut ae_app::SimulationHost,
    hud_overlay: &mut ae_ui::RuntimeHudOverlay,
    view_proj: [[f32; 4]; 4],
    device: &wgpu::Device,
    asset_manager: &AssetManager,
    logical_size: (f32, f32),
) {
    sim.ui_runtime
        .sync_split_and_safe_area_to_pass(&core.world, hud_overlay.unified_ui_mut());
    sim.ui_runtime
        .sync_text_animators_to_pass(hud_overlay.unified_ui_mut());
    let _ = sim.ui_runtime.sync_pass_layer_and_anchors(
        &mut core.world,
        hud_overlay.unified_ui_mut(),
        view_proj,
        ae_plugin_api::UiRect::new(0.0, 0.0, logical_size.0, logical_size.1),
    );
    if !asset_manager.texture_path_map.is_empty() {
        let vfs_ref = sim.active_vfs().map(|v| v.as_ref());
        let _ = ae_app::sync_ui_textures_and_sprite_guids(
            device,
            asset_manager,
            vfs_ref,
            hud_overlay.unified_ui_mut(),
        );
    }
}

/// Synchronizes accessibility settings, flushes live-region announcements directly into `os_tts`,
/// publishes incremental `AccessKit` updates, and applies incoming assistive-technology actions.
pub fn sync_runtime_accessibility(
    core: &mut ae_app::CoreWorld,
    sim: &mut ae_app::SimulationHost,
    hud_overlay: &mut ae_ui::RuntimeHudOverlay,
    ui_a11y: &mut ae_app::UiAccessibilityHost,
    screen_reader: &mut ae_ui_platform_a11y::OsScreenReaderAdapter,
    os_tts: &mut ae_ui_platform_a11y::OsTtsBackend,
) {
    let a11y_settings = core
        .resources
        .get::<ae_ui::core::UiAccessibilitySettings>()
        .copied()
        .unwrap_or(ae_ui::core::UiAccessibilitySettings::DEFAULT);
    sim.ui_runtime.reduce_motion = a11y_settings.reduce_motion;
    let _ = ui_a11y.sync_into_pass(a11y_settings, hud_overlay.unified_ui_mut(), os_tts);
    if let Some(update) = ui_a11y.take_tree_update() {
        screen_reader.update_if_active(update);
    }
    let a11y_actions = screen_reader.drain_actions();
    if !a11y_actions.is_empty() {
        let _ = ae_app::apply_a11y_action_requests(
            &mut core.world,
            &mut sim.ui_runtime,
            hud_overlay.unified_ui_mut(),
            &a11y_actions,
        );
    }
}

/// Loads CPU alpha hit masks, UI VFS assets/manifests/overrides/WASM widgets, and registers
/// any cooked static atlas onto `hud_overlay`.
pub fn load_runtime_ui_vfs_metadata(
    hud_overlay: &mut ae_ui::RuntimeHudOverlay,
    sim: &mut ae_app::SimulationHost,
    world: &mut ae_ecs::World,
    gpu: (&wgpu::Device, &wgpu::Queue),
    ui_a11y: &mut ae_app::UiAccessibilityHost,
) -> Option<ae_ui::core::UiAccessibilitySettings> {
    let vfs = sim.active_vfs().map(Arc::clone)?;
    let mask_report = ae_app::load_hit_masks_from_vfs(
        vfs.as_ref(),
        hud_overlay.unified_ui_mut().alpha_masks_mut(),
    );
    if mask_report.loaded > 0 || mask_report.failed > 0 {
        log::info!(
            "Loaded {} CPU alpha hit mask(s) from VFS ({} failed)",
            mask_report.loaded,
            mask_report.failed
        );
    }
    let ui_report = ae_app::load_runtime_ui_vfs_bundle(vfs.as_ref(), world, &mut sim.ui_runtime);
    ae_app::register_vfs_atlas_on_pass(&ui_report, hud_overlay.unified_ui_mut(), Some(gpu));
    let subs_loaded = ae_app::load_vfs_subtitles_into_audio(&ui_report, &mut sim.audio_manager);
    if subs_loaded > 0 {
        log::info!("Loaded {subs_loaded} subtitle track(s) from VFS");
    }
    if ui_report.wasm_widgets_loaded > 0 || ui_report.wasm_widgets_failed > 0 {
        log::info!(
            "Loaded {} WASM UI widget(s) from VFS ({} failed)",
            ui_report.wasm_widgets_loaded,
            ui_report.wasm_widgets_failed
        );
    }
    if let Some(cfg) = sim.ui_runtime.assets_meta.accessibility_config.as_ref() {
        ui_a11y.apply_config(cfg);
        return Some(cfg.settings);
    }
    None
}

/// Metadata returned once a runtime world finishes booting from VFS.
#[derive(Debug, Clone)]
pub struct LoadedRuntimeWorld {
    /// Persistent [`EntityGuid`] identifying the loaded `.aeworld` manifest.
    pub world_guid: EntityGuid,
    /// Sanitized VFS-relative path to the active `.aeworld` manifest.
    pub world_path: String,
    /// `true` when the archive targets 2D orthographic gameplay.
    pub is_2d: bool,
    /// `true` when backed by spatial `cells/*.aechunk` streaming.
    pub is_partitioned: bool,
    /// Partition cell size in world units.
    pub cell_size: f32,
    /// Directory where runtime `slot_<n>.aesave` files are persisted.
    pub save_games_dir: PathBuf,
}

/// Flushes runtime scene transitions at frame end and synchronizes `world_info`, `hud_overlay`,
/// and accessibility metadata whenever a scene activates or unloads.
///
/// Returns `true` when active scene metadata changed and the caller should reconcile OS cursor
/// lock state.
pub fn flush_and_sync_runtime_scene(
    core: &mut ae_app::CoreWorld,
    render: &mut ae_app::RenderHost,
    sim: &mut ae_app::SimulationHost,
    hud_overlay: &mut ae_ui::RuntimeHudOverlay,
    ui_a11y: &mut ae_app::UiAccessibilityHost,
    world_info: &mut LoadedRuntimeWorld,
) -> bool {
    let report = sim.step_scene_transitions(core, render);
    if report.scenes_activated == 0 && report.scenes_unloaded == 0 {
        return false;
    }
    if let Some(info) = sim
        .scene_manager
        .scene_info(sim.scene_manager.active_scene())
    {
        world_info.world_guid = info.world_guid;
        world_info.world_path = info.path.clone();
        world_info.is_2d = info.is_2d;
        world_info.is_partitioned = info.is_partitioned;
        world_info.cell_size = info.cell_size;
        core.active_world_guid = info.world_guid;
    }
    hud_overlay
        .unified_ui_mut()
        .clear_external_surfaces(&render.render_state.device);
    if let Some(a11y) = load_runtime_ui_vfs_metadata(
        hud_overlay,
        sim,
        &mut core.world,
        (&render.render_state.device, &render.render_state.queue),
        ui_a11y,
    ) {
        core.resources.insert(a11y);
    }
    true
}

/// Discovers the highest-priority runtime [`VfsProvider`] (`--pak`, adjacent `game.aepak`,
/// optional embedded bytes, or local workspace folder) and entry world virtual path.
///
/// # Errors
/// Returns a descriptive error string when a specified `.aepak` fails validation.
pub fn discover_vfs_and_entry(
    args: &RuntimeLaunchArgs,
    embedded_pak: Option<&'static [u8]>,
) -> Result<(Arc<dyn VfsProvider>, String, PathBuf), String> {
    let exe_pak = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("game.aepak")));
    let cwd_pak = PathBuf::from("game.aepak");

    let vfs: Arc<dyn VfsProvider> = if let Some(ref explicit) = args.pak_path {
        Arc::new(
            PakFileVfsProvider::open(explicit)
                .map_err(|e| format!("Failed to open pak '{}': {e}", explicit.display()))?,
        )
    } else if let Some(ref pak_bytes) = args.pak_bytes {
        Arc::new(
            PakMemoryVfsProvider::from_shared_bytes(Arc::clone(pak_bytes))
                .map_err(|e| format!("Failed to mount preloaded game pak: {e}"))?,
        )
    } else if let Some(ref path) = exe_pak
        && path.is_file()
    {
        Arc::new(
            PakFileVfsProvider::open(path)
                .map_err(|e| format!("Failed to open adjacent pak '{}': {e}", path.display()))?,
        )
    } else if cwd_pak.is_file() {
        Arc::new(
            PakFileVfsProvider::open(&cwd_pak)
                .map_err(|e| format!("Failed to open 'game.aepak': {e}"))?,
        )
    } else if let Some(bytes) = embedded_pak {
        Arc::new(
            PakMemoryVfsProvider::from_bytes(bytes.to_vec())
                .map_err(|e| format!("Failed to mount embedded game pak: {e}"))?,
        )
    } else {
        Arc::new(DiskVfsProvider::new("."))
    };

    let entry_world = resolve_entry_world_path(vfs.as_ref(), args.world_path.as_deref());
    let save_dir = args
        .save_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("Saved").join("SaveGames"));
    Ok((vfs, entry_world, save_dir))
}

/// Resolves the starting `.aeworld` virtual path inside `vfs`.
///
/// Priority:
/// 1. Explicit `--world` argument
/// 2. `aeon_project.json::entry_scene` inside `vfs`
/// 3. First `*.aeworld` entry exposed by `vfs`
/// 4. Default [`ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL`]
#[must_use]
pub fn resolve_entry_world_path(vfs: &dyn VfsProvider, explicit_world: Option<&str>) -> String {
    if let Some(path) = explicit_world
        && !path.trim().is_empty()
    {
        return path.trim().replace('\\', "/");
    }

    if let Ok(proj_bytes) = vfs.read_bytes("aeon_project.json")
        && let Ok(cfg) = serde_json::from_slice::<ProjectEntryConfig>(&proj_bytes)
        && let Some(entry) = cfg.entry_scene
        && !entry.trim().is_empty()
    {
        return entry.trim().replace('\\', "/");
    }

    if let Some(found) = vfs
        .list_entries()
        .into_iter()
        .find(|p| p.ends_with(".aeworld"))
    {
        return found;
    }

    ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL.to_string()
}

/// Loads a world from `vfs`, spawns its initial entities into `world`, binds VFS models/textures
/// via `render_state`, syncs physics colliders, and initializes [`RuntimeStreamingManager`].
/// Grouped mutable engine handles required by [`load_world_into_runtime`].
pub struct RuntimeWorldLoadParams<'a> {
    pub render_state: &'a mut RenderState,
    pub camera: &'a ae_camera::Camera,
    pub asset_manager: &'a mut AssetManager,
    pub world: &'a mut ae_ecs::World,
    pub physics_world: &'a mut Option<PhysicsWorld>,
}

/// Decodes and mounts an entry `.aeworld` document (single-file or partitioned) from `vfs`,
/// spawning its initial entities, initializing 3D render state if `!is_2d`, syncing physics bodies,
/// and configuring runtime streaming.
///
/// # Errors
/// Returns an error string if the world cannot be read or decoded from `vfs`.
pub fn load_world_into_runtime(
    vfs: Arc<dyn VfsProvider>,
    world_virtual_path: &str,
    save_games_dir: PathBuf,
    params: RuntimeWorldLoadParams<'_>,
) -> Result<(LoadedRuntimeWorld, RuntimeStreamingManager), String> {
    let RuntimeWorldLoadParams {
        render_state,
        camera,
        asset_manager,
        world,
        physics_world,
    } = params;
    let mut allowed = ae_scene::scene_component_registry().known_type_hashes();
    allowed.insert(component_type_hash(SCENE_ASSET_BINDING_TYPE));

    let (doc, is_partitioned) =
        decode_world_document_from_vfs(vfs.as_ref(), world_virtual_path, Some(&allowed))
            .map_err(|e| format!("Failed to decode world '{world_virtual_path}' from VFS: {e}"))?;

    let available_cells: HashSet<SpatialCellCoord> = doc.cells.keys().copied().collect();
    let world_guid = doc.world_guid;
    let is_2d = doc.is_2d;
    let cell_size = doc.cell_size;
    let records = doc.into_all_entities();

    if !is_2d {
        render_state.ensure_3d(camera);
    }

    spawn_world_records(
        records,
        Some(vfs.as_ref()),
        render_state,
        asset_manager,
        world,
    );
    update_hierarchy_transforms(world);
    if !is_2d {
        let pw = physics_world.get_or_insert_with(PhysicsWorld::new);
        pw.sync_ecs_to_physics(world, |handle| {
            asset_manager
                .get_physics_mesh_data(handle)
                .map(|(v, i)| (v.as_slice(), i.as_slice()))
        });
    }
    ae_transform::clear_transform_dirty(world);

    let loaded_cells = if is_partitioned {
        available_cells.clone()
    } else {
        HashSet::new()
    };

    let streaming_vfs: Arc<dyn VfsProvider> = if is_partitioned {
        let prefix = Path::new(world_virtual_path)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if prefix.is_empty() {
            vfs
        } else {
            Arc::new(PrefixedWorldVfs::new(vfs, prefix))
        }
    } else {
        vfs
    };

    let mut streaming = RuntimeStreamingManager::new(
        streaming_vfs,
        cell_size,
        DEFAULT_RUNTIME_LOAD_RADIUS,
        DEFAULT_RUNTIME_UNLOAD_RADIUS,
        available_cells,
    );
    streaming.seed_loaded_world(loaded_cells, world);

    Ok((
        LoadedRuntimeWorld {
            world_guid,
            world_path: world_virtual_path.replace('\\', "/"),
            is_2d,
            is_partitioned,
            cell_size,
            save_games_dir,
        },
        streaming,
    ))
}

/// Binds the optional `AETP` live-push TCP receiver from `args`, logging and continuing without
/// live push when disabled or when binding fails.
#[must_use]
pub fn bind_live_push_receiver(
    args: &RuntimeLaunchArgs,
) -> Option<crate::live_push::TcpLivePushReceiver> {
    if args.disable_live_push {
        return None;
    }
    let bind_addr = args
        .live_push_addr
        .clone()
        .unwrap_or_else(|| format!("127.0.0.1:{}", crate::live_push::DEFAULT_LIVE_PUSH_PORT));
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
}

/// Ensures unused manifest constant stays referenced when inspecting default world paths.
#[must_use]
pub fn default_world_manifest_name() -> &'static str {
    WORLD_MANIFEST_FILENAME
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::Position;
    use ae_world::{
        AssetKind, ComponentRecord, EntityRecord, GuidGenerator, PakBuilder, PakCodec,
        WorldDocument,
    };

    #[test]
    fn test_pak_vfs_resolves_project_entry_and_decodes_partitioned_world() {
        let mut ids = GuidGenerator::from_seed(515);
        let mut doc = WorldDocument::new(ids.next_entity_guid(), false, 128.0);
        let mut rec = EntityRecord::new(ids.next_entity_guid(), None);
        rec.components.push(
            ComponentRecord::from_value("Position", 1, &Position::new(15.0, 2.0, 20.0))
                .expect("encode pos"),
        );
        doc.insert_entity_at([15.0, 2.0, 20.0], rec);

        let dir = std::env::temp_dir().join("ae_runtime_pak_world_deterministic");
        let _ = std::fs::remove_dir_all(&dir);
        let world_dir = dir.join("Worlds/Dungeon");
        doc.save_partitioned_dir(&world_dir, None)
            .expect("save partitioned dir");

        let mut builder = PakBuilder::new();
        builder.add_asset(
            "aeon_project.json",
            AssetKind::Unknown,
            PakCodec::Raw,
            br#"{"entry_scene":"Worlds/Dungeon/world.aeworld"}"#.to_vec(),
        );
        builder.add_asset(
            "Worlds/Dungeon/world.aeworld",
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            std::fs::read(world_dir.join("world.aeworld")).expect("read manifest"),
        );
        let chunk_rel = SpatialCellCoord::ZERO.relative_chunk_path();
        builder.add_asset(
            &format!("Worlds/Dungeon/{chunk_rel}"),
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            std::fs::read(world_dir.join(&chunk_rel)).expect("read chunk"),
        );

        let pak_bytes = builder.build_to_vec().expect("build pak");
        let vfs = PakMemoryVfsProvider::from_bytes(pak_bytes).expect("mount pak");

        let entry = resolve_entry_world_path(&vfs, None);
        assert_eq!(entry, "Worlds/Dungeon/world.aeworld");

        let (decoded, is_partitioned) =
            decode_world_document_from_vfs(&vfs, &entry, None).expect("decode world from pak");
        assert!(is_partitioned);
        assert_eq!(decoded.world_guid, doc.world_guid);
        assert_eq!(decoded.total_entity_count(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_discover_vfs_mounts_pak_bytes_save_dir_and_rejects_corrupt_pak() {
        let mut builder = PakBuilder::new();
        builder.add_asset(
            "aeon_project.json",
            AssetKind::Unknown,
            PakCodec::Raw,
            br#"{"entry_scene":"Worlds/MobileStart/world.aeworld"}"#.to_vec(),
        );
        let pak_bytes: Arc<[u8]> = Arc::from(builder.build_to_vec().expect("build memory pak"));
        let android_save_dir = PathBuf::from("/data/user/0/dev.aeon.game/files/Saved/SaveGames");

        let args = RuntimeLaunchArgs {
            pak_path: None,
            pak_bytes: Some(pak_bytes),
            world_path: None,
            save_dir: Some(android_save_dir.clone()),
            live_push_addr: None,
            disable_live_push: true,
            ui_profile: None,
        };

        let (vfs, entry, save_dir) =
            discover_vfs_and_entry(&args, None).expect("discover memory pak vfs");
        assert_eq!(entry, "Worlds/MobileStart/world.aeworld");
        assert_eq!(save_dir, android_save_dir);
        assert!(vfs.exists("aeon_project.json"));

        let bad_args = RuntimeLaunchArgs {
            pak_bytes: Some(Arc::from(b"CORRUPT_PAK".as_slice())),
            ..RuntimeLaunchArgs::default()
        };
        assert!(discover_vfs_and_entry(&bad_args, None).is_err());
    }

    #[test]
    fn test_manifest_scenes_and_transition_scene_decode_from_pak_vfs() {
        let mut builder = PakBuilder::new();
        let proj = serde_json::json!({
            "name": "MultiScenePak",
            "entry_scene": "Worlds/Menu/world.aeworld",
            "transition_scene": "Worlds/Loading/world.aeworld",
            "scenes": [
                { "name": "Menu", "path": "Worlds/Menu/world.aeworld", "build_index": 0 },
                { "name": "Stage1", "path": "Worlds/Stage1/world.aeworld", "build_index": 1 }
            ]
        });
        builder.add_asset(
            "aeon_project.json",
            AssetKind::Unknown,
            PakCodec::Raw,
            serde_json::to_vec(&proj).expect("encode proj"),
        );
        let pak = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("build pak"))
            .expect("mount pak");
        let raw = pak.read_bytes("aeon_project.json").expect("read manifest");
        let manifest =
            ae_world::ProjectSceneManifest::from_json_bytes(&raw).expect("parse manifest");
        assert_eq!(
            manifest.transition_scene.as_deref(),
            Some("Worlds/Loading/world.aeworld")
        );
        assert_eq!(manifest.scenes.len(), 2);
        let resolved = manifest
            .resolve_target(&ae_world::SceneTarget::ByBuildIndex(1))
            .expect("resolve stage1");
        assert_eq!(resolved.path, "Worlds/Stage1/world.aeworld");
    }
}
