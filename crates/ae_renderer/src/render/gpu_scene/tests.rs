// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic unit tests for [`super::GpuSceneSlotAllocator`] and [`super::GpuSceneTracker`].

use super::*;
use crate::asset::AssetManager;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Color, Emissive, Hidden, PbrMaterial, Position, Scale, Shape, TransformDirty, VisualDirty,
};
use ae_transform::SpatialGrid;
use std::collections::HashSet;

#[test]
fn test_slot_allocator_keeps_existing_slots_stable_on_free_reuses_lifo_and_guards_dangling() {
    let mut alloc = GpuSceneSlotAllocator::default();

    // Negative boundaries: dangling sentinel and freeing nonexistent slot/entity fail safely.
    assert_eq!(alloc.allocate_or_get(Entity::DANGLING), None);
    assert_eq!(alloc.slot_of(Entity::DANGLING), None);
    assert_eq!(alloc.free_entity(Entity::DANGLING), None);
    assert_eq!(alloc.free_slot(GpuInstanceSlot(99)), None);

    let ents: Vec<Entity> = (1..=5_u64)
        .map(|i| Entity::from_bits((1_u64 << 32) | i).expect("valid entity"))
        .collect();
    let slots: Vec<GpuInstanceSlot> = ents
        .iter()
        .map(|&e| {
            let (slot, is_new) = alloc.allocate_or_get(e).expect("valid slot");
            assert!(is_new);
            slot
        })
        .collect();
    assert_eq!(
        slots,
        vec![
            GpuInstanceSlot(0),
            GpuInstanceSlot(1),
            GpuInstanceSlot(2),
            GpuInstanceSlot(3),
            GpuInstanceSlot(4),
        ]
    );
    assert_eq!(alloc.high_water_mark(), 5);

    // Free slots 1 and 3: remaining entities 0, 2, 4 MUST keep exact original slots (no swap-remove).
    assert_eq!(alloc.free_entity(ents[1]), Some(GpuInstanceSlot(1)));
    assert_eq!(alloc.free_entity(ents[3]), Some(GpuInstanceSlot(3)));
    assert_eq!(alloc.live_count(), 3);
    assert_eq!(alloc.free_count(), 2);
    assert_eq!(alloc.slot_of(ents[0]), Some(GpuInstanceSlot(0)));
    assert_eq!(alloc.slot_of(ents[2]), Some(GpuInstanceSlot(2)));
    assert_eq!(alloc.slot_of(ents[4]), Some(GpuInstanceSlot(4)));
    assert_eq!(alloc.slot_of(ents[1]), None);

    // Reallocate two fresh entities -> LIFO reuse of slots 3 then 1, high_water_mark stays 5.
    let e6 = Entity::from_bits((1_u64 << 32) | 6).expect("valid entity");
    let e7 = Entity::from_bits((1_u64 << 32) | 7).expect("valid entity");
    assert_eq!(alloc.allocate_or_get(e6), Some((GpuInstanceSlot(3), true)));
    assert_eq!(alloc.allocate_or_get(e7), Some((GpuInstanceSlot(1), true)));
    assert_eq!(alloc.high_water_mark(), 5);
    assert_eq!(alloc.live_count(), 5);
    assert_eq!(alloc.free_count(), 0);

    // Generational safety: entity with same low index 5 but generation 2 reclaims stale gen-1 slot 4.
    let e5_gen2 = Entity::from_bits((2_u64 << 32) | 5).expect("valid gen2 entity");
    assert_eq!(alloc.slot_of(e5_gen2), None);
    let (reclaimed_slot, is_new) = alloc.allocate_or_get(e5_gen2).expect("reclaimed slot");
    assert!(is_new);
    assert_eq!(reclaimed_slot, GpuInstanceSlot(4));
    assert_eq!(alloc.owner_of(GpuInstanceSlot(4)), Some(e5_gen2));
}

#[test]
fn test_gpu_scene_tracker_processes_only_dirty_spawn_and_despawn_deltas() {
    let mut world = World::new();
    let assets = AssetManager::new();
    let mut selected = HashSet::new();
    let grid = SpatialGrid::new(64.0);

    let mut ents = Vec::with_capacity(1500);
    for i in 0..1500_u32 {
        let ent = world.spawn((
            Position::new(i as f32, 0.0, 0.0),
            Shape::Cube,
            Color::white(),
        ));
        ents.push(ent);
    }
    // Negative / boundary entities: NaN position + non-renderable entity must not occupy live slots.
    let nan_ent = world.spawn((Position::new(f32::NAN, 0.0, 0.0), Shape::Cube));
    let _no_shape_ent = world.spawn((Position::new(1.0, 2.0, 3.0),));

    let mut tracker = GpuSceneTracker::default();
    let mut delta = GpuSceneDeltaBatch::default();

    // Frame 1: initial structural sync allocates 1,500 slots cleanly.
    let s1 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(s1.structural_scan);
    assert_eq!(s1.live_slots, 1500);
    assert_eq!(s1.dirty_updates, 1500);
    assert_eq!(s1.freed_slots, 0);
    assert_eq!(tracker.allocator.slot_of(nan_ent), None);

    let slot_static = tracker.allocator.slot_of(ents[100]).expect("slot exists");
    let slot_moved = tracker.allocator.slot_of(ents[10]).expect("slot exists");
    let slot_visual = tracker.allocator.slot_of(ents[20]).expect("slot exists");
    let slot_hidden = tracker.allocator.slot_of(ents[30]).expect("slot exists");
    let slot_despawn = tracker.allocator.slot_of(ents[40]).expect("slot exists");

    // Frame 2: clean static frame -> 0 structural scan, 0 updates, 0 freed.
    let s2 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(!s2.structural_scan);
    assert!(delta.is_empty());

    // Frame 3: transform dirty (ents[10] with negative scale mirror) + visual dirty (ents[20]).
    // Avoid structural bump first by modifying in place when markers already exist: first test pure
    // TransformDirty / VisualDirty batch after structural bump settled.
    if let Ok(pos) = world.get_mut::<Position>(ents[10]) {
        pos.y = 42.0;
    }
    let _ = world.insert_one(ents[10], Scale::new(-1.0, 2.0, 1.0));
    let _ = world.insert_one(ents[10], TransformDirty);
    if let Ok(col) = world.get_mut::<Color>(ents[20]) {
        *col = Color::red();
    }
    let _ = world.insert_one(ents[20], VisualDirty);
    let _ = world.insert_one(ents[20], Emissive::new([0.0, 1.0, 0.5], 2.0));

    let s3 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert_eq!(s3.dirty_updates, 2);
    assert_eq!(s3.freed_slots, 0);
    let idx_moved = delta
        .slots
        .iter()
        .position(|&s| s == slot_moved)
        .expect("moved entity updated");
    assert_eq!(delta.instances[idx_moved].model_matrix[3][1], 42.0);
    assert_ne!(delta.metas[idx_moved].flags & GPU_FLAG_MIRRORED, 0);
    let idx_visual = delta
        .slots
        .iter()
        .position(|&s| s == slot_visual)
        .expect("visual entity updated");
    assert_eq!(delta.instances[idx_visual].emissive, [0.0, 2.0, 1.0, 1.0]);

    // Frame 3b: non-structural fast-path when TransformDirty/VisualDirty stay attached while
    // transforms/colors update in-place via get_mut (world.structural_revision unchanged).
    if let Ok(pos) = world.get_mut::<Position>(ents[10]) {
        pos.y = 99.0;
    }
    if let Ok(col) = world.get_mut::<Color>(ents[20]) {
        *col = Color::soft_blue();
    }
    let s3b = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(!s3b.structural_scan);
    assert_eq!(s3b.dirty_updates, 2);
    assert_eq!(s3b.freed_slots, 0);

    // Clear dirty markers, then test non-structural selection delta and extra_dirty_entities!
    let _ = world.remove_one::<TransformDirty>(ents[10]);
    tracker.clear_visual_dirty(&mut world);

    // Frame 4: toggle selection on ents[100] only (0 structural changes, 1 selection delta).
    selected.insert(ents[100]);
    let s4 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: Some(ents[100]),
            spatial_grid: &grid,
            extra_dirty_entities: &[ents[10]],
        },
        &mut delta,
    );
    assert!(!s4.structural_scan);
    assert_eq!(s4.dirty_updates, 2);
    assert!(delta.slots.contains(&slot_static));
    assert!(delta.slots.contains(&slot_moved));
    let idx_selected = delta
        .slots
        .iter()
        .position(|&s| s == slot_static)
        .expect("selected slot updated");
    assert_ne!(delta.metas[idx_selected].flags & GPU_FLAG_SELECTED, 0);

    // Frame 5: hide ents[30], despawn ents[40], and spawn a fresh sphere -> frees 2 slots and reuses
    // one without shifting slot_static!
    let _ = world.insert_one(ents[30], Hidden);
    let _ = world.despawn(ents[40]);
    let spawned = world.spawn((
        Position::new(5.0, 6.0, 7.0),
        Shape::Sphere,
        PbrMaterial::default(),
    ));
    let s5 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: Some(ents[100]),
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert_eq!(s5.freed_slots, 2);
    assert!(delta.freed_slots.contains(&slot_hidden));
    assert!(delta.freed_slots.contains(&slot_despawn));
    let spawned_slot = tracker.allocator.slot_of(spawned).expect("spawned slot");
    assert!(spawned_slot == slot_hidden || spawned_slot == slot_despawn);
    assert_eq!(tracker.allocator.slot_of(ents[100]), Some(slot_static));
    assert_eq!(s5.live_slots, 1499);
    assert_eq!(s5.high_water_mark, 1500);
}

#[test]
fn test_coalesce_contiguous_ranges_merges_runs_rejects_sparse_scatter_and_clamps_oob() {
    let mut ranges = Vec::new();

    // 1. Contiguous block [0..1000) coalesces into exactly 1 direct range.
    let contiguous: Vec<GpuInstanceSlot> = (0..1000).map(GpuInstanceSlot).collect();
    assert!(coalesce_contiguous_ranges(&contiguous, 1024, &mut ranges));
    assert_eq!(
        ranges,
        vec![ContiguousSlotRange {
            delta_start: 0,
            count: 1000,
            dst_start_slot: 0,
        }]
    );

    // 2. Disjoint bounded runs (3 runs <= 8) coalesce cleanly while OOB slots are ignored safely.
    let disjoint = [
        GpuInstanceSlot(2),
        GpuInstanceSlot(3),
        GpuInstanceSlot(10),
        GpuInstanceSlot(9999),
        GpuInstanceSlot(20),
        GpuInstanceSlot(21),
    ];
    assert!(coalesce_contiguous_ranges(&disjoint, 128, &mut ranges));
    assert_eq!(
        ranges,
        vec![
            ContiguousSlotRange {
                delta_start: 0,
                count: 2,
                dst_start_slot: 2,
            },
            ContiguousSlotRange {
                delta_start: 2,
                count: 1,
                dst_start_slot: 10,
            },
            ContiguousSlotRange {
                delta_start: 4,
                count: 2,
                dst_start_slot: 20,
            },
        ]
    );

    // 3. Sparse scattered batch (> 8 disjoint runs) must switch to compute scatter (`false`).
    let sparse: Vec<GpuInstanceSlot> = (0..12).map(|i| GpuInstanceSlot(i * 10)).collect();
    assert!(!coalesce_contiguous_ranges(&sparse, 512, &mut ranges));
    assert!(ranges.is_empty());

    // 4. Negative boundary: empty or 100% OOB slots produce 0 ranges safely.
    assert!(coalesce_contiguous_ranges(
        &[GpuInstanceSlot(500)],
        256,
        &mut ranges
    ));
    assert!(ranges.is_empty());
}

#[test]
fn test_gpu_scene_delta_batch_merge_preserves_writes_across_skipped_renders() {
    let mut batch_a = GpuSceneDeltaBatch::default();
    let inst_first = ae_pbr::Instance {
        color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let meta_active = GpuInstanceMeta {
        flags: GPU_FLAG_ACTIVE | GPU_FLAG_VISIBLE,
        ..Default::default()
    };
    batch_a.push_update(GpuInstanceSlot(4), inst_first, meta_active);
    batch_a.push_freed(GpuInstanceSlot(9));

    let mut batch_b = GpuSceneDeltaBatch::default();
    let inst_second = ae_pbr::Instance {
        color: [0.0, 1.0, 0.0, 1.0],
        ..Default::default()
    };
    // Overwrites slot 4 and re-activates slot 9 in a later skipped frame.
    batch_b.push_update(GpuInstanceSlot(4), inst_second, meta_active);
    batch_b.push_update(GpuInstanceSlot(9), inst_second, meta_active);
    batch_b.push_update(GpuInstanceSlot(12), inst_second, meta_active);

    batch_a.merge_from(&batch_b);
    assert_eq!(
        batch_a.slots,
        vec![GpuInstanceSlot(4), GpuInstanceSlot(9), GpuInstanceSlot(12)]
    );
    assert_eq!(batch_a.instances[0].color, [0.0, 1.0, 0.0, 1.0]);
    assert!(batch_a.freed_slots.is_empty());
}

#[test]
fn test_gpu_scene_tracker_preserves_incremental_fast_path_across_marker_cleanup() {
    let mut world = World::new();
    let entity = world.spawn((
        Position::new(1.0, 2.0, 3.0),
        Shape::Cube,
        Color::white(),
        PbrMaterial::default(),
    ));
    let assets = AssetManager::new();
    let selected = HashSet::new();
    let grid = SpatialGrid::new(4.0);
    let mut tracker = GpuSceneTracker::default();
    let mut delta = GpuSceneDeltaBatch::default();

    // Frame 1: initial registration allocates slot 0.
    let s1 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(s1.structural_scan);
    let slot = tracker.allocator.slot_of(entity).expect("slot exists");

    // Frame 2: attach TransformDirty + VisualDirty, sync, then strip markers & acknowledge cleanup.
    if let Ok(pos) = world.get_mut::<Position>(entity) {
        pos.x = 7.5;
    }
    if let Ok(col) = world.get_mut::<Color>(entity) {
        *col = Color::new(1.0, 0.0, 0.0, 1.0);
    }
    let _ = world.insert_one(entity, TransformDirty);
    let _ = world.insert_one(entity, VisualDirty);
    let s2 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert_eq!(s2.dirty_updates, 1);
    assert_eq!(delta.slots, vec![slot]);
    assert_eq!(delta.instances[0].model_matrix[3][0], 7.5);
    assert_eq!(delta.instances[0].color, [1.0, 0.0, 0.0, 1.0]);

    let _ = world.remove_one::<TransformDirty>(entity);
    tracker.clear_visual_dirty(&mut world);
    tracker.acknowledge_marker_cleanup(world.structural_revision());

    // Frame 3: clean idle frame must NOT trigger a full O(N) structural scan after marker cleanup.
    let s3 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(!s3.structural_scan);
    assert_eq!(s3.dirty_updates, 0);
    assert!(delta.is_empty());

    // Negative/boundary case: acknowledging a stale revision keeps structural_scan protection active.
    tracker.acknowledge_marker_cleanup(0);
    let _ = world.insert_one(entity, VisualDirty);
    let _ = world.remove_one::<VisualDirty>(entity);
    let s4 = tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );
    assert!(s4.structural_scan);
}
