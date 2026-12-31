// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic tests for VFS-native scene preloading, reuse partitioning, cancellation, and
//! corrupt/traversal error handling.

use super::*;
use ae_plugin_api::EntityGuid;
use ae_world::{
    AssetKind, ComponentRecord, EntityRecord, PakBuilder, PakCodec, PakMemoryVfsProvider,
    PartitionCell, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding, SpatialCellCoord, VfsProvider,
    WorldDocument,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

fn wait_for_result(handle: &ScenePreloadHandle) -> Result<DecodedScenePayload, String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(res) = handle.try_take_result() {
            return res;
        }
        assert!(Instant::now() < deadline, "preload worker timed out");
        std::thread::yield_now();
    }
}

fn make_binding_record(guid: EntityGuid, binding: SceneAssetBinding) -> EntityRecord {
    let mut rec = EntityRecord::new(guid, None);
    rec.components.push(
        ComponentRecord::from_value(
            SCENE_ASSET_BINDING_TYPE,
            ae_world::SCENE_ASSET_BINDING_SCHEMA_VERSION,
            &binding,
        )
        .expect("encode binding"),
    );
    rec
}

#[test]
fn test_vfs_preload_partitions_reused_assets_and_decodes_shader_and_png() {
    let mut doc = WorldDocument::new(EntityGuid::from_raw(42), true, 128.0);
    doc.persistent_entities.push(make_binding_record(
        EntityGuid::from_raw(100),
        SceneAssetBinding {
            model_path: Some("assets/models/shared.glb".to_string()),
            sprite_path: Some("assets/textures/shared.png".to_string()),
            line_texture_path: Some("assets/textures/new_dot.png".to_string()),
            line_uv1_texture_path: None,
            line_shader_path: Some("assets/shaders/beam.wgsl".to_string()),
            lod_group: None,
        },
    ));
    let world_bytes = doc.encode_full().expect("encode world");

    let mut png_bytes = Vec::new();
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 128, 255]));
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("encode png");

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/Level1.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        world_bytes,
    );
    builder.add_asset(
        "assets/textures/new_dot.png",
        AssetKind::Texture,
        PakCodec::Raw,
        png_bytes,
    );
    builder.add_asset(
        "assets/shaders/beam.wgsl",
        AssetKind::Shader,
        PakCodec::Raw,
        b"@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }".to_vec(),
    );
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs"),
    );

    let handle = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs,
        world_virtual_path: "Worlds/Level1.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: ["./assets/models/shared.glb".to_string()]
            .into_iter()
            .collect(),
        already_loaded_textures: ["assets/textures/shared.png".to_string()]
            .into_iter()
            .collect(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });

    let payload = wait_for_result(&handle).expect("preload succeeds");
    assert_eq!(payload.world_guid, EntityGuid::from_raw(42));
    assert!(payload.is_2d);
    assert!(!payload.is_partitioned);
    assert_eq!(payload.reused_models, vec!["assets/models/shared.glb"]);
    assert_eq!(payload.reused_textures, vec!["assets/textures/shared.png"]);
    assert!(payload.reused_shaders.is_empty());
    assert!(payload.decoded_models.is_empty());
    assert_eq!(payload.decoded_textures.len(), 1);
    assert_eq!(payload.decoded_shaders.len(), 1);
    assert!(payload.failed_assets.is_empty());

    let progress = handle.progress();
    assert_eq!(progress.phase, PreloadPhase::Ready);
    assert!((progress.fraction - 0.90).abs() < 1e-5);
    assert_eq!(progress.decoded_assets, 2);
    assert_eq!(progress.total_assets, 2);
}

#[test]
fn test_vfs_preload_partitioned_world_records_available_cells() {
    let mut doc = WorldDocument::new(EntityGuid::from_raw(99), false, 64.0);
    let cell_coord = SpatialCellCoord::new(1, 0, -1);
    let mut cell = PartitionCell::new(cell_coord);
    cell.entities
        .push(EntityRecord::new(EntityGuid::from_raw(200), None));
    doc.cells.insert(cell_coord, cell.clone());
    let dir = std::env::temp_dir().join(format!(
        "ae_assets_preload_part_{}_{}",
        std::process::id(),
        99
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    doc.save_partitioned_dir(&dir, None)
        .expect("save partitioned dir");
    let manifest_bytes =
        std::fs::read(dir.join(ae_world::WORLD_MANIFEST_FILENAME)).expect("read manifest bytes");
    let chunk_bytes =
        std::fs::read(dir.join(cell_coord.relative_chunk_path())).expect("read chunk bytes");
    let _ = std::fs::remove_dir_all(&dir);

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/Open/world.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        manifest_bytes,
    );
    builder.add_asset(
        &format!("Worlds/Open/{}", cell_coord.relative_chunk_path()),
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        chunk_bytes,
    );
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs"),
    );

    let handle = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs,
        world_virtual_path: "Worlds/Open/world.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });
    let payload = wait_for_result(&handle).expect("partitioned preload succeeds");
    assert!(payload.is_partitioned);
    assert!(!payload.is_2d);
    assert!((payload.cell_size - 64.0).abs() < 1e-5);
    assert!(payload.available_cells.contains(&cell_coord));
    assert_eq!(payload.entities.len(), 1);
}

#[test]
fn test_vfs_preload_cancellation_traversal_and_corrupt_archive_errors() {
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/Corrupt.aeworld",
        AssetKind::Unknown,
        PakCodec::Raw,
        b"NOT_A_VALID_AEWORLD".to_vec(),
    );
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs"),
    );

    // Pre-cancelled job exits immediately with Cancelled phase.
    let cancel_flag = Arc::new(AtomicBool::new(true));
    let cancelled = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs: Arc::clone(&vfs),
        world_virtual_path: "Worlds/Corrupt.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag,
    });
    assert!(wait_for_result(&cancelled).is_err());
    assert_eq!(cancelled.progress().phase, PreloadPhase::Cancelled);

    // Traversal path is rejected safely.
    let traversal = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs: Arc::clone(&vfs),
        world_virtual_path: "../escape.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });
    assert!(wait_for_result(&traversal).is_err());
    assert_eq!(traversal.progress().phase, PreloadPhase::Failed);

    // Corrupt archive returns Err cleanly with Failed phase.
    let corrupt = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs: Arc::clone(&vfs),
        world_virtual_path: "Worlds/Corrupt.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });
    assert!(wait_for_result(&corrupt).is_err());
    assert_eq!(corrupt.progress().phase, PreloadPhase::Failed);

    // Missing archive returns Err cleanly with Failed phase.
    let missing = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs: Arc::clone(&vfs),
        world_virtual_path: "Worlds/DoesNotExist.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });
    assert!(wait_for_result(&missing).is_err());
    assert_eq!(missing.progress().phase, PreloadPhase::Failed);

    // Dropping a ScenePreloadHandle sets cancel_flag automatically.
    let drop_flag = Arc::new(AtomicBool::new(false));
    let (_tx, rx) = std::sync::mpsc::channel::<Result<DecodedScenePayload, String>>();
    let disconnected = ScenePreloadHandle::new(
        Arc::new(super::types::AtomicPreloadProgress::new()),
        rx,
        Arc::clone(&drop_flag),
    );
    drop(_tx);
    assert!(
        disconnected.try_take_result().is_some_and(|r| r.is_err()),
        "disconnected worker channel must report Err instead of hanging"
    );
    drop(disconnected);
    assert!(drop_flag.load(std::sync::atomic::Ordering::Acquire));

    // Malformed already_loaded keys must never spoof reuse deduplication.
    let raw_loaded: HashSet<String> = ["../evil.png".to_string(), "./assets/ok.png".to_string()]
        .into_iter()
        .collect();
    let normalized = super::worker::normalize_loaded_keys(&raw_loaded);
    assert!(!normalized.contains("../evil.png"));
    assert!(normalized.contains("assets/ok.png"));

    // Missing archive returns Err cleanly with Failed phase.
    let missing = spawn_vfs_scene_preload(VfsScenePreloadRequest {
        vfs: Arc::clone(&vfs),
        world_virtual_path: "Worlds/DoesNotExist.aeworld".to_string(),
        known_component_hashes: None,
        already_loaded_models: HashSet::new(),
        already_loaded_textures: HashSet::new(),
        already_loaded_shaders: HashSet::new(),
        cancel_flag: Arc::new(AtomicBool::new(false)),
    });
    assert!(wait_for_result(&missing).is_err());
    assert_eq!(missing.progress().phase, PreloadPhase::Failed);

    // Dropping a ScenePreloadHandle sets cancel_flag automatically.
    let drop_flag = Arc::new(AtomicBool::new(false));
    let (_tx, rx) = std::sync::mpsc::channel::<Result<DecodedScenePayload, String>>();
    let disconnected = ScenePreloadHandle::new(
        Arc::new(super::types::AtomicPreloadProgress::new()),
        rx,
        Arc::clone(&drop_flag),
    );
    drop(_tx);
    assert!(
        disconnected
            .try_take_result()
            .is_some_and(|r| r.is_err()),
        "disconnected worker channel must report Err instead of hanging"
    );
    drop(disconnected);
    assert!(drop_flag.load(std::sync::atomic::Ordering::Acquire));

    // Malformed already_loaded keys must never spoof reuse deduplication.
    let raw_loaded: HashSet<String> = ["../evil.png".to_string(), "./assets/ok.png".to_string()]
        .into_iter()
        .collect();
    let normalized = super::worker::normalize_loaded_keys(&raw_loaded);
    assert!(!normalized.contains("../evil.png"));
    assert!(normalized.contains("assets/ok.png"));
}

#[test]
fn test_vfs_decode_cancellable_stops_before_reading_cells() {
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/Any.aeworld",
        AssetKind::Unknown,
        PakCodec::Raw,
        b"ignored".to_vec(),
    );
    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let flag = AtomicBool::new(true);
    let err = crate::vfs_world::decode_world_document_from_vfs_cancellable(
        &vfs,
        "Worlds/Any.aeworld",
        None,
        Some(&flag),
    )
    .expect_err("cancelled decode must return Err");
    assert!(err.to_string().contains("Cancelled"));
}
