// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Project dependency graph scanner resolving worlds, partitioned cells, `.aemeta` GUIDs,
//! and referenced models, textures, audio clips, shaders, and prefabs.

use crate::error::{ExportError, ExportResult};
use ae_plugin_api::{ScriptDataValue, ScriptPropertyValue, ScriptStack};
use ae_world::pak::normalize_pak_path;
use ae_world::{
    AssetGuid, AssetKind, AssetMeta, ProjectWorkspaceLayout, SCENE_ASSET_BINDING_TYPE,
    SceneAssetBinding, WorldDocument, asset_guid_from_virtual_path, component_type_hash,
    decode_script_data_auto, is_excluded_workspace_scan_dir,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Minimal `aeon_project.json` fields inspected and packaged during export.
///
/// Reuses [`ae_world::SceneManifestEntry`] directly so `ae_export` and runtime scene resolution
/// share one authoritative manifest schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportProjectManifest {
    /// Human-readable project title.
    #[serde(default = "default_project_name")]
    pub name: String,
    /// Relative virtual path to the entry `.aeworld` launched on startup.
    #[serde(default = "default_entry_scene")]
    pub entry_scene: String,
    /// Optional lightweight intermediate `.aeworld` scene used between heavy `Single` transitions.
    #[serde(default)]
    pub transition_scene: Option<String>,
    /// Ordered list of registered project scenes included in the exported `.aepak`.
    #[serde(default)]
    pub scenes: Vec<ae_world::SceneManifestEntry>,
    /// Whether the project runs primarily in 2D mode.
    #[serde(default)]
    pub is_2d: bool,
}

fn default_project_name() -> String {
    "AeonGame".to_string()
}

fn default_entry_scene() -> String {
    ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL.to_string()
}

/// Discovered world manifest and its associated `.aechunk` files.
#[derive(Debug, Clone)]
pub struct DiscoveredWorld {
    /// Normalized virtual path inside `.aepak` (e.g., `"Worlds/MainWorld/world.aeworld"`).
    pub virtual_path: String,
    /// Absolute or workspace-relative path to the `.aeworld` file on disk.
    pub disk_path: PathBuf,
    /// `true` when the world stores entities across external `cells/*.aechunk` files.
    pub is_partitioned: bool,
    /// Partition cell files as `(virtual_path, disk_path)`.
    pub chunk_files: Vec<(String, PathBuf)>,
}

/// Discovered source asset referenced by one or more worlds to be cooked/packed.
#[derive(Debug, Clone)]
pub struct DiscoveredAsset {
    /// Persistent 128-bit GUID (from `.aemeta` when present, or seeded from virtual path).
    pub guid: AssetGuid,
    /// Normalized virtual path stored in `.aepak` Table of Contents.
    pub virtual_path: String,
    /// Source file location on disk.
    pub disk_path: PathBuf,
    /// Semantic asset kind driving the cooker pipeline.
    pub kind: AssetKind,
    /// Opt-in flag copied from `.aemeta` instructing texture cooking to emit a 1-bit `.hitmask`.
    pub generate_alpha_hit_mask: bool,
}

/// Complete dependency closure discovered for a project export run.
#[derive(Debug, Clone)]
pub struct DependencyGraph {
    /// Root directory of the Aeon Engine project workspace.
    pub project_root: PathBuf,
    /// Serialized `aeon_project.json` bytes packaged at archive root.
    pub project_config_bytes: Vec<u8>,
    /// Normalized virtual path of the entry world.
    pub entry_world: String,
    /// All worlds and partition cells included in the export.
    pub worlds: Vec<DiscoveredWorld>,
    /// Deduplicated list of referenced assets on disk.
    pub assets: Vec<DiscoveredAsset>,
    /// Non-fatal warnings for referenced virtual paths missing on disk.
    pub warnings: Vec<String>,
}

/// Scans `project_root` and `selected_worlds` (always ensuring the `aeon_project.json` entry
/// world is included) to construct a deduplicated [`DependencyGraph`].
///
/// # Errors
/// Returns [`ExportError::ProjectNotFound`] if `project_root` does not exist or no valid world
/// can be loaded, or [`ExportError::WorldIo`] / [`ExportError::Io`] on decode failures.
pub fn collect_project_dependencies(
    project_root: &Path,
    selected_worlds: &[PathBuf],
) -> ExportResult<DependencyGraph> {
    if !project_root.is_dir() {
        return Err(ExportError::ProjectNotFound(format!(
            "Project directory does not exist: {}",
            project_root.display()
        )));
    }

    let layout = ProjectWorkspaceLayout::new(project_root);
    let proj_json_path = project_root.join("aeon_project.json");
    let (mut manifest, existing_config_bytes) = if proj_json_path.is_file() {
        let raw = std::fs::read(&proj_json_path)?;
        let parsed: ExportProjectManifest = serde_json::from_slice(&raw)
            .map_err(|e| ExportError::ProjectNotFound(format!("Invalid aeon_project.json: {e}")))?;
        (parsed, Some(raw))
    } else {
        (
            ExportProjectManifest {
                name: default_project_name(),
                entry_scene: default_entry_scene(),
                transition_scene: None,
                scenes: Vec::new(),
                is_2d: false,
            },
            None,
        )
    };

    let mut world_candidates: Vec<PathBuf> = Vec::new();
    let mut warnings = Vec::new();
    let mut entry_world = ae_world::sanitize_scene_virtual_path(&manifest.entry_scene)
        .unwrap_or_else(|_| {
            warnings.push(format!(
                "Invalid entry_scene rejected and skipped: {}",
                manifest.entry_scene
            ));
            String::new()
        });
    let entry_exists_on_disk = if entry_world.is_empty() {
        false
    } else {
        let entry_disk = resolve_world_disk_path(project_root, Path::new(&entry_world));
        let exists = entry_disk.is_file();
        if exists {
            world_candidates.push(entry_disk);
        }
        exists
    };
    for entry in &manifest.scenes {
        let Ok(scene_virt) = ae_world::sanitize_scene_virtual_path(&entry.path) else {
            warnings.push(format!(
                "Invalid scene path for '{}' rejected and skipped: {}",
                entry.name, entry.path
            ));
            continue;
        };
        let scene_disk = resolve_world_disk_path(project_root, Path::new(&scene_virt));
        if scene_disk.is_file() {
            if !world_candidates.contains(&scene_disk) {
                world_candidates.push(scene_disk);
            }
        } else {
            warnings.push(format!(
                "Registered scene '{}' missing on disk and skipped: {scene_virt}",
                entry.name
            ));
        }
    }
    for extra in selected_worlds {
        let resolved = resolve_world_disk_path(project_root, extra);
        if resolved.is_file() && !world_candidates.contains(&resolved) {
            world_candidates.push(resolved);
        }
    }
    // Append `transition_scene` last so a missing `entry_scene` never promotes the transition
    // placeholder world to `worlds[0]` (`entry_world`).
    if let Some(ref transition) = manifest.transition_scene {
        match ae_world::sanitize_scene_virtual_path(transition) {
            Ok(transition_virt) => {
                let transition_disk =
                    resolve_world_disk_path(project_root, Path::new(&transition_virt));
                if transition_disk.is_file() {
                    if !world_candidates.contains(&transition_disk) {
                        world_candidates.push(transition_disk);
                    }
                } else {
                    warnings.push(format!(
                        "Registered transition_scene missing on disk and skipped: {transition_virt}"
                    ));
                }
            }
            Err(_) => {
                warnings.push(format!(
                    "Invalid transition_scene path rejected and skipped: {transition}"
                ));
            }
        }
    }

    if world_candidates.is_empty() {
        return Err(ExportError::ProjectNotFound(format!(
            "No exportable .aeworld found in project '{}'",
            project_root.display()
        )));
    }

    let binding_hash = component_type_hash(SCENE_ASSET_BINDING_TYPE);
    let script_stack_hash = component_type_hash("ScriptStack");
    let mut worlds = Vec::with_capacity(world_candidates.len());
    let mut asset_map: BTreeMap<String, (AssetKind, Option<AssetGuid>)> = BTreeMap::new();
    let mut first_world_is_2d = false;

    for (idx, world_disk) in world_candidates.into_iter().enumerate() {
        let (doc, _cell_crcs, is_partitioned) = WorldDocument::load_auto(&world_disk, None)?;
        if idx == 0 {
            first_world_is_2d = doc.is_2d;
        }
        let world_virt = to_project_virtual_path(project_root, &world_disk);
        let world_parent_virt = Path::new(&world_virt)
            .parent()
            .map_or_else(String::new, |p| normalize_pak_path(&p.to_string_lossy()));

        let mut chunk_files = Vec::new();
        if is_partitioned && let Some(dir) = world_disk.parent() {
            for coord in doc.cells.keys() {
                let rel_chunk = coord.relative_chunk_path();
                let disk_chunk = dir.join(&rel_chunk);
                if disk_chunk.is_file() {
                    let virt_chunk = if world_parent_virt.is_empty() {
                        rel_chunk
                    } else {
                        format!("{world_parent_virt}/{rel_chunk}")
                    };
                    chunk_files.push((normalize_pak_path(&virt_chunk), disk_chunk));
                }
            }
        }

        collect_world_asset_refs(&doc, binding_hash, script_stack_hash, &mut asset_map);

        worlds.push(DiscoveredWorld {
            virtual_path: world_virt,
            disk_path: world_disk,
            is_partitioned,
            chunk_files,
        });
    }

    scan_project_scripts_and_data(project_root, &layout, &mut asset_map);
    expand_nested_script_data_refs(project_root, &layout, &mut asset_map);
    scan_project_ui_assets(project_root, &layout.content_dir(), &mut asset_map);

    let mut assets = Vec::new();
    let mut seen_paths = HashSet::new();

    for (virt_path, (kind, hinted_guid)) in asset_map {
        if let Some(disk_path) = resolve_asset_disk_path(project_root, &layout, &virt_path) {
            let canonical_virt = normalize_pak_path(&virt_path);
            if !seen_paths.insert(canonical_virt.clone()) {
                continue;
            }
            let meta = read_companion_meta(&disk_path);
            let guid = meta
                .as_ref()
                .map(|m| m.guid)
                .or(hinted_guid)
                .unwrap_or_else(|| asset_guid_from_virtual_path(&canonical_virt));
            let generate_alpha_hit_mask = meta.is_some_and(|m| m.generate_alpha_hit_mask);
            let resolved_kind = if kind == AssetKind::Unknown {
                classify_asset_extension(&disk_path)
            } else {
                kind
            };
            assets.push(DiscoveredAsset {
                guid,
                virtual_path: canonical_virt,
                disk_path,
                kind: resolved_kind,
                generate_alpha_hit_mask,
            });
        } else {
            warnings.push(format!(
                "Referenced asset missing on disk and skipped: {virt_path}"
            ));
        }
    }

    let input_config_path = project_root.join("Config/input.json");
    if input_config_path.is_file() {
        assets.push(DiscoveredAsset {
            guid: asset_guid_from_virtual_path("Config/input.json"),
            virtual_path: "Config/input.json".to_string(),
            disk_path: input_config_path,
            kind: AssetKind::Unknown,
            generate_alpha_hit_mask: false,
        });
    }

    let project_config_bytes = match existing_config_bytes {
        Some(raw) if entry_exists_on_disk => raw,
        _ => {
            entry_world = worlds[0].virtual_path.clone();
            manifest.entry_scene = entry_world.clone();
            manifest.is_2d = first_world_is_2d;
            serde_json::to_vec_pretty(&manifest)
                .map_err(|e| ExportError::ProjectNotFound(e.to_string()))?
        }
    };

    Ok(DependencyGraph {
        project_root: project_root.to_path_buf(),
        project_config_bytes,
        entry_world,
        worlds,
        assets,
        warnings,
    })
}

fn collect_world_asset_refs(
    doc: &WorldDocument,
    binding_hash: u64,
    script_stack_hash: u64,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    for asset_ref in &doc.asset_refs {
        if let Some(raw_path) = doc.strings.get(asset_ref.path_string_idx as usize) {
            let norm = normalize_pak_path(raw_path);
            if !norm.is_empty() {
                asset_map
                    .entry(norm)
                    .or_insert((asset_ref.kind, Some(asset_ref.guid)));
            }
        }
    }

    let all_entities = doc
        .persistent_entities
        .iter()
        .chain(doc.cells.values().flat_map(|c| c.entities.iter()));
    for ent in all_entities {
        for comp in &ent.components {
            if comp.type_hash == binding_hash
                && let Ok(binding) = SceneAssetBinding::decode_record(comp)
            {
                collect_binding_paths(&binding, asset_map);
            } else if comp.type_hash == script_stack_hash
                && let Ok(stack) = comp.decode_as::<ScriptStack>()
            {
                collect_script_stack_paths(&stack, asset_map);
            }
        }
    }
}

fn collect_script_stack_paths(
    stack: &ScriptStack,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    for attachment in &stack.entries {
        let script_norm = normalize_pak_path(&attachment.script_path);
        if !script_norm.is_empty() {
            asset_map
                .entry(script_norm)
                .or_insert((AssetKind::Script, None));
        }
        for value in attachment.overrides.values() {
            if let ScriptPropertyValue::AssetPath(raw) = value {
                let norm = normalize_pak_path(raw);
                if !norm.is_empty() {
                    let kind = classify_asset_extension(Path::new(&norm));
                    asset_map.entry(norm).or_insert((kind, None));
                }
            }
        }
    }
}

fn scan_project_ui_assets(
    project_root: &Path,
    content_dir: &Path,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    let Ok(entries) = std::fs::read_dir(content_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "ui" {
                scan_ui_subtree_recursive(project_root, &path, asset_map);
            } else {
                scan_project_ui_assets(project_root, &path, asset_map);
            }
        }
    }
}

fn scan_ui_subtree_recursive(
    project_root: &Path,
    dir: &Path,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_ui_subtree_recursive(project_root, &path, asset_map);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let kind = match ext.as_deref() {
            Some("aeuiloc") => AssetKind::Unknown,
            Some("png") => AssetKind::Texture,
            _ => continue,
        };
        let virt = to_project_virtual_path(project_root, &path);
        asset_map.entry(virt).or_insert((kind, None));
    }
}

fn scan_project_scripts_and_data(
    project_root: &Path,
    layout: &ProjectWorkspaceLayout,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    for (dir, only_kinds) in [
        (
            layout.scripts_dir(),
            [AssetKind::Script, AssetKind::ScriptData],
        ),
        (
            layout.content_dir(),
            [AssetKind::ScriptData, AssetKind::ScriptData],
        ),
    ] {
        if dir.is_dir() {
            walk_filtered_project_assets(project_root, &dir, &only_kinds, asset_map);
        }
    }
}

fn walk_filtered_project_assets(
    project_root: &Path,
    dir: &Path,
    accepted: &[AssetKind; 2],
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !is_excluded_workspace_scan_dir(&path) {
                walk_filtered_project_assets(project_root, &path, accepted, asset_map);
            }
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let kind = classify_asset_extension(&path);
        if kind != accepted[0] && kind != accepted[1] {
            continue;
        }
        let virt = to_project_virtual_path(project_root, &path);
        if !virt.is_empty() {
            asset_map.entry(virt).or_insert((kind, None));
        }
    }
}

fn expand_nested_script_data_refs(
    project_root: &Path,
    layout: &ProjectWorkspaceLayout,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    let mut visited = HashSet::new();
    let mut queue: Vec<String> = asset_map
        .iter()
        .filter(|(_, (kind, _))| *kind == AssetKind::ScriptData)
        .map(|(path, _)| path.clone())
        .collect();

    while let Some(virt) = queue.pop() {
        if !visited.insert(virt.clone()) {
            continue;
        }
        let Some(disk_path) = resolve_asset_disk_path(project_root, layout, &virt) else {
            continue;
        };
        let Ok(raw) = std::fs::read(&disk_path) else {
            continue;
        };
        let Ok(data_asset) = decode_script_data_auto(&raw) else {
            continue;
        };
        for value in data_asset.fields.values() {
            collect_script_data_asset_refs(value, asset_map, &mut queue);
        }
    }
}

fn collect_script_data_asset_refs(
    value: &ScriptDataValue,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
    data_queue: &mut Vec<String>,
) {
    match value {
        ScriptDataValue::AssetPath(raw) => {
            let norm = normalize_pak_path(raw);
            if norm.is_empty() {
                return;
            }
            let kind = classify_asset_extension(Path::new(&norm));
            asset_map.entry(norm.clone()).or_insert((kind, None));
            if kind == AssetKind::ScriptData {
                data_queue.push(norm);
            }
        }
        ScriptDataValue::List(items) => {
            for item in items {
                collect_script_data_asset_refs(item, asset_map, data_queue);
            }
        }
        _ => {}
    }
}

fn collect_binding_paths(
    binding: &SceneAssetBinding,
    asset_map: &mut BTreeMap<String, (AssetKind, Option<AssetGuid>)>,
) {
    if let Some(ref mp) = binding.model_path {
        let norm = normalize_pak_path(mp);
        if !norm.is_empty() {
            asset_map.entry(norm).or_insert((AssetKind::Model, None));
        }
    }
    if let Some(ref sp) = binding.sprite_path {
        let norm = normalize_pak_path(sp);
        if !norm.is_empty() {
            asset_map.entry(norm).or_insert((AssetKind::Texture, None));
        }
    }
    for tex in [&binding.line_texture_path, &binding.line_uv1_texture_path]
        .into_iter()
        .flatten()
    {
        let norm = normalize_pak_path(tex);
        if !norm.is_empty() {
            asset_map.entry(norm).or_insert((AssetKind::Texture, None));
        }
    }
    if let Some(ref lsp) = binding.line_shader_path {
        let norm = normalize_pak_path(lsp);
        if !norm.is_empty() {
            asset_map.entry(norm).or_insert((AssetKind::Shader, None));
        }
    }
    if let Some(ref lod) = binding.lod_group {
        for p in [
            Some(lod.lod_0_path.as_str()),
            lod.lod_1_path.as_deref(),
            lod.lod_2_path.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            let norm = normalize_pak_path(p);
            if !norm.is_empty() {
                asset_map.entry(norm).or_insert((AssetKind::Model, None));
            }
        }
    }
}

fn resolve_world_disk_path(project_root: &Path, candidate: &Path) -> PathBuf {
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        project_root.join(candidate)
    }
}

fn to_project_virtual_path(project_root: &Path, disk_path: &Path) -> String {
    let rel = disk_path.strip_prefix(project_root).unwrap_or(disk_path);
    normalize_pak_path(&rel.to_string_lossy())
}

fn resolve_asset_disk_path(
    project_root: &Path,
    layout: &ProjectWorkspaceLayout,
    virt_path: &str,
) -> Option<PathBuf> {
    let clean = virt_path.trim_start_matches('/');
    let candidates = [
        project_root.join(clean),
        layout.content_dir().join(clean),
        project_root.join("assets").join(clean),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn read_companion_meta(asset_disk_path: &Path) -> Option<AssetMeta> {
    let meta_path = AssetMeta::companion_path(asset_disk_path);
    let bytes = std::fs::read(meta_path).ok()?;
    AssetMeta::decode(&bytes).ok()
}

/// Infers semantic [`AssetKind`] from file extension when world metadata omitted the kind.
#[must_use]
pub fn classify_asset_extension(path: &Path) -> AssetKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "gltf" | "obj" => AssetKind::Model,
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "webp" => AssetKind::Texture,
        "wav" | "ogg" | "mp3" | "flac" => AssetKind::Audio,
        "wgsl" => AssetKind::Shader,
        "aeprefab" => AssetKind::Prefab,
        "wasm" | "rhai" => AssetKind::Script,
        "aedata" => AssetKind::ScriptData,
        _ => AssetKind::Unknown,
    }
}
