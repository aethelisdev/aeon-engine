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
