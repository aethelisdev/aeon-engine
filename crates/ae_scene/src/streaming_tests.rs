// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for runtime cell streaming hysteresis, cross-cell link resolution, and asymmetric saves.

use super::*;
use ae_world::{
    AssetKind, ComponentRecord, PakBuilder, PakCodec, PakMemoryVfsProvider, SaveSlotMetadata,
};

fn make_pos_record(
    guid: EntityGuid,
    x: f32,
    y: f32,
    z: f32,
    parent: Option<EntityGuid>,
) -> EntityRecord {
    let mut rec = EntityRecord::new(guid, parent);
    rec.components.push(
        ComponentRecord::from_value("Position", 1, &Position::new(x, y, z))
            .expect("encode position"),
    );
    rec
}

#[test]
fn test_runtime_streaming_hysteresis_boundary_crossing_and_asymmetric_save() {
    let mut ids = GuidGenerator::from_seed(808);
    let world_guid = ids.next_entity_guid();
    let door_guid = ids.next_entity_guid();
    let switch_guid = ids.next_entity_guid();
    let walker_guid = ids.next_entity_guid();

    let cell_0 = SpatialCellCoord::new(0, 0, 0);
    let cell_1 = SpatialCellCoord::new(1, 0, 0);
    let cell_2 = SpatialCellCoord::new(3, 0, 0);

    let chunk_0 = PartitionCell {
        coord: cell_0,
        revision: 1,
        entities: vec![
            make_pos_record(walker_guid, 10.0, 0.0, 0.0, None),
            make_pos_record(switch_guid, 20.0, 0.0, 0.0, None),
        ],
    };
    let chunk_1 = PartitionCell {
        coord: cell_1,
        revision: 1,
        entities: vec![make_pos_record(
            door_guid,
            135.0,
            0.0,
            0.0,
            Some(switch_guid),
        )],
    };
    let chunk_2 = PartitionCell::new(cell_2);

    let mut pak_builder = PakBuilder::new();
    for chunk in [&chunk_0, &chunk_1, &chunk_2] {
        pak_builder.add_asset(
            &chunk.coord.relative_chunk_path(),
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            chunk.encode_chunk().expect("encode chunk"),
        );
    }
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(pak_builder.build_to_vec().expect("pak"))
            .expect("mount vfs"),
    );

    let available: HashSet<_> = [cell_0, cell_1, cell_2].into_iter().collect();
    let mut mgr = RuntimeStreamingManager::new(vfs, 128.0, 0, 1, available);

    let mut save = WorldDeltaSnapshot::new(SaveSlotMetadata {
        slot_index: 1,
        world_guid,
        timestamp_unix: 1_700_000_000,
        play_time_secs: 60,
        label: "Border Test".to_string(),
    });
    save.relocate_entity(
        cell_0,
        cell_2,
        make_pos_record(walker_guid, 390.0, 0.0, 0.0, None),
    );
    mgr.set_save_delta(Some(save));

    let mut world = World::new();
    let mut assets = AssetManager::new();

    let step_2 = mgr.step(
        &mut world,
        &mut assets,
        [390.0, 0.0, 0.0],
        8,
        |_, _, _, _| {},
    );
    assert_eq!(step_2.loaded_cells, vec![cell_2]);
    let walker_ent = mgr
        .resolve_entity(walker_guid)
        .expect("walker present in cell_2");

    let step_1 = mgr.step(
        &mut world,
        &mut assets,
        [135.0, 0.0, 0.0],
        8,
        |_, _, _, _| {},
    );
    assert_eq!(step_1.loaded_cells, vec![cell_1]);
    assert_eq!(step_1.unloaded_cells, vec![cell_2]);
    assert!(!world.contains(walker_ent));
    let door_ent = mgr
        .resolve_entity(door_guid)
        .expect("door present in cell_1");

    let link = PendingGuidLink {
        owner_cell: cell_1,
        source_entity: door_guid,
        component_type_hash: component_type_hash("Door"),
        field_hash: component_type_hash("switch"),
        target_guid: switch_guid,
    };
    assert!(mgr.register_cross_cell_link(link).is_none());

    let step_0 = mgr.step(
        &mut world,
        &mut assets,
        [15.0, 0.0, 0.0],
        8,
        |_, _, _, _| {},
    );
    assert_eq!(step_0.loaded_cells, vec![cell_0]);
    assert!(step_0.unloaded_cells.is_empty());
    assert_eq!(step_0.resolved_links.len(), 1);
    assert_eq!(step_0.resolved_links[0].link, link);
    assert_eq!(step_0.resolved_links[0].resolved_cell, cell_0);
    let switch_ent = mgr.resolve_entity(switch_guid).expect("switch present");
    assert_eq!(
        world
            .get_copied::<Parent>(door_ent)
            .expect("parent resolved")
            .0,
        switch_ent
    );

    if let Ok(pos) = world.get_mut::<Position>(door_ent) {
        pos.x = 12.0;
    }
    let step_unload = mgr.step(
        &mut world,
        &mut assets,
        [-15.0, 0.0, 0.0],
        8,
        |_, _, _, _| {},
    );
    assert_eq!(step_unload.unloaded_cells, vec![cell_1]);
    assert!(world.contains(door_ent));
    assert!(mgr.guid_resolver.is_entity_loaded(door_guid));
    assert_eq!(mgr.guid_resolver.entity_cell(door_guid), Some(cell_0));
}

#[test]
fn test_streaming_scene_scope_ignores_persistent_and_other_scene_entities() {
    let scene_a = ae_plugin_api::SceneHandle(2);
    let scene_b = ae_plugin_api::SceneHandle(3);
    let cell_0 = SpatialCellCoord::new(0, 0, 0);
    let cell_far = SpatialCellCoord::new(5, 0, 0);

    let g_a = EntityGuid::from_raw(7001);
    let g_b = EntityGuid::from_raw(7002);
    let g_persist = EntityGuid::from_raw(7003);
    let g_dup_persist = EntityGuid::from_raw(7003);

    let mut dup_rec = make_pos_record(g_dup_persist, 10.0, 0.0, 0.0, None);
    dup_rec.components.push(
        ComponentRecord::from_value(
            "PersistAcrossScenes",
            1,
            &ae_plugin_api::PersistAcrossScenes::unique(),
        )
        .expect("encode persist"),
    );
    let chunk_0 = PartitionCell {
        coord: cell_0,
        revision: 1,
        entities: vec![dup_rec],
    };
    let chunk_far = PartitionCell::new(cell_far);

    let mut pak_builder = PakBuilder::new();
    for chunk in [&chunk_0, &chunk_far] {
        pak_builder.add_asset(
            &chunk.coord.relative_chunk_path(),
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            chunk.encode_chunk().expect("encode chunk"),
        );
    }
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(pak_builder.build_to_vec().expect("pak"))
            .expect("mount vfs"),
    );
    let available: HashSet<_> = [cell_0, cell_far].into_iter().collect();
    let mut mgr = RuntimeStreamingManager::new(vfs, 128.0, 0, 1, available);
    mgr.set_scene_handle(scene_a);

    let mut world = World::new();
    let mut assets = AssetManager::new();
    let e_a = world.spawn((
        g_a,
        Position::new(5.0, 0.0, 0.0),
        ae_plugin_api::SceneMembership::new(scene_a),
    ));
    let e_b = world.spawn((
        g_b,
        Position::new(6.0, 0.0, 0.0),
        ae_plugin_api::SceneMembership::new(scene_b),
    ));
    let e_persist = world.spawn((
        g_persist,
        Position::new(7.0, 0.0, 0.0),
        ae_plugin_api::PersistAcrossScenes::unique(),
        ae_plugin_api::SceneMembership::new(ae_plugin_api::SceneHandle::PERSISTENT),
    ));

    let initial: HashSet<_> = [cell_0].into_iter().collect();
    mgr.seed_loaded_world(initial, &world);
    assert_eq!(mgr.resolve_entity(g_a), Some(e_a));
    assert_eq!(mgr.resolve_entity(g_b), None);
    assert_eq!(mgr.resolve_entity(g_persist), None);

    // Stepping away unloads cell_0: only scene_a entity is despawned; scene_b and persistent live.
    let step_far = mgr.step(
        &mut world,
        &mut assets,
        [640.0, 0.0, 0.0],
        8,
        |_, _, _, _| {},
    );
    assert_eq!(step_far.unloaded_cells, vec![cell_0]);
    assert!(!world.contains(e_a));
    assert!(world.contains(e_b));
    assert!(world.contains(e_persist));

    // Stepping back loads cell_0: duplicate UniqueBySourceGuid record for g_persist is skipped.
    let _ = mgr.step(&mut world, &mut assets, [5.0, 0.0, 0.0], 8, |_, _, _, _| {});
    let persist_count = world
        .query::<&ae_plugin_api::PersistAcrossScenes>()
        .iter()
        .count();
    assert_eq!(persist_count, 1);
}

#[test]
fn test_release_entity_assets_releases_lod_group_handles_safely() {
    let mut world = World::new();
    let mut pool = ae_renderer::asset::AssetStorage::<()>::new();
    let l0 = pool.insert(());
    let l1 = pool.insert(());
    let l2 = pool.insert(());
    let mut assets = AssetManager::new();
    let ent = world.spawn((LodGroup {
        lod_0: l0,
        lod_1: Some(l1),
        lod_2: Some(l2),
        ..Default::default()
    },));
    release_entity_assets(&world, &mut assets, ent);
    assert_eq!(assets.model_ref_count(l0), 0);
    assert_eq!(assets.model_ref_count(l1), 0);
    assert_eq!(assets.model_ref_count(l2), 0);
}

#[test]
fn test_visit_entity_asset_handles_deduplicates_sprite_id_and_covers_standalone_sr() {
    let mut world = World::new();
    let mut pool = ae_renderer::asset::AssetStorage::<()>::new();
    let tex_shared = pool.insert(());
    let tex_only_sr = pool.insert(());
    let shader = pool.insert(());
    let mut line = ae_plugin_api::LineRenderer {
        texture: Some(tex_shared),
        custom_shader: Some(shader),
        ..Default::default()
    };
    line.uv1.texture = Some(tex_only_sr);

    // Entity with BOTH SpriteId and SpriteRenderer sharing the same texture must visit it once
    // for the sprite slot (not twice).
    let both = world.spawn((
        SpriteId(tex_shared),
        ae_plugin_api::SpriteRenderer {
            texture: Some(tex_shared),
            ..Default::default()
        },
        line,
    ));
    let mut seen = Vec::new();
    super::visit_entity_asset_handles(&world, both, |slot, h| seen.push((slot, h)));
    assert_eq!(
        seen,
        vec![
            (super::EntityAssetSlot::Texture, tex_shared), // SpriteId (SpriteRenderer skipped)
            (super::EntityAssetSlot::Texture, tex_shared), // LineRenderer.texture
            (super::EntityAssetSlot::Texture, tex_only_sr), // LineRenderer.uv1.texture
            (super::EntityAssetSlot::Shader, shader),      // LineRenderer.custom_shader
        ]
    );

    // Entity with ONLY SpriteRenderer (no SpriteId) must still yield its texture handle.
    let sr_only = world.spawn((ae_plugin_api::SpriteRenderer {
        texture: Some(tex_only_sr),
        ..Default::default()
    },));
    let mut seen_sr = Vec::new();
    super::visit_entity_asset_handles(&world, sr_only, |slot, h| seen_sr.push((slot, h)));
    assert_eq!(
        seen_sr,
        vec![(super::EntityAssetSlot::Texture, tex_only_sr)]
    );

    // PbrMaterial texture slots must also be visited so streaming pin/release stays balanced.
    let pbr_albedo = pool.insert(());
    let pbr_normal = pool.insert(());
    let pbr_ent = world.spawn((ae_plugin_api::PbrMaterial {
        albedo_texture: Some(pbr_albedo),
        normal_texture: Some(pbr_normal),
        ..Default::default()
    },));
    let mut seen_pbr = Vec::new();
    super::visit_entity_asset_handles(&world, pbr_ent, |slot, h| seen_pbr.push((slot, h)));
    assert_eq!(
        seen_pbr,
        vec![
            (super::EntityAssetSlot::Texture, pbr_albedo),
            (super::EntityAssetSlot::Texture, pbr_normal),
        ]
    );
}

#[test]
fn test_streaming_persistent_plan_skips_duplicate_subtree_and_inherits_persistent() {
    let registry = crate::scene_component_registry();
    let persist_hash = ae_world::component_type_hash("PersistAcrossScenes");
    let dup_root_guid = EntityGuid::from_raw(100);
    let dup_child_guid = EntityGuid::from_raw(101);
    let new_root_guid = EntityGuid::from_raw(200);
    let new_child_guid = EntityGuid::from_raw(201);

    let mut dup_root = ae_world::EntityRecord::new(dup_root_guid, None);
    dup_root.components.push(
        ae_world::ComponentRecord::from_value(
            "PersistAcrossScenes",
            1,
            &ae_plugin_api::PersistAcrossScenes::unique(),
        )
        .expect("encode dup root"),
    );
    // Deliberately put child BEFORE parent to verify order-independent fixed-point propagation.
    let dup_child = ae_world::EntityRecord::new(dup_child_guid, Some(dup_root_guid));

    let mut new_root = ae_world::EntityRecord::new(new_root_guid, None);
    new_root.components.push(
        ae_world::ComponentRecord::from_value(
            "PersistAcrossScenes",
            1,
            &ae_plugin_api::PersistAcrossScenes::unique(),
        )
        .expect("encode new root"),
    );
    let new_child = ae_world::EntityRecord::new(new_child_guid, Some(new_root_guid));

    let existing_sources: std::collections::HashSet<EntityGuid> =
        [dup_root_guid].into_iter().collect();
    let existing_guids: std::collections::HashSet<EntityGuid> = std::collections::HashSet::new();
    let (skipped, inherits_persistent) =
        crate::scene_scope::spawn::compute_streaming_persistent_plan(
            &[dup_child, dup_root, new_child, new_root],
            registry,
            persist_hash,
            &existing_sources,
            &existing_guids,
        );
    assert_eq!(skipped, vec![true, true, false, false]);
    assert_eq!(inherits_persistent, vec![false, false, true, true]);
}
