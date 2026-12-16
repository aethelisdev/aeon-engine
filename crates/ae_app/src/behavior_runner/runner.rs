// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Behavior execution loop orchestrating physics impacts, triggers, combat, and native behaviors.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_input::InputManager;
use ae_physics::world::PhysicsWorld;
use ae_plugin_api::GameplayConfig;

use super::{
    collision_bridge, combat, destructible, moving_platform, native_behavior, rotator, trigger_zone,
};

/// Parameters bundle for executing the gameplay behavior runner pipeline.
pub struct BehaviorRunnerParams<'a> {
    pub world: &'a mut World,
    pub physics_world: Option<&'a mut PhysicsWorld>,
    pub input: &'a InputManager,
    pub event_bus: &'a mut DynamicEventBus,
    pub camera_forward: cgmath::Vector3<f32>,
    pub delta_time: f32,
}

/// Executes all active modular entity behaviors during Play mode using default [`GameplayConfig`].
pub fn update_gameplay_behaviors(params: BehaviorRunnerParams<'_>) {
    update_gameplay_behaviors_with_config(params, &GameplayConfig::default());
}

/// Executes all active modular entity behaviors during Play mode using `config`.
pub fn update_gameplay_behaviors_with_config(
    params: BehaviorRunnerParams<'_>,
    config: &GameplayConfig,
) {
    let world = params.world;
    let mut physics_world = params.physics_world;
    let input = params.input;
    let event_bus = params.event_bus;
    let camera_forward = params.camera_forward;
    let dt = params.delta_time;

    // 1. Process physics collision surface impacts and audio/VFX cues
    collision_bridge::process_collision_surface_impacts(world, event_bus);

    // 2. Process physics trigger events and spatial sensor volume overlaps
    trigger_zone::process_trigger_events(world, event_bus);
    trigger_zone::test_spatial_sensor_overlaps(world);

    // 3. Process raycast damage on destructible targets
    destructible::process_destructible_hits(world, event_bus);

    let mut dirty_entities = Vec::new();

    // 4. Update rotational behaviors
    rotator::update_rotators(world, physics_world.as_deref_mut(), dt, &mut dirty_entities);

    // 5. Update moving platform waypoint interpolation and carry passengers
    moving_platform::update_moving_platforms(world, dt, &mut dirty_entities);

    // 6. Update trigger zone mechanisms and elevating doors
    trigger_zone::update_trigger_zone_mechanisms(world, dt, &mut dirty_entities);

    // 7. Update configurable character actions (raycast/projectile/melee)
    combat::update_character_actions(
        world,
        physics_world,
        input,
        event_bus,
        camera_forward,
        config,
        dt,
    );

    // 8. Update destructible target damage visual hit flash timers
    destructible::update_destructible_visuals(world, dt);

    // 9. Update Ephemeral projectile despawning
    destructible::update_ephemeral_projectiles(world, dt);

    // 10. Execute dynamic NativeBehavior lifecycle scripts and collision/trigger callbacks
    let mut command_buffer = ae_ecs::EntityCommandBuffer::new();
    native_behavior::dispatch_collision_and_trigger_behaviors(
        world,
        event_bus,
        &mut command_buffer,
        camera_forward,
        dt,
    );
    native_behavior::update_native_behaviors(
        world,
        event_bus,
        &mut command_buffer,
        camera_forward,
        dt,
    );
    command_buffer.apply(world);

    // 11. Mark dirty entities for transform hierarchy sync
    for ent in dirty_entities {
        let _ = world.insert_one(ent, ae_plugin_api::TransformDirty);
    }
}
