// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for pure ECS entity spawning helpers and asset handle collection.

use super::*;
use ae_renderer::asset::AssetStorage;

#[test]
fn test_collect_used_asset_handles_covers_models_sprites_and_lods() {
    let mut handle_pool = AssetStorage::<()>::new();
    let m_primary = handle_pool.insert(());
    let m_lod0 = handle_pool.insert(());
    let m_lod1 = handle_pool.insert(());
    let m_unused = handle_pool.insert(());
    let tex_live = handle_pool.insert(());

    let mut world = World::new();
    assert_eq!(
        garbage_collect_unused_assets(&world, &mut AssetManager::new()),
        (0, 0)
    );

    world.spawn((ModelId(m_primary), SpriteId(tex_live)));
    world.spawn((LodGroup {
        lod_0: m_lod0,
        lod_1: Some(m_lod1),
        lod_2: None,
        threshold_1: 15.0,
        threshold_2: 45.0,
    },));

    let (used_models, used_textures) = collect_used_asset_handles(&world);
    assert!(used_models.contains(&m_primary));
    assert!(used_models.contains(&m_lod0));
    assert!(used_models.contains(&m_lod1));
    assert!(!used_models.contains(&m_unused));
    assert!(used_textures.contains(&tex_live));
    assert_eq!(used_models.len(), 3);
    assert_eq!(used_textures.len(), 1);
}

#[test]
fn test_resolve_asset_display_name_handles_scene_folder_and_empty_path() {
    assert_eq!(
        resolve_asset_display_name(Path::new("assets/Mech/scene.gltf"), "Model"),
        "Mech"
    );
    assert_eq!(
        resolve_asset_display_name(Path::new("assets/Crate.glb"), "Model"),
        "Crate"
    );
    assert_eq!(
        resolve_asset_display_name(Path::new(""), "Fallback"),
        "Fallback"
    );
}

#[test]
fn test_spawn_sandbox_and_stress_test_zero_boundary() {
    let mut world = World::new();
    assert_eq!(spawn_stress_test_cubes(&mut world, 0), 0);
    assert_eq!(world.len(), 0);

    let player = spawn_phase1_sandbox(&mut world);
    assert!(world.contains(player));
    assert!(world.has::<PlayerTag>(player));
    assert!(world.len() >= 10);
}

#[test]
fn test_resolve_unique_entity_name_deduplicates_and_handles_empty_base() {
    let mut world = World::new();
    assert_eq!(resolve_unique_entity_name(&world, ""), "Asset");
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate");

    world.spawn((Name("Crate".to_string()),));
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate 1");

    world.spawn((Name("Crate 1".to_string()),));
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate 2");
}

#[test]
fn test_collect_used_asset_handles_preserves_pbr_material_slots() {
    let mut handle_pool = AssetStorage::<()>::new();
    let tex_albedo = handle_pool.insert(());
    let tex_normal = handle_pool.insert(());
    let tex_mr = handle_pool.insert(());
    let tex_ao = handle_pool.insert(());
    let tex_emissive = handle_pool.insert(());
    let tex_detail_albedo = handle_pool.insert(());
    let tex_detail_normal = handle_pool.insert(());

    let mut world = World::new();
    world.spawn((ae_plugin_api::PbrMaterial {
        albedo_texture: Some(tex_albedo),
        normal_texture: Some(tex_normal),
        metallic_roughness_texture: Some(tex_mr),
        ao_texture: Some(tex_ao),
        emissive_texture: Some(tex_emissive),
        detail_albedo_texture: Some(tex_detail_albedo),
        detail_normal_texture: Some(tex_detail_normal),
        ..Default::default()
    },));

    let (_used_models, used_textures) = collect_used_asset_handles(&world);
    for tex in [
        tex_albedo,
        tex_normal,
        tex_mr,
        tex_ao,
        tex_emissive,
        tex_detail_albedo,
        tex_detail_normal,
    ] {
        assert!(
            used_textures.contains(&tex),
            "Active PbrMaterial texture handle must be retained by GC"
        );
    }
    assert_eq!(used_textures.len(), 7);
}

#[test]
fn test_collect_used_asset_handles_retains_line_renderer_texture() {
    let mut handle_pool = AssetStorage::<()>::new();
    let tex_line = handle_pool.insert(());

    let mut world = World::new();
    world.spawn((ae_plugin_api::LineRenderer {
        texture: Some(tex_line),
        ..Default::default()
    },));

    let (_used_models, used_textures) = collect_used_asset_handles(&world);
    assert!(
        used_textures.contains(&tex_line),
        "Active LineRenderer texture handle must be retained by GC"
    );
    assert_eq!(used_textures.len(), 1);
}

#[test]
fn test_collect_used_shader_handles_retains_line_custom_shader() {
    let mut handle_pool = AssetStorage::<()>::new();
    let custom_sh = handle_pool.insert(());
    let unused_sh = handle_pool.insert(());
    let mut world = World::new();
    world.spawn((ae_plugin_api::LineRenderer {
        custom_shader: Some(custom_sh),
        ..Default::default()
    },));
    let used = collect_used_shader_handles(&world);
    assert!(used.contains(&custom_sh));
    assert!(!used.contains(&unused_sh));
    assert_eq!(used.len(), 1);
}

#[test]
fn test_asset_manager_shader_ref_count_and_sweep() {
    let mut handle_pool = AssetStorage::<()>::new();
    let live = handle_pool.insert(());
    let mut mgr = AssetManager::new();
    assert_eq!(mgr.shader_ref_count(live), 0);
    assert!(!mgr.release_shader(live));
    assert_eq!(
        mgr.sweep_unused_shaders(&std::collections::HashSet::new()),
        0
    );
    assert_eq!(garbage_collect_unused_shaders(&World::new(), &mut mgr), 0);
}

#[test]
fn test_release_entity_assets_releases_line_texture_and_shader_safely() {
    let mut world = World::new();
    let mut pool = AssetStorage::<()>::new();
    let tex = pool.insert(());
    let shader = pool.insert(());
    let mut mgr = AssetManager::new();
    let ent = world.spawn((ae_plugin_api::LineRenderer {
        texture: Some(tex),
        custom_shader: Some(shader),
        ..Default::default()
    },));
    // Must not panic or leave ref counts positive on missing/unretained handles.
    crate::streaming::release_entity_assets(&world, &mut mgr, ent);
    assert_eq!(mgr.texture_ref_count(tex), 0);
    assert_eq!(mgr.shader_ref_count(shader), 0);
}

#[test]
fn test_garbage_collect_prunes_stale_path_maps() {
    let mut pool = AssetStorage::<()>::new();
    let dead_model = pool.insert(());
    let dead_tex = pool.insert(());

    let mut manager = AssetManager::new();
    manager
        .model_path_map
        .insert(std::path::PathBuf::from("assets/dead.glb"), dead_model);
    manager
        .texture_path_map
        .insert(std::path::PathBuf::from("assets/dead.png"), dead_tex);

    let world = World::new();
    let _ = garbage_collect_unused_assets(&world, &mut manager);

    assert!(
        manager.model_path_map.is_empty(),
        "GC must remove stale model_path_map entries pointing to missing handles"
    );
    assert!(
        manager.texture_path_map.is_empty(),
        "GC must remove stale texture_path_map entries pointing to missing handles"
    );
}

#[test]
fn test_spawn_sprite_entity_attaches_sprite_id_and_sprite_renderer() {
    let mut textures = AssetStorage::<()>::new();
    let tex = textures.insert(());
    let mut world = World::new();
    let assets = AssetManager::new();

    let ent = spawn_sprite_entity(
        &mut world,
        &assets,
        SpriteSpawnDesc {
            texture_id: tex,
            name_override: Some("Citadel_Emblem".to_string()),
            position: [1.0, 2.0, 3.0],
        },
    );

    assert_eq!(world.get_copied::<SpriteId>(ent).ok(), Some(SpriteId(tex)));
    let sr = world
        .get_cloned::<ae_2d::components::SpriteRenderer>(ent)
        .expect("spawn_sprite_entity must attach SpriteRenderer for 2D/3D parity");
    assert_eq!(sr.texture, Some(tex));

    // Negative boundary: unbacked fallback handle still uses safe finite unit scale.
    let scale = world.get_copied::<Scale>(ent).expect("Scale attached");
    assert_eq!([scale.x, scale.y, scale.z], [1.0, 1.0, 1.0]);
}
