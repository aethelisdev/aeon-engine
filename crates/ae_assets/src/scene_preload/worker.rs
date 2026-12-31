// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `rayon`-backed worker implementation for VFS-native scene preloading.

use super::types::{
    AtomicPreloadProgress, DecodedModelPayload, DecodedScenePayload, DecodedTexturePayload,
    DecodedVfsModel, DecodedVfsShader, DecodedVfsTexture, MAX_PRELOAD_SHADER_BYTES, PreloadPhase,
    ScenePreloadHandle, VfsScenePreloadRequest,
};
use crate::scene_assets::collect_scene_asset_path_set;
use crate::vfs_world::decode_world_document_from_vfs_cancellable;
use ae_mesh::parse_gltf_bytes;
use ae_plugin_api::SceneEnvironmentSettings;
use ae_texture::{ColorSpace, parse_texture_bytes};
use ae_world::{
    COOKED_MESH_MAGIC, COOKED_TEXTURE_MAGIC, CookedMesh, CookedTexture, VfsProvider,
    sanitize_virtual_path,
};
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

fn is_cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Acquire)
}

pub(crate) fn normalize_loaded_keys(keys: &HashSet<String>) -> HashSet<String> {
    let mut out = HashSet::with_capacity(keys.len());
    for raw in keys {
        // Ignore unsafe/invalid entries so malformed paths can never spoof reuse deduplication.
        if let Ok(clean) = sanitize_virtual_path(raw) {
            out.insert(clean.to_string_lossy().replace('\\', "/"));
        }
    }
    out
}

fn read_vfs_asset(
    vfs: &dyn VfsProvider,
    virtual_path: &str,
    kind: &str,
) -> Result<(std::path::PathBuf, Vec<u8>), (String, String)> {
    let clean_key = sanitize_virtual_path(virtual_path)
        .map_err(|e| (virtual_path.to_string(), format!("Unsafe {kind} path: {e}")))?;
    let bytes = vfs
        .read_bytes(virtual_path)
        .map_err(|e| (virtual_path.to_string(), format!("VFS read failed: {e}")))?;
    Ok((clean_key, bytes))
}

fn partition_reused_and_pending(
    paths: Vec<String>,
    already_loaded: &HashSet<String>,
) -> (Vec<String>, Vec<String>) {
    let mut reused = Vec::new();
    let mut pending = Vec::new();
    for path in paths {
        let normalized = sanitize_virtual_path(&path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.replace('\\', "/"));
        if already_loaded.contains(&normalized) {
            reused.push(path);
        } else {
            pending.push(path);
        }
    }
    (reused, pending)
}

fn decode_single_model(
    vfs: &dyn VfsProvider,
    virtual_path: String,
) -> Result<DecodedVfsModel, (String, String)> {
    let (clean_key, bytes) = read_vfs_asset(vfs, &virtual_path, "model")?;
    if bytes.starts_with(&COOKED_MESH_MAGIC) {
        let cooked = CookedMesh::decode(&bytes).map_err(|e| {
            (
                virtual_path.clone(),
                format!("Cooked mesh decode failed: {e}"),
            )
        })?;
        return Ok(DecodedVfsModel {
            virtual_path,
            clean_key,
            payload: DecodedModelPayload::Cooked(cooked),
        });
    }
    let parsed = parse_gltf_bytes(&bytes, clean_key.clone(), &virtual_path, String::new())
        .map_err(|e| (virtual_path.clone(), e))?;
    Ok(DecodedVfsModel {
        virtual_path,
        clean_key,
        payload: DecodedModelPayload::Gltf(Box::new(parsed)),
    })
}

fn decode_single_texture(
    vfs: &dyn VfsProvider,
    virtual_path: String,
) -> Result<DecodedVfsTexture, (String, String)> {
    let (clean_key, bytes) = read_vfs_asset(vfs, &virtual_path, "texture")?;
    if bytes.starts_with(&COOKED_TEXTURE_MAGIC) {
        let cooked = CookedTexture::decode(&bytes).map_err(|e| {
            (
                virtual_path.clone(),
                format!("Cooked texture decode failed: {e}"),
            )
        })?;
        return Ok(DecodedVfsTexture {
            virtual_path,
            clean_key,
            payload: DecodedTexturePayload::Cooked(cooked),
        });
    }
    let cpu = parse_texture_bytes(&bytes, &virtual_path, ColorSpace::Srgb)
        .map_err(|e| (virtual_path.clone(), e))?;
    Ok(DecodedVfsTexture {
        virtual_path,
        clean_key,
        payload: DecodedTexturePayload::Cpu(cpu),
    })
}

fn decode_single_shader(
    vfs: &dyn VfsProvider,
    virtual_path: String,
) -> Result<DecodedVfsShader, (String, String)> {
    let (clean_key, bytes) = read_vfs_asset(vfs, &virtual_path, "shader")?;
    if bytes.len() > MAX_PRELOAD_SHADER_BYTES {
        return Err((
            virtual_path,
            format!(
                "Shader exceeds preload size limit ({} > {MAX_PRELOAD_SHADER_BYTES})",
                bytes.len()
            ),
        ));
    }
    let source = String::from_utf8(bytes)
        .map_err(|e| (virtual_path.clone(), format!("Invalid UTF-8 shader: {e}")))?;
    Ok(DecodedVfsShader {
        virtual_path,
        clean_key,
        source,
    })
}

type BatchDecodeOutput<T> = (Vec<T>, Vec<(String, String)>);

fn decode_batch_parallel<T, F>(
    paths: Vec<String>,
    vfs: &Arc<dyn VfsProvider>,
    cancel_flag: &Arc<AtomicBool>,
    progress: &Arc<AtomicPreloadProgress>,
    decode_one: F,
) -> Option<BatchDecodeOutput<T>>
where
    T: Send,
    F: Fn(&dyn VfsProvider, String) -> Result<T, (String, String)> + Sync,
{
    let results: Vec<Option<Result<T, (String, String)>>> = paths
        .into_par_iter()
        .map(|path| {
            if is_cancelled(cancel_flag) {
                return None;
            }
            let res = decode_one(vfs.as_ref(), path);
            progress.mark_asset_decoded();
            Some(res)
        })
        .collect();
    if is_cancelled(cancel_flag) {
        return None;
    }
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for res in results.into_iter().flatten() {
        match res {
            Ok(item) => ok.push(item),
            Err(err) => failed.push(err),
        }
    }
    Some((ok, failed))
}

fn fail(
    progress: &AtomicPreloadProgress,
    tx: &Sender<Result<DecodedScenePayload, String>>,
    phase: PreloadPhase,
    msg: String,
) {
    progress.set(phase, progress.snapshot().fraction);
    let _ = tx.send(Err(msg));
}

fn run_preload_worker(
    req: VfsScenePreloadRequest,
    progress: Arc<AtomicPreloadProgress>,
    tx: Sender<Result<DecodedScenePayload, String>>,
) {
    if is_cancelled(&req.cancel_flag) {
        fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
        return;
    }

    progress.set(PreloadPhase::ReadingWorld, 0.0);
    let clean_world_path = match sanitize_virtual_path(&req.world_virtual_path) {
        Ok(p) => p.to_string_lossy().replace('\\', "/"),
        Err(e) => {
            fail(
                &progress,
                &tx,
                PreloadPhase::Failed,
                format!("Unsafe world path '{}': {e}", req.world_virtual_path),
            );
            return;
        }
    };

    let (doc, is_partitioned) = match decode_world_document_from_vfs_cancellable(
        req.vfs.as_ref(),
        &clean_world_path,
        req.known_component_hashes.as_ref(),
        Some(&req.cancel_flag),
    ) {
        Ok(pair) => pair,
        Err(e) => {
            if is_cancelled(&req.cancel_flag) {
                fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
            } else {
                fail(
                    &progress,
                    &tx,
                    PreloadPhase::Failed,
                    format!("Failed to decode world '{clean_world_path}': {e}"),
                );
            }
            return;
        }
    };

    if is_cancelled(&req.cancel_flag) {
        fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
        return;
    }

    progress.set(PreloadPhase::CollectingPaths, 0.15);
    let world_guid = doc.world_guid;
    let is_2d = doc.is_2d;
    let cell_size = doc.cell_size;
    let available_cells: HashSet<_> = doc.cells.keys().copied().collect();
    let entities = doc.into_all_entities();

    let path_set = match collect_scene_asset_path_set(&entities) {
        Ok(set) => set,
        Err(e) => {
            fail(
                &progress,
                &tx,
                PreloadPhase::Failed,
                format!("Invalid asset dependency in '{clean_world_path}': {e}"),
            );
            return;
        }
    };

    let loaded_models = normalize_loaded_keys(&req.already_loaded_models);
    let loaded_textures = normalize_loaded_keys(&req.already_loaded_textures);
    let loaded_shaders = normalize_loaded_keys(&req.already_loaded_shaders);

    let (reused_models, pending_models) =
        partition_reused_and_pending(path_set.models, &loaded_models);
    let (reused_textures, pending_textures) =
        partition_reused_and_pending(path_set.textures, &loaded_textures);
    let (reused_shaders, pending_shaders) =
        partition_reused_and_pending(path_set.shaders, &loaded_shaders);

    let total_assets = (pending_models.len() + pending_textures.len() + pending_shaders.len())
        .min(u32::MAX as usize) as u32;
    progress.set_total_assets(total_assets);
    progress.set(PreloadPhase::DecodingAssets, 0.15);

    let Some((decoded_models, model_errs)) = decode_batch_parallel(
        pending_models,
        &req.vfs,
        &req.cancel_flag,
        &progress,
        decode_single_model,
    ) else {
        fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
        return;
    };
    let Some((decoded_textures, texture_errs)) = decode_batch_parallel(
        pending_textures,
        &req.vfs,
        &req.cancel_flag,
        &progress,
        decode_single_texture,
    ) else {
        fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
        return;
    };
    let Some((decoded_shaders, shader_errs)) = decode_batch_parallel(
        pending_shaders,
        &req.vfs,
        &req.cancel_flag,
        &progress,
        decode_single_shader,
    ) else {
        fail(&progress, &tx, PreloadPhase::Cancelled, "Cancelled".into());
        return;
    };

    let mut failed_assets =
        Vec::with_capacity(model_errs.len() + texture_errs.len() + shader_errs.len());
    failed_assets.extend(model_errs);
    failed_assets.extend(texture_errs);
    failed_assets.extend(shader_errs);

    progress.set(PreloadPhase::Ready, 0.90);
    let environment = extract_scene_environment_from_records(&entities);
    let _ = tx.send(Ok(DecodedScenePayload {
        world_guid,
        is_2d,
        cell_size,
        is_partitioned,
        available_cells,
        environment,
        entities,
        reused_models,
        reused_textures,
        reused_shaders,
        decoded_models,
        decoded_textures,
        decoded_shaders,
        failed_assets,
    }));
}

/// Extracts an optional serialized [`SceneEnvironmentSettings`] component record from `entities`,
/// falling back to [`SceneEnvironmentSettings::default()`] when absent or malformed.
///
/// Keeps `.aeworld` binary headers 100% backward-compatible while allowing per-scene atmosphere,
/// lighting, fog, and gravity overrides.
#[must_use]
pub fn extract_scene_environment_from_records(
    entities: &[ae_world::EntityRecord],
) -> SceneEnvironmentSettings {
    let env_hash = ae_world::component_type_hash("SceneEnvironmentSettings");
    for rec in entities {
        for comp in &rec.components {
            if comp.type_hash == env_hash
                && let Ok(env) = comp.decode_as::<SceneEnvironmentSettings>()
            {
                return env.sanitized();
            }
        }
    }
    SceneEnvironmentSettings::default()
}

/// Spawns a VFS-native background scene preload job on the global `rayon` pool.
///
/// Works identically across `DiskVFS`, `.aepak` archives, and Android APK virtual filesystems.
/// Callers must pair spawning with `AssetManager::begin_preload_guard()` and release the guard
/// immediately after acquiring `StagingAssetPins` when the payload arrives (or on cancel/failure).
#[must_use]
pub fn spawn_vfs_scene_preload(req: VfsScenePreloadRequest) -> ScenePreloadHandle {
    let progress = Arc::new(AtomicPreloadProgress::new());
    let cancel_flag = Arc::clone(&req.cancel_flag);
    let (tx, rx) = std::sync::mpsc::channel();
    let worker_progress = Arc::clone(&progress);
    rayon::spawn(move || run_preload_worker(req, worker_progress, tx));
    ScenePreloadHandle::new(progress, rx, cancel_flag)
}
