// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parallel Scene Asset Collector & Background Parsing Pipeline.
//!
//! Collects unique asset dependencies (`SceneAssetBinding`) from decoded world records
//! and parses GLTF geometry and RGBA texture payloads in parallel across `rayon` threads.

use ae_mesh::{ParsedModelData, is_safe_path, parse_gltf_file};
use ae_plugin_api::EntityGuid;
use ae_world::{
    EntityRecord, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding, SpatialCellCoord,
    component_type_hash,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// Parsed texture data bundled with its canonicalized filesystem path.
pub type ParsedTextureItem = (PathBuf, image::RgbaImage);

/// Tuple pairing a virtual asset path with its parallel background parse outcome.
pub type ParsedTextureEntry = (String, Result<ParsedTextureItem, String>);

/// Bundle of parsed asset data and binary `EntityRecord`s returned by background workers.
pub struct PendingSceneData {
    /// Persistent [`EntityGuid`] read from the loaded `.aeworld` header.
    pub world_guid: EntityGuid,
    /// Decoded binary entity records collected from persistent and partitioned world tables.
    pub entities: Vec<EntityRecord>,
    /// Partitioned world directory path when loaded from a modular `world.aeworld` directory.
    pub saved_world_dir: Option<PathBuf>,
    /// CRC32 map of loaded partition cells used for subsequent dirty-only saves.
    pub cell_crcs: HashMap<SpatialCellCoord, u32>,
    /// Pre-parsed 3D GLTF/GLB geometry and skinning payloads.
    pub parsed_models: Vec<(String, Result<ParsedModelData, String>)>,
    /// Pre-parsed 2D texture RGBA payloads.
    pub parsed_textures: Vec<ParsedTextureEntry>,
}

/// Parameters required to spawn parallel background scene asset parsing.
pub struct SceneAssetParseRequest {
    /// Persistent world GUID parsed from archive index.
    pub world_guid: EntityGuid,
    /// Decoded entity records from the archive.
    pub entities: Vec<EntityRecord>,
    /// Resolved partitioned world directory if loaded from modular partitions.
    pub saved_world_dir: Option<PathBuf>,
    /// Loaded spatial partition CRC32 map.
    pub cell_crcs: HashMap<SpatialCellCoord, u32>,
    /// Unique validated model paths to parse on worker threads.
    pub models_list: Vec<String>,
    /// Unique validated texture paths to decode on worker threads.
    pub textures_list: Vec<String>,
    /// Human-readable world path label for diagnostics logging.
    pub world_label: String,
}

/// Deduplicated, traversal-validated asset dependency paths extracted from scene records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneAssetPathSet {
    /// Unique validated model/mesh paths (including `LodGroup` tiers).
    pub models: Vec<String>,
    /// Unique validated texture paths (sprites and `LineRenderer` texture slots).
    pub textures: Vec<String>,
    /// Unique validated custom WGSL shader paths (`LineRenderer::custom_shader`).
    pub shaders: Vec<String>,
}

fn validate_and_insert_path(
    target: &mut HashSet<String>,
    path: String,
    kind: &str,
) -> std::io::Result<()> {
    if !is_safe_path(&path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("Security Error: Unsafe {kind} path detected: {path}"),
        ));
    }
    target.insert(path);
    Ok(())
}

/// Collects and validates unique model, texture, and custom shader paths referenced by `entities`.
///
/// # Errors
/// Returns `InvalidData` on corrupted `SceneAssetBinding` records or `PermissionDenied` when any
/// referenced path (including `LodGroup` tiers) fails [`is_safe_path`].
pub fn collect_scene_asset_path_set(
    entities: &[EntityRecord],
) -> std::io::Result<SceneAssetPathSet> {
    let binding_hash = component_type_hash(SCENE_ASSET_BINDING_TYPE);
    let mut unique_models = HashSet::new();
    let mut unique_textures = HashSet::new();
    let mut unique_shaders = HashSet::new();

    for rec in entities {
        for comp in &rec.components {
            if comp.type_hash != binding_hash {
                continue;
            }
            let binding = SceneAssetBinding::decode_record(comp)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;

            if let Some(mp) = binding.model_path {
                validate_and_insert_path(&mut unique_models, mp, "model")?;
            }
            if let Some(sp) = binding.sprite_path {
                validate_and_insert_path(&mut unique_textures, sp, "sprite")?;
            }
            for line_tex in [binding.line_texture_path, binding.line_uv1_texture_path]
                .into_iter()
                .flatten()
            {
                validate_and_insert_path(&mut unique_textures, line_tex, "line texture")?;
            }
            if let Some(lsp) = binding.line_shader_path {
                validate_and_insert_path(&mut unique_shaders, lsp, "line shader")?;
            }
            if let Some(lg) = binding.lod_group {
                validate_and_insert_path(&mut unique_models, lg.lod_0_path, "LOD0 model")?;
                if let Some(p1) = lg.lod_1_path {
                    validate_and_insert_path(&mut unique_models, p1, "LOD1 model")?;
                }
                if let Some(p2) = lg.lod_2_path {
                    validate_and_insert_path(&mut unique_models, p2, "LOD2 model")?;
                }
            }
        }
    }

    Ok(SceneAssetPathSet {
        models: unique_models.into_iter().collect(),
        textures: unique_textures.into_iter().collect(),
        shaders: unique_shaders.into_iter().collect(),
    })
}

/// Collects and validates unique GLTF/texture asset paths referenced by decoded entities.
pub fn collect_scene_asset_paths(
    entities: &[EntityRecord],
) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let set = collect_scene_asset_path_set(entities)?;
    Ok((set.models, set.textures))
}

/// Spawns a `rayon` background task that parses all models and textures referenced by a scene archive
/// in parallel and delivers a [`PendingSceneData`] bundle over the returned channel.
#[must_use]
pub fn spawn_scene_asset_parse(
    req: SceneAssetParseRequest,
) -> Receiver<Result<PendingSceneData, String>> {
    let (tx, rx) = std::sync::mpsc::channel();

    rayon::spawn(move || {
        let parsed_models: Vec<(String, Result<ParsedModelData, String>)> = req
            .models_list
            .into_par_iter()
            .map(|path| {
                let res = parse_gltf_file(&path, String::new());
                (path, res)
            })
            .collect();

        let parsed_textures: Vec<ParsedTextureEntry> = req
            .textures_list
            .into_par_iter()
            .map(|path| {
                let canonical = std::fs::canonicalize(&path)
                    .map_err(|e| format!("Failed to canonicalize texture path '{path}': {e}"));
                let res = canonical.and_then(|c_path| {
                    let cpu = ae_texture::parse_texture_file(&path, ae_texture::ColorSpace::Srgb)?;
                    image::RgbaImage::from_raw(cpu.width, cpu.height, cpu.bytes)
                        .map(|rgba| (c_path, rgba))
                        .ok_or_else(|| format!("Failed to construct RgbaImage for '{path}'"))
                });
                (path, res)
            })
            .collect();

        let _ = tx.send(Ok(PendingSceneData {
            world_guid: req.world_guid,
            entities: req.entities,
            saved_world_dir: req.saved_world_dir,
            cell_crcs: req.cell_crcs,
            parsed_models,
            parsed_textures,
        }));
        log::info!(
            "Finished parallel background parsing for world: {}",
            req.world_label
        );
    });

    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::{ComponentRecord, GuidGenerator, SavedLodPaths};

    #[test]
    fn test_collect_scene_asset_paths_deduplicates_and_rejects_traversal() {
        let mut ids = GuidGenerator::from_seed(77);
        let binding_a = SceneAssetBinding {
            model_path: Some("assets/models/hero.glb".to_string()),
            sprite_path: Some("assets/textures/albedo.png".to_string()),
            line_texture_path: None,
            line_uv1_texture_path: None,
            line_shader_path: Some("assets/shaders/glow.wgsl".to_string()),
            lod_group: Some(SavedLodPaths {
                lod_0_path: "assets/models/hero.glb".to_string(),
                lod_1_path: Some("assets/models/hero_lod1.glb".to_string()),
                lod_2_path: None,
                threshold_1: 20.0,
                threshold_2: 60.0,
            }),
        };
        let rec_a = EntityRecord {
            guid: ids.next_entity_guid(),
            parent_guid: None,
            components: vec![
                ComponentRecord::from_value(
                    SCENE_ASSET_BINDING_TYPE,
                    ae_world::SCENE_ASSET_BINDING_SCHEMA_VERSION,
                    &binding_a,
                )
                .expect("encode binding"),
            ],
        };

        let set = collect_scene_asset_path_set(std::slice::from_ref(&rec_a)).expect("collect set");
        assert_eq!(set.shaders, vec!["assets/shaders/glow.wgsl".to_string()]);
        let (models, textures) = collect_scene_asset_paths(&[rec_a]).expect("collect paths");
        assert_eq!(models.len(), 2);
        assert!(models.contains(&"assets/models/hero.glb".to_string()));
        assert!(models.contains(&"assets/models/hero_lod1.glb".to_string()));
        assert_eq!(textures, vec!["assets/textures/albedo.png".to_string()]);

        let unsafe_binding = SceneAssetBinding {
            model_path: Some("../../etc/passwd".to_string()),
            sprite_path: None,
            line_texture_path: None,
            line_uv1_texture_path: None,
            line_shader_path: None,
            lod_group: None,
        };
        let bad_rec = EntityRecord {
            guid: ids.next_entity_guid(),
            parent_guid: None,
            components: vec![
                ComponentRecord::from_value(SCENE_ASSET_BINDING_TYPE, 1, &unsafe_binding)
                    .expect("encode unsafe binding"),
            ],
        };
        let err =
            collect_scene_asset_path_set(&[bad_rec]).expect_err("reject unsafe traversal path");
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);

        // LodGroup traversal path and backslash traversal must also fail closed with PermissionDenied.
        let unsafe_lod = SceneAssetBinding {
            model_path: None,
            sprite_path: None,
            line_texture_path: None,
            line_uv1_texture_path: None,
            line_shader_path: None,
            lod_group: Some(SavedLodPaths {
                lod_0_path: "assets/models/ok.glb".to_string(),
                lod_1_path: Some("..\\secret.glb".to_string()),
                lod_2_path: None,
                threshold_1: 10.0,
                threshold_2: 30.0,
            }),
        };
        let bad_lod_rec = EntityRecord {
            guid: ids.next_entity_guid(),
            parent_guid: None,
            components: vec![
                ComponentRecord::from_value(
                    SCENE_ASSET_BINDING_TYPE,
                    ae_world::SCENE_ASSET_BINDING_SCHEMA_VERSION,
                    &unsafe_lod,
                )
                .expect("encode unsafe lod binding"),
            ],
        };
        let lod_err =
            collect_scene_asset_path_set(&[bad_lod_rec]).expect_err("reject unsafe LOD traversal");
        assert_eq!(lod_err.kind(), std::io::ErrorKind::PermissionDenied);
    }
}
