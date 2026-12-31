// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests verifying `ae_export::collect_project_dependencies` and multi-world
//! `.aepak` packing, including traversal rejection and missing `entry_scene` fallback rules.

use ae_export::{
    CookCompressionProfile, ExportProjectManifest, collect_project_dependencies,
    cook_and_pack_project,
};
use ae_world::{
    AssetKind, AssetMeta, ComponentRecord, EntityRecord, GuidGenerator, PakFileVfsProvider,
    ProjectWorkspaceLayout, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding, TargetTextureProfile,
    VfsProvider, WorldDocument,
};
use std::path::PathBuf;

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("{prefix}_{nanos}"))
}

#[test]
fn test_collect_project_dependencies_discovers_partitioned_chunks_and_aemeta_guids() {
    let root = unique_temp_dir("ae_export_dep");
    let layout = ProjectWorkspaceLayout::new(&root);
    layout.ensure_directories().expect("create project dirs");

    let proj_json = serde_json::json!({
        "name": "DepTest",
        "entry_scene": ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL,
        "is_2d": false
    });
    std::fs::write(
        root.join("aeon_project.json"),
        serde_json::to_vec_pretty(&proj_json).expect("serialize project json"),
    )
    .expect("write aeon_project.json");

    let tex_path = layout.content_dir().join("textures/crate.png");
    std::fs::create_dir_all(tex_path.parent().expect("tex parent")).expect("mkdir tex");
    std::fs::write(&tex_path, b"dummy_png_bytes").expect("write dummy png");
    let meta = AssetMeta::ensure_for_asset_file(
        &tex_path,
        AssetKind::Texture,
        "Content/textures/crate.png",
    )
    .expect("write .aemeta");

    let mut ids = GuidGenerator::from_seed(42);
    let mut doc = WorldDocument::new(ids.next_entity_guid(), false, 128.0);
    let mut ent = EntityRecord::new(ids.next_entity_guid(), None);
    ent.components.push(
        ComponentRecord::from_value(
            SCENE_ASSET_BINDING_TYPE,
            1,
            &SceneAssetBinding {
                model_path: None,
                sprite_path: Some("Content/textures/crate.png".to_string()),
                line_texture_path: None,
                line_uv1_texture_path: None,
                line_shader_path: None,
                lod_group: None,
            },
        )
        .expect("binding record"),
    );
    doc.insert_entity_at([10.0, 0.0, 10.0], ent);
    doc.register_asset_ref(meta.guid, AssetKind::Texture, "Content/textures/crate.png")
        .expect("register asset ref");

    let world_dir = layout.worlds_dir().join("MainWorld");
    doc.save_partitioned_dir(&world_dir, None)
        .expect("save partitioned world");

    let graph = collect_project_dependencies(&root, &[]).expect("collect deps");
    assert_eq!(graph.worlds.len(), 1);
    assert!(graph.worlds[0].is_partitioned);
    assert_eq!(graph.worlds[0].chunk_files.len(), 1);
    assert_eq!(graph.assets.len(), 1);
    assert_eq!(graph.assets[0].guid, meta.guid);
    assert_eq!(graph.assets[0].kind, AssetKind::Texture);
    assert!(graph.warnings.is_empty());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_collect_project_dependencies_synthesizes_entry_scene_when_project_json_absent() {
    let root = unique_temp_dir("ae_export_loose");
    let scenes_dir = root.join("assets/scenes");
    std::fs::create_dir_all(&scenes_dir).expect("mkdir scenes");

    let mut ids = GuidGenerator::from_seed(55);
    let doc = WorldDocument::new(ids.next_entity_guid(), true, 128.0);
    let scene_path = scenes_dir.join("demo.aeworld");
    doc.save_to_file(&scene_path).expect("save loose scene");

    let graph = collect_project_dependencies(&root, &[PathBuf::from("assets/scenes/demo.aeworld")])
        .expect("collect loose scene deps");
    assert_eq!(graph.entry_world, "assets/scenes/demo.aeworld");
    let parsed: ExportProjectManifest =
        serde_json::from_slice(&graph.project_config_bytes).expect("valid synthesized json");
    assert_eq!(parsed.entry_scene, "assets/scenes/demo.aeworld");
    assert!(parsed.is_2d);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_multiworld_pak_includes_scenes_transition_and_blocks_traversal_and_bad_fallback() {
    let root = unique_temp_dir("ae_export_multiworld");
    let layout = ProjectWorkspaceLayout::new(&root);
    layout.ensure_directories().expect("create dirs");

    let mut ids = GuidGenerator::from_seed(99);
    let ep1_path = layout.worlds_dir().join("ep1.aeworld");
    let ep2_path = layout.worlds_dir().join("ep2.aeworld");
    let loading_path = layout.worlds_dir().join("loading.aeworld");
    WorldDocument::new(ids.next_entity_guid(), true, 128.0)
        .save_to_file(&ep1_path)
        .expect("save ep1");
    WorldDocument::new(ids.next_entity_guid(), false, 128.0)
        .save_to_file(&loading_path)
        .expect("save loading");
    WorldDocument::new(ids.next_entity_guid(), false, 128.0)
        .save_to_file(&ep2_path)
        .expect("save ep2");

    // 1. Missing entry_scene must fall back to `scenes[0]`, NOT `transition_scene`, and block `..`.
    let proj_json = serde_json::json!({
        "name": "MultiWorld",
        "entry_scene": "Worlds/gone.aeworld",
        "transition_scene": "Worlds/loading.aeworld",
        "is_2d": true,
        "scenes": [
            { "name": "Episode1", "path": "Worlds/ep1.aeworld", "build_index": 0 },
            { "name": "Episode2", "path": "Worlds/ep2.aeworld", "build_index": 1 },
            { "name": "Escape", "path": "../../secret.aeworld", "build_index": 2 },
            { "name": "Missing", "path": "Worlds/missing.aeworld", "build_index": 3 }
        ]
    });
    std::fs::write(
        root.join("aeon_project.json"),
        serde_json::to_vec_pretty(&proj_json).expect("json"),
    )
    .expect("write project json");

    let graph = collect_project_dependencies(&root, &[]).expect("collect multiworld deps");
    assert_eq!(graph.entry_world, "Worlds/ep1.aeworld");
    let world_paths: Vec<&str> = graph
        .worlds
        .iter()
        .map(|w| w.virtual_path.as_str())
        .collect();
    assert_eq!(
        world_paths,
        vec![
            "Worlds/ep1.aeworld",
            "Worlds/ep2.aeworld",
            "Worlds/loading.aeworld",
        ]
    );
    assert!(graph.warnings.iter().any(|w| w.contains("Escape")));
    assert!(graph.warnings.iter().any(|w| w.contains("Missing")));

    // 2. Pack all discovered worlds into a real `.aepak` archive and verify VFS visibility.
    let pak_out = root.join("game.aepak");
    let _report = cook_and_pack_project(
        &graph,
        &pak_out,
        TargetTextureProfile::Desktop,
        CookCompressionProfile::FastLz4,
        None,
        &mut |_, _| {},
    )
    .expect("cook and pack multiworld .aepak");
    let pak = PakFileVfsProvider::open(&pak_out).expect("open packed .aepak");
    assert!(pak.exists("Worlds/ep1.aeworld"));
    assert!(pak.exists("Worlds/ep2.aeworld"));
    assert!(pak.exists("Worlds/loading.aeworld"));
    assert!(pak.exists("aeon_project.json"));

    let _ = std::fs::remove_dir_all(&root);
}
