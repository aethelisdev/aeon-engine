// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for [`super::SpatialGrid`] partitioning, incremental updates, always-visible
//! caching, and `Hidden` exclusion invariants.

use super::*;
use ae_ecs::World;
use ae_plugin_api::{
    CharacterController, Hidden, Name, Parent, PlayerTag, Position, RigidBody, RigidBodyType,
    Rotation, Scale, TransformDirty,
};

#[test]
fn test_spatial_grid_sync_delta_move_and_non_finite_guards() {
    let grid = SpatialGrid::new(-10.0);
    assert_eq!(grid.cell_size, 1.0);
    assert_eq!(
        grid.world_to_grid([f32::NAN, f32::INFINITY, -2.5]),
        (0, 0, -3)
    );

    let mut world = World::new();
    let ent = world.spawn((Position::new(5.0, 0.0, 0.0), TransformDirty));
    let mut grid = SpatialGrid::new(10.0);
    grid.sync(&world);
    assert_eq!(grid.entity_to_cell.get(&ent), Some(&(0, 0, 0)));

    if let Ok(pos) = world.get_mut::<Position>(ent) {
        pos.x = 25.0;
    }
    grid.sync(&world);
    assert_eq!(grid.entity_to_cell.get(&ent), Some(&(2, 0, 0)));
}

#[test]
fn test_spatial_grid_incremental_spawn_and_despawn_avoids_full_rebuilds() {
    let mut world = World::new();
    let static_ent = world.spawn((Position::new(1.0, 0.0, 1.0),));
    let mut grid = SpatialGrid::new(10.0);

    grid.sync(&world);
    assert_eq!(grid.full_rebuild_count, 1);
    assert_eq!(grid.entity_to_cell.get(&static_ent), Some(&(0, 0, 0)));

    // Spawn ephemeral projectiles at runtime -> must insert incrementally, zero rebuilds.
    let proj_a = world.spawn((Position::new(35.0, 0.0, -12.0), TransformDirty));
    let proj_b = world.spawn((Position::new(-15.0, 0.0, 5.0), TransformDirty));
    grid.sync(&world);
    assert_eq!(grid.full_rebuild_count, 1);
    assert_eq!(grid.entity_to_cell.get(&proj_a), Some(&(3, 0, -2)));
    assert_eq!(grid.entity_to_cell.get(&proj_b), Some(&(-2, 0, 0)));
    assert_eq!(grid.cells.len(), 3);

    // Despawn proj_a and replace with proj_c in the same tick -> stale removed + new added.
    let _ = world.despawn(proj_a);
    let proj_c = world.spawn((Position::new(55.0, 0.0, 5.0), TransformDirty));
    grid.sync(&world);
    assert_eq!(grid.full_rebuild_count, 1);
    assert!(!grid.entity_to_cell.contains_key(&proj_a));
    assert!(grid.query_cell([35.0, 0.0, -12.0]).is_none());
    assert_eq!(grid.entity_to_cell.get(&proj_c), Some(&(5, 0, 0)));
}

#[test]
fn test_spatial_grid_sync_updates_reparented_child_when_parent_moves() {
    let mut world = World::new();
    let parent = world.spawn((
        Position::new(2.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        TransformDirty,
    ));
    let child = world.spawn((
        Parent(parent),
        Position::new(1.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
    ));

    crate::hierarchy::update_hierarchy_transforms(&mut world);
    let mut grid = SpatialGrid::new(10.0);
    grid.sync(&world);
    assert_eq!(grid.entity_to_cell.get(&child), Some(&(0, 0, 0)));

    // Move only the parent and mark parent dirty; child keeps no TransformDirty of its own.
    if let Ok(pos) = world.get_mut::<Position>(parent) {
        pos.x = 55.0;
    }
    let _ = world.insert_one(parent, TransformDirty);
    crate::hierarchy::update_hierarchy_transforms(&mut world);
    grid.sync(&world);

    assert_eq!(
        grid.entity_to_cell.get(&child),
        Some(&(5, 0, 0)),
        "Child cell must track parent movement via updated GlobalTransform"
    );
    assert_eq!(
        grid.world_to_grid([f32::NEG_INFINITY, f32::NAN, 12.0]),
        (0, 0, 1)
    );
}

#[test]
fn test_spatial_grid_edit_fast_path_skips_when_clean_and_updates_child_on_dirty() {
    let mut world = World::new();
    let parent = world.spawn((
        Position::new(2.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        TransformDirty,
    ));
    let child = world.spawn((
        Parent(parent),
        Position::new(1.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
    ));

    let mut scratch = crate::hierarchy::HierarchyTransformScratch::default();
    crate::hierarchy::update_hierarchy_transforms_with_scratch(&mut world, &mut scratch);
    let mut grid = SpatialGrid::new(10.0);
    grid.sync_with_physics_active(&world, false);
    crate::hierarchy::clear_non_physics_transform_dirty_with_scratch(&mut world, &mut scratch);
    assert_eq!(grid.entity_to_cell.get(&child), Some(&(0, 0, 0)));

    // Clean Edit frame skips query/move work cleanly even for parented hierarchies.
    grid.sync_with_physics_active(&world, false);
    assert_eq!(grid.entity_to_cell.get(&child), Some(&(0, 0, 0)));

    // Dirty parent in Edit mode still updates reparented child's cell.
    if let Ok(pos) = world.get_mut::<Position>(parent) {
        pos.x = 55.0;
    }
    let _ = world.insert_one(parent, TransformDirty);
    crate::hierarchy::update_hierarchy_transforms_with_scratch(&mut world, &mut scratch);
    grid.sync_with_physics_active(&world, false);
    assert_eq!(grid.entity_to_cell.get(&child), Some(&(5, 0, 0)));
}

#[test]
fn test_spatial_grid_caches_always_visible_and_tracks_hidden_toggles_without_dirty() {
    let mut world = World::new();
    let regular_cube = world.spawn((Position::new(1.0, 0.0, 1.0), Scale::one()));
    let player = world.spawn((Position::new(500.0, 0.0, 500.0), PlayerTag));
    let kcc_actor = world.spawn((
        Position::new(-500.0, 0.0, 0.0),
        CharacterController::default(),
    ));
    let ground_named = world.spawn((Position::zero(), Name("MainFloor".to_string())));
    let static_platform = world.spawn((
        Position::new(0.0, -1.0, 0.0),
        RigidBody {
            body_type: RigidBodyType::Static,
            ..Default::default()
        },
    ));
    let large_terrain = world.spawn((Position::zero(), Scale::new(25.0, 1.0, 1.0)));

    let mut grid = SpatialGrid::new(10.0);
    grid.sync_with_physics_active(&world, false);

    assert!(!grid.always_visible_entities().contains(&regular_cube));
    for expected in [
        player,
        kcc_actor,
        ground_named,
        static_platform,
        large_terrain,
    ] {
        assert!(grid.always_visible_entities().contains(&expected));
        assert!(grid.entity_to_cell.contains_key(&expected));
    }

    // Toggling Hidden in Edit mode without changing world.len() or TransformDirty still removes
    // the hidden entity from both spatial cells and always_visible_entities via structural_revision.
    let _ = world.insert_one(ground_named, Hidden);
    grid.sync_with_physics_active(&world, false);
    assert!(!grid.always_visible_entities().contains(&ground_named));
    assert!(!grid.entity_to_cell.contains_key(&ground_named));

    // Removing Hidden restores it into both caches without triggering a full rebuild.
    let _ = world.remove_one::<Hidden>(ground_named);
    grid.sync_with_physics_active(&world, false);
    assert!(grid.always_visible_entities().contains(&ground_named));
    assert!(grid.entity_to_cell.contains_key(&ground_named));
    assert_eq!(grid.full_rebuild_count, 1);

    // Negative boundary: hiding ALL entities keeps full_rebuild_count stable (no rebuild loop).
    for ent in [
        regular_cube,
        player,
        kcc_actor,
        ground_named,
        static_platform,
        large_terrain,
    ] {
        let _ = world.insert_one(ent, Hidden);
    }
    grid.sync_with_physics_active(&world, false);
    assert!(grid.entity_to_cell.is_empty());
    assert!(grid.always_visible_entities().is_empty());
    grid.sync_with_physics_active(&world, false);
    assert_eq!(grid.full_rebuild_count, 1);

    grid.clear();
    assert!(grid.needs_rebuild);
    assert!(grid.always_visible_entities().is_empty());
}
