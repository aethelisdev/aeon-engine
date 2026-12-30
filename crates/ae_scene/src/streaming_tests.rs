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
