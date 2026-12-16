// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Asset Indexer & Directory Scanner.
//!
//! Scans physical workspace folders and synchronizes with in-memory `AssetManager`
//! storages to build unified asset models with metadata badges.

use super::types::{AssetBrowserState, AssetCategory, AssetItem, AssetSource};
use ae_renderer::asset::{AssetHandle, AssetStorage, ShaderAsset};
use ae_renderer::render::{ModelAsset, TextureAsset};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct ModelScanEntry {
    handle: AssetHandle,
    source_path: String,
    vert_count: usize,
}

#[derive(Clone)]
struct TextureScanEntry {
    handle: AssetHandle,
    source_path: String,
    width: u32,
    height: u32,
}

#[derive(Clone)]
struct ShaderScanEntry {
    handle: AssetHandle,
    name: String,
    source_path: String,
    code_len: usize,
}

struct AssetScanSnapshot {
    items: Vec<AssetItem>,
    subfolders: Vec<PathBuf>,
}

/// Asynchronous asset directory scanner that keeps filesystem walks and `canonicalize` syscalls
/// off the main UI render thread.
pub struct BackgroundAssetScanner {
    pending_rx: Option<Receiver<AssetScanSnapshot>>,
    last_dispatch: Instant,
    has_dispatched_once: bool,
    scan_interval: Duration,
}

impl Default for BackgroundAssetScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundAssetScanner {
    /// Creates a non-blocking asset scanner with the standard `1500 ms` rescan cadence.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending_rx: None,
            last_dispatch: Instant::now(),
            has_dispatched_once: false,
            scan_interval: Duration::from_millis(1500),
        }
    }

    /// Drains any completed background scan into `state` and schedules a new worker scan when due.
    ///
    /// Returns `true` only when a finished snapshot updated `state.cached_items` or `state.subfolders`.
    /// Never blocks the caller thread on filesystem reads.
    pub fn poll_rescan(
        &mut self,
        state: &mut AssetBrowserState,
        models: &AssetStorage<ModelAsset>,
        textures: &AssetStorage<TextureAsset>,
        shaders: &AssetStorage<ShaderAsset>,
    ) -> bool {
        let mut applied_change = false;
        if let Some(rx) = self.pending_rx.take() {
            match rx.try_recv() {
                Ok(snapshot) => {
                    state.last_scan_time = Instant::now();
                    applied_change = apply_scan_snapshot(state, snapshot);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_rx = Some(rx);
                    return false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }

        let due = !self.has_dispatched_once
            || (self.last_dispatch.elapsed() >= self.scan_interval)
            || state.cached_items.is_empty();
        if due {
            self.has_dispatched_once = true;
            self.last_dispatch = Instant::now();
            let model_entries = snapshot_models(models);
            let texture_entries = snapshot_textures(textures);
            let shader_entries = snapshot_shaders(shaders);
            let (tx, rx) = mpsc::channel();
            self.pending_rx = Some(rx);
            std::thread::spawn(move || {
                let snapshot =
                    collect_workspace_snapshot(&model_entries, &texture_entries, &shader_entries);
                let _ = tx.send(snapshot);
            });
        }
        applied_change
    }
}

fn apply_scan_snapshot(state: &mut AssetBrowserState, snapshot: AssetScanSnapshot) -> bool {
    let changed =
        state.cached_items.len() != snapshot.items.len() || state.subfolders != snapshot.subfolders;
    state.cached_items = snapshot.items;
    state.subfolders = snapshot.subfolders;
    changed
}

fn snapshot_models(models: &AssetStorage<ModelAsset>) -> Vec<ModelScanEntry> {
    models
        .iter()
        .map(|(handle, m)| ModelScanEntry {
            handle,
            source_path: m.source_path.clone(),
            vert_count: m.raw_vertices.len(),
        })
        .collect()
}

fn snapshot_textures(textures: &AssetStorage<TextureAsset>) -> Vec<TextureScanEntry> {
    textures
        .iter()
        .map(|(handle, t)| TextureScanEntry {
            handle,
            source_path: t.source_path.clone(),
            width: t.width,
            height: t.height,
        })
        .collect()
}

fn snapshot_shaders(shaders: &AssetStorage<ShaderAsset>) -> Vec<ShaderScanEntry> {
    shaders
        .iter()
        .map(|(handle, s)| ShaderScanEntry {
            handle,
            name: s.name.clone(),
            source_path: s.source_path.clone(),
            code_len: s.source_code.len(),
        })
        .collect()
}

/// Scans the file system and active asset storages if the scan interval has elapsed.
///
/// Returns `true` if a rescan occurred and the discovered item or subfolder list changed.
pub fn rescan_assets_if_needed(
    state: &mut AssetBrowserState,
    models: &AssetStorage<ModelAsset>,
    textures: &AssetStorage<TextureAsset>,
    shaders: &AssetStorage<ShaderAsset>,
) -> bool {
    if state.last_scan_time.elapsed() < Duration::from_millis(1500)
        && !state.cached_items.is_empty()
    {
        return false;
    }

    state.last_scan_time = Instant::now();
    let model_entries = snapshot_models(models);
    let texture_entries = snapshot_textures(textures);
    let shader_entries = snapshot_shaders(shaders);
    let snapshot = collect_workspace_snapshot(&model_entries, &texture_entries, &shader_entries);
    apply_scan_snapshot(state, snapshot)
}

fn collect_workspace_snapshot(
    models: &[ModelScanEntry],
    textures: &[TextureScanEntry],
    shaders: &[ShaderScanEntry],
) -> AssetScanSnapshot {
    collect_workspace_snapshot_at(Path::new("."), true, models, textures, shaders)
}

fn collect_workspace_snapshot_at(
    project_root: &Path,
    create_legacy_assets_if_missing: bool,
    models: &[ModelScanEntry],
    textures: &[TextureScanEntry],
    shaders: &[ShaderScanEntry],
) -> AssetScanSnapshot {
    let mut discovered_items = Vec::new();
    let mut discovered_subfolders = Vec::new();
    let layout = ae_world::ProjectWorkspaceLayout::new(project_root);

    // 1. Recursive File System Walk under `Content/` + `Worlds/` + `Scripts/` (or legacy `assets/`).
    let content_dir = layout.content_dir();
    if content_dir.is_dir() {
        let _ = ae_world::sync_content_metadata(&content_dir, classify_world_asset_kind);
        walk_directory(
            &content_dir,
            AssetSource::Project,
            &mut discovered_items,
            &mut discovered_subfolders,
        );
        let worlds_dir = layout.worlds_dir();
        if worlds_dir.is_dir() {
            walk_directory(
                &worlds_dir,
                AssetSource::Project,
                &mut discovered_items,
                &mut discovered_subfolders,
            );
        }
    } else {
        let root_path = project_root.join("assets");
        if create_legacy_assets_if_missing && !root_path.exists() {
            let _ = std::fs::create_dir_all(root_path.join("models"));
            let _ = std::fs::create_dir_all(root_path.join("textures"));
            let _ = std::fs::create_dir_all(root_path.join("shaders"));
            let _ = std::fs::create_dir_all(root_path.join("scenes"));
        }
        walk_directory(
            &root_path,
            AssetSource::Project,
            &mut discovered_items,
            &mut discovered_subfolders,
        );
    }

    let scripts_dir = layout.scripts_dir();
    if scripts_dir.is_dir() {
        let _ = ae_world::sync_content_metadata(&scripts_dir, classify_world_asset_kind);
        walk_directory(
            &scripts_dir,
            AssetSource::Project,
            &mut discovered_items,
            &mut discovered_subfolders,
        );
    }

    let internal_shaders_path = Path::new("crates/ae_renderer/src/shaders");
    if project_root == Path::new(".") && internal_shaders_path.exists() {
        walk_directory(
            internal_shaders_path,
            AssetSource::Engine,
            &mut discovered_items,
            &mut discovered_subfolders,
        );
    }

    // 2. Build O(M) canonicalized lookup maps once instead of quadratic O(N * M) canonicalize syscalls.
    let model_by_path: HashMap<PathBuf, &ModelScanEntry> = models
        .iter()
        .filter_map(|m| std::fs::canonicalize(&m.source_path).ok().map(|cp| (cp, m)))
        .collect();
    let texture_by_path: HashMap<PathBuf, &TextureScanEntry> = textures
        .iter()
        .filter_map(|t| std::fs::canonicalize(&t.source_path).ok().map(|cp| (cp, t)))
        .collect();
    let shader_by_path: HashMap<PathBuf, &ShaderScanEntry> = shaders
        .iter()
        .filter_map(|s| std::fs::canonicalize(&s.source_path).ok().map(|cp| (cp, s)))
        .collect();
    let shader_by_name: HashMap<&str, &ShaderScanEntry> =
        shaders.iter().map(|s| (s.name.as_str(), s)).collect();

    for item in &mut discovered_items {
        let canonical_item_path =
            std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());

        if let Some(model) = model_by_path.get(&canonical_item_path) {
            item.is_loaded_in_memory = true;
            item.model_handle = Some(model.handle);
            item.metadata_badge = format!("{} Verts", model.vert_count);
        }
        if let Some(texture) = texture_by_path.get(&canonical_item_path) {
            item.is_loaded_in_memory = true;
            item.texture_handle = Some(texture.handle);
            item.metadata_badge = format!("{}x{}", texture.width, texture.height);
        }
        if let Some(shader) = shader_by_path
            .get(&canonical_item_path)
            .or_else(|| shader_by_name.get(item.name.as_str()))
        {
            item.is_loaded_in_memory = true;
            item.shader_handle = Some(shader.handle);
            item.metadata_badge = format!("{:.1} KB", shader.code_len as f64 / 1024.0);
        }
    }

    // 3. Inject any in-memory assets not found on disk
    for model in models {
        if !discovered_items
            .iter()
            .any(|i| i.model_handle == Some(model.handle))
        {
            let name = Path::new(&model.source_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Memory Model")
                .to_string();
            discovered_items.push(AssetItem {
                name: name.clone(),
                path: PathBuf::from(&model.source_path),
                relative_path: name,
                category: AssetCategory::Models3D,
                source: AssetSource::Project,
                file_size_bytes: (model.vert_count * std::mem::size_of::<[f32; 3]>()) as u64,
                metadata_badge: format!("{} Verts", model.vert_count),
                is_loaded_in_memory: true,
                model_handle: Some(model.handle),
                texture_handle: None,
                shader_handle: None,
                is_3d: true,
            });
        }
    }

    for texture in textures {
        if !discovered_items
            .iter()
            .any(|i| i.texture_handle == Some(texture.handle))
        {
            let name = Path::new(&texture.source_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Memory Texture")
                .to_string();
            let source = if texture.source_path.contains("assets/icons") {
                AssetSource::Engine
            } else {
                AssetSource::Project
            };
            discovered_items.push(AssetItem {
                name: name.clone(),
                path: PathBuf::from(&texture.source_path),
                relative_path: name,
                category: AssetCategory::Textures2D,
                source,
                file_size_bytes: (texture.width * texture.height * 4) as u64,
                metadata_badge: format!("{}x{}", texture.width, texture.height),
                is_loaded_in_memory: true,
                model_handle: None,
                texture_handle: Some(texture.handle),
                shader_handle: None,
                is_3d: false,
            });
        }
    }

    for shader in shaders {
        if !discovered_items
            .iter()
            .any(|i| i.shader_handle == Some(shader.handle))
        {
            discovered_items.push(AssetItem {
                name: shader.name.clone(),
                path: PathBuf::from(&shader.source_path),
                relative_path: shader.name.clone(),
                category: AssetCategory::Shaders,
                source: AssetSource::Engine,
                file_size_bytes: shader.code_len as u64,
                metadata_badge: format!("{:.1} KB", shader.code_len as f64 / 1024.0),
                is_loaded_in_memory: true,
                model_handle: None,
                texture_handle: None,
                shader_handle: Some(shader.handle),
                is_3d: false,
            });
        }
    }

    discovered_subfolders.sort();
    AssetScanSnapshot {
        items: discovered_items,
        subfolders: discovered_subfolders,
    }
}

fn walk_directory(
    dir: &Path,
    source: AssetSource,
    items: &mut Vec<AssetItem>,
    subfolders: &mut Vec<PathBuf>,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let effective_source =
            if path == Path::new("assets/icons") || path.starts_with(Path::new("assets/icons")) {
                AssetSource::Engine
            } else {
                source
            };

        if path.is_dir() {
            if !ae_world::is_excluded_workspace_scan_dir(&path) {
                subfolders.push(path.clone());
                walk_directory(&path, effective_source, items, subfolders);
            }
        } else if path.is_file()
            && let Some(category) = classify_asset_category(&path)
        {
            let metadata = entry.metadata().ok();
            let file_size_bytes = metadata.map(|m| m.len()).unwrap_or(0);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Unknown")
                .to_string();

            let relative_path = path.to_string_lossy().to_string();
            let metadata_badge = AssetBrowserState::format_file_size(file_size_bytes);
            let is_3d = match category {
                AssetCategory::Models3D => true,
                AssetCategory::Scenes => is_world_file_3d(&path),
                _ => false,
            };

            items.push(AssetItem {
                name,
                path,
                relative_path,
                category,
                source: effective_source,
                file_size_bytes,
                metadata_badge,
                is_loaded_in_memory: false,
                model_handle: None,
                texture_handle: None,
                shader_handle: None,
                is_3d,
            });
        }
    }
}

/// Inspects raw `.aeworld` binary bytes to determine whether the world archive targets 3D (`true`)
/// or 2D (`false`) without decompressing spatial chunks.
pub fn is_world_bytes_3d(bytes: &[u8]) -> bool {
    let mut cursor = std::io::Cursor::new(bytes);
    ae_world::WorldDocument::read_index(&mut cursor, None).is_ok_and(|index| !index.is_2d)
}

/// Inspects a binary `.aeworld` file header on disk to determine whether it defines a 3D world.
///
/// Reads ONLY the archive header and index without decompressing chunk payloads or modifying state.
pub fn is_world_file_3d(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut reader = std::io::BufReader::new(file);
    ae_world::WorldDocument::read_index(&mut reader, None).is_ok_and(|index| !index.is_2d)
}

/// Classifies a file extension into an `AssetCategory`.
pub fn classify_asset_category(path: &Path) -> Option<AssetCategory> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "gltf" | "glb" | "obj" | "fbx" => Some(AssetCategory::Models3D),
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" => Some(AssetCategory::Textures2D),
        "wgsl" => Some(AssetCategory::Shaders),
        "aeworld" => Some(AssetCategory::Scenes),
        "mat" => Some(AssetCategory::Materials),
        "wav" | "ogg" | "mp3" | "flac" => Some(AssetCategory::Audio),
        "wasm" | "rhai" => Some(AssetCategory::Scripts),
        "aedata" => Some(AssetCategory::Data),
        _ if ae_plugin_api::UiAssetKind::from_extension(&ext).is_some() => {
            Some(AssetCategory::Data)
        }
        _ => None,
    }
}

/// Maps a disk asset extension into `ae_world::AssetKind` for `.aemeta` companion tracking.
#[must_use]
pub fn classify_world_asset_kind(path: &Path) -> Option<ae_world::AssetKind> {
    match classify_asset_category(path) {
        Some(AssetCategory::Models3D) => Some(ae_world::AssetKind::Model),
        Some(AssetCategory::Textures2D) => Some(ae_world::AssetKind::Texture),
        Some(AssetCategory::Shaders) => Some(ae_world::AssetKind::Shader),
        Some(AssetCategory::Materials) => Some(ae_world::AssetKind::Material),
        Some(AssetCategory::Audio) => Some(ae_world::AssetKind::Audio),
        Some(AssetCategory::Scripts) => Some(ae_world::AssetKind::Script),
        Some(AssetCategory::Data) => Some(ae_world::AssetKind::ScriptData),
        _ => path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|ext| ext.eq_ignore_ascii_case("aeprefab"))
            .map(|_| ae_world::AssetKind::Prefab),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_asset_category() {
        assert_eq!(
            classify_asset_category(Path::new("assets/models/character.glb")),
            Some(AssetCategory::Models3D)
        );
        assert_eq!(
            classify_asset_category(Path::new("assets/textures/sky.PNG")),
            Some(AssetCategory::Textures2D)
        );
        assert_eq!(
            classify_asset_category(Path::new("shaders/sky.wgsl")),
            Some(AssetCategory::Shaders)
        );
        assert_eq!(
            classify_asset_category(Path::new("scenes/main.aeworld")),
            Some(AssetCategory::Scenes)
        );
        assert_eq!(
            classify_asset_category(Path::new("audio/bgm.ogg")),
            Some(AssetCategory::Audio)
        );
        assert_eq!(
            classify_asset_category(Path::new("Scripts/player.WASM")),
            Some(AssetCategory::Scripts)
        );
        assert_eq!(
            classify_asset_category(Path::new("Scripts/ai.rhai")),
            Some(AssetCategory::Scripts)
        );
        assert_eq!(
            classify_asset_category(Path::new("Content/Data/weapons.aedata")),
            Some(AssetCategory::Data)
        );
        assert_eq!(
            classify_world_asset_kind(Path::new("Scripts/player.wasm")),
            Some(ae_world::AssetKind::Script)
        );
        assert_eq!(
            classify_world_asset_kind(Path::new("Content/Data/weapons.aedata")),
            Some(ae_world::AssetKind::ScriptData)
        );
        assert_eq!(
            classify_asset_category(Path::new("random_file.unknown")),
            None
        );
    }

    #[test]
    fn test_scanner_discovers_scripts_and_aedata_while_excluding_build_targets() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_assets_scan_scripts_{unique}"));
        let _ = std::fs::remove_dir_all(&root);
        let layout = ae_world::ProjectWorkspaceLayout::new(&root);
        layout.ensure_directories().expect("ensure workspace tree");

        let data_dir = layout.content_dir().join("Data");
        let target_enemy_dir = layout.scripts_dir().join("crates").join("target_enemy");
        let cargo_target_dir = layout.scripts_dir().join(".cargo_target").join("debug");
        let aeon_stub_dir = layout.scripts_dir().join(".aeon");
        let script_target_dir = layout.script_target_dir().join("release");

        for dir in [
            &data_dir,
            &target_enemy_dir,
            &cargo_target_dir,
            &aeon_stub_dir,
            &script_target_dir,
        ] {
            std::fs::create_dir_all(dir).expect("mkdir test tree");
        }

        std::fs::write(data_dir.join("rifle.aedata"), b"{}").expect("write aedata");
        std::fs::write(layout.scripts_dir().join("player.wasm"), b"\0asm")
            .expect("write player wasm");
        std::fs::write(target_enemy_dir.join("turret.rhai"), b"fn ae_update(dt) {}")
            .expect("write turret rhai");
        std::fs::write(cargo_target_dir.join("ignored.wasm"), b"\0asm")
            .expect("write cargo target wasm");
        std::fs::write(aeon_stub_dir.join("aeon_api.rhai"), b"fn stub() {}")
            .expect("write stub rhai");
        std::fs::write(script_target_dir.join("ignored2.wasm"), b"\0asm")
            .expect("write intermediate wasm");

        let snap = collect_workspace_snapshot_at(&root, false, &[], &[], &[]);
        let mut names: Vec<String> = snap.items.iter().map(|i| i.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["player.wasm", "rifle.aedata", "turret.rhai"]);
        assert!(data_dir.join("rifle.aedata.aemeta").is_file());
        assert!(!aeon_stub_dir.join("aeon_api.rhai.aemeta").exists());
        assert!(!cargo_target_dir.join("ignored.wasm.aemeta").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_format_file_size() {
        assert_eq!(AssetBrowserState::format_file_size(500), "500 B");
        assert_eq!(AssetBrowserState::format_file_size(2048), "2.0 KB");
        assert_eq!(
            AssetBrowserState::format_file_size(1024 * 1024 * 5),
            "5.00 MB"
        );
    }

    #[test]
    fn test_apply_scan_snapshot_detects_change_and_keeps_unchanged_false() {
        let mut state = AssetBrowserState::new();
        let snapshot = AssetScanSnapshot {
            items: Vec::new(),
            subfolders: vec![PathBuf::from("assets/models")],
        };
        assert!(apply_scan_snapshot(&mut state, snapshot));
        let unchanged = AssetScanSnapshot {
            items: Vec::new(),
            subfolders: vec![PathBuf::from("assets/models")],
        };
        assert!(!apply_scan_snapshot(&mut state, unchanged));
    }
}
