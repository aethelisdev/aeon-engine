// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `PauseTransition`, `sync_world_transforms_and_physics`, and Play/Edit lock states.

use super::{PauseTransition, SimulationHost, sync_world_transforms_and_physics};
use ae_audio::AudioManager;
use ae_ecs::World;
use ae_physics::PhysicsWorld;
use ae_renderer::asset::AssetManager;
use ae_transform::SpatialGrid;

#[test]
fn test_pause_transition_state_queries() {
    assert!(!PauseTransition::Unchanged { is_paused: false }.is_paused());
    assert!(PauseTransition::Unchanged { is_paused: true }.is_paused());
    assert!(PauseTransition::EnteredPause.is_paused());
    assert!(!PauseTransition::ExitedPause.is_paused());
}

#[test]
fn test_sync_world_transforms_and_physics_clears_reparent_dirty_on_non_physics_and_shape_entities()
{
    use ae_plugin_api::{
        GlobalTransform, Position, Rotation, Scale, Shape, SpriteId, TransformDirty,
    };
    use ae_renderer::asset::AssetStorage;

    let mut tex_handles = AssetStorage::<()>::new();
    let tex_h = tex_handles.insert(());

    let mut world = World::new();
    let gate = world.spawn((
        Position::new(15.0, 2.0, -25.0),
        Rotation::identity(),
        Scale::one(),
        Shape::Cube,
    ));
    let emblem = world.spawn((
        Position::new(15.0, 3.0, -25.0),
        Rotation::identity(),
        Scale::one(),
        SpriteId(tex_h),
    ));

    assert!(ae_transform::parent_entity_keep_world_transform(
        &mut world, emblem, gate
    ));
    assert!(world.has::<TransformDirty>(gate));
    assert!(world.has::<TransformDirty>(emblem));

    let mut grid = SpatialGrid::new(10.0);
    let assets = AssetManager::new();
    let mut physics = PhysicsWorld::new();

    sync_world_transforms_and_physics(
        &mut world,
        Some(&mut grid),
        &assets,
        false,
        Some(&mut physics),
    );

    assert!(!world.has::<TransformDirty>(gate));
    assert!(!world.has::<TransformDirty>(emblem));
    let emblem_gt = world
        .get_copied::<GlobalTransform>(emblem)
        .expect("emblem GlobalTransform must exist");
    assert!((emblem_gt.0.w.x - 15.0).abs() < 1e-4);
    assert!((emblem_gt.0.w.y - 3.0).abs() < 1e-4);
    assert!((emblem_gt.0.w.z + 25.0).abs() < 1e-4);
    assert_eq!(grid.entity_to_cell.get(&emblem), Some(&(1, 0, -3)));

    // Negative boundary: 2D sync skips 3D spatial grid population while still clearing dirty flags.
    let _ = world.insert_one(emblem, TransformDirty);
    let mut grid_2d = SpatialGrid::new(10.0);
    sync_world_transforms_and_physics(
        &mut world,
        Some(&mut grid_2d),
        &assets,
        true,
        Some(&mut physics),
    );
    assert!(!world.has::<TransformDirty>(emblem));
    assert!(grid_2d.cells.is_empty());
}

#[test]
fn test_editor_pause_and_step_single_frame_lock_semantics() {
    let mut sim = SimulationHost::new(AudioManager::new(), None, false);
    assert!(sim.physics_world.is_none());
    assert!(!sim.is_simulation_paused());
    sim.set_editor_paused(true);
    assert!(sim.is_editor_paused());
    assert!(sim.is_simulation_paused());

    sim.set_editor_paused(false);
    assert!(!sim.is_simulation_paused());
    sim.reset_for_mode_transition(&mut World::new(), &AssetManager::new());
    assert!(!sim.is_editor_paused());
    assert!(sim.script_debug_lines().is_empty());
    assert!(sim.physics_world.is_none());

    // 2D-only behavior runner execution without PhysicsWorld must complete safely without panics.
    let mut world = World::new();
    let mut bus = ae_core::events::DynamicEventBus::new();
    crate::behavior_runner::update_gameplay_behaviors(
        crate::behavior_runner::BehaviorRunnerParams {
            world: &mut world,
            physics_world: None,
            input: &ae_input::InputManager::new(),
            event_bus: &mut bus,
            camera_forward: cgmath::Vector3::unit_z(),
            delta_time: 1.0 / 60.0,
        },
    );
}
