// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Regression tests for KCC capsule sizing priority, scaled capsule parity, and wall-contact grounding.

#[cfg(test)]
mod tests {
    use crate::PhysicsWorld;
    use ae_plugin_api::{
        CharacterController, Collider, ColliderShape, Position, RigidBody, RigidBodyType, Rotation,
        Scale, Shape,
    };
    use glam::Vec3;

    fn spawn_flat_ground(world: &mut ae_ecs::World) {
        world.spawn((
            Position {
                x: 0.0,
                y: -0.5,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 100.0,
                y: 1.0,
                z: 100.0,
            },
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 0.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.7,
                restitution: 0.0,
                is_sensor: false,
            },
        ));
    }

    fn spawn_wall_north(world: &mut ae_ecs::World, center_z: f32) {
        world.spawn((
            Position {
                x: 0.0,
                y: 2.5,
                z: center_z,
            },
            Rotation::identity(),
            Scale {
                x: 40.0,
                y: 5.0,
                z: 1.0,
            },
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 0.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.7,
                restitution: 0.0,
                is_sensor: false,
            },
        ));
    }

    #[test]
    fn test_kcc_without_collider_uses_controller_height_despite_shape_capsule() {
        let mut world = ae_ecs::World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();
        spawn_flat_ground(&mut world);

        let player = world.spawn((
            Position {
                x: 0.0,
                y: 2.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.8,
                z: 1.0,
            },
            Shape::Capsule,
            CharacterController {
                height: 1.8,
                radius: 0.4,
                center_y: 0.0,
                ..Default::default()
            },
        ));

        physics.sync_ecs_to_physics(&mut world, |_| None);
        let dt = 1.0 / 60.0;
        let mut vert_vel = 0.0_f32;
        for _ in 0..90 {
            let grounded = world
                .get_copied::<CharacterController>(player)
                .unwrap()
                .is_grounded;
            vert_vel = if grounded { 0.0 } else { vert_vel - 20.0 * dt };
            physics.move_character(&mut world, player, Vec3::new(0.0, vert_vel * dt, 0.0), dt);
            physics.step(&mut world, |_| None, dt, &mut event_bus);
        }

        let pos = world.get_copied::<Position>(player).unwrap();
        let ctrl = world.get_copied::<CharacterController>(player).unwrap();
        assert!(ctrl.is_grounded, "Player must be grounded on flat floor");
        assert!(
            (0.89..=0.94).contains(&pos.y),
            "1.8m KCC resting on y=0 ground must sit at y~0.91 (got {})",
            pos.y
        );
    }

    #[test]
    fn test_scaled_capsule_collider_matches_visual_height_without_foot_sinking() {
        let mut world = ae_ecs::World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();
        spawn_flat_ground(&mut world);

        // Matches ae_scene::spawning default Player Character: Scale.y = 1.8 over 1.0m Capsule mesh
        let player = world.spawn((
            Position {
                x: 0.0,
                y: 2.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 0.4 / 0.35,
                y: 1.8,
                z: 0.4 / 0.35,
            },
            Shape::Capsule,
            CharacterController::default(),
            Collider {
                shape: ColliderShape::Capsule {
                    half_height: 0.15,
                    radius: 0.35,
                    center_y: 0.0,
                },
                friction: 0.7,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        physics.sync_ecs_to_physics(&mut world, |_| None);
        let dt = 1.0 / 60.0;
        let mut vert_vel = 0.0_f32;
        for _ in 0..90 {
            let grounded = world
                .get_copied::<CharacterController>(player)
                .unwrap()
                .is_grounded;
            vert_vel = if grounded { 0.0 } else { vert_vel - 20.0 * dt };
            physics.move_character(&mut world, player, Vec3::new(0.0, vert_vel * dt, 0.0), dt);
            physics.step(&mut world, |_| None, dt, &mut event_bus);
        }

        let pos = world.get_copied::<Position>(player).unwrap();
        assert!(
            (0.89..=0.94).contains(&pos.y),
            "Scaled 1.8m visual Capsule + Collider must rest at y~0.91 without foot sinking (got {})",
            pos.y
        );
    }

    #[test]
    fn test_fast_sprint_into_wall_remains_grounded() {
        let mut world = ae_ecs::World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();
        spawn_flat_ground(&mut world);
        spawn_wall_north(&mut world, -5.0);

        let player = world.spawn((
            Position {
                x: 0.0,
                y: 1.2,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 0.4 / 0.35,
                y: 1.8,
                z: 0.4 / 0.35,
            },
            Shape::Capsule,
            CharacterController::default(),
        ));

        physics.sync_ecs_to_physics(&mut world, |_| None);
        let dt = 1.0 / 60.0;
        let mut vert_vel = 0.0_f32;

        // First settle on ground
        for _ in 0..30 {
            let grounded = world
                .get_copied::<CharacterController>(player)
                .unwrap()
                .is_grounded;
            vert_vel = if grounded { 0.0 } else { vert_vel - 20.0 * dt };
            physics.move_character(&mut world, player, Vec3::new(0.0, vert_vel * dt, 0.0), dt);
            physics.step(&mut world, |_| None, dt, &mut event_bus);
        }

        // Now sprint into Wall_North at 10 m/s for 90 frames and check every frame after wall contact
        let mut ungrounded_while_pushing_wall = 0usize;
        for _ in 0..90 {
            let grounded = world
                .get_copied::<CharacterController>(player)
                .unwrap()
                .is_grounded;
            vert_vel = if grounded { 0.0 } else { vert_vel - 20.0 * dt };
            let still_grounded = physics.move_character(
                &mut world,
                player,
                Vec3::new(0.0, vert_vel * dt, -10.0 * dt),
                dt,
            );
            physics.step(&mut world, |_| None, dt, &mut event_bus);
            if !still_grounded {
                ungrounded_while_pushing_wall += 1;
            }
        }

        let pos = world.get_copied::<Position>(player).unwrap();
        assert_eq!(
            ungrounded_while_pushing_wall, 0,
            "Sprinting against flat wall must never drop grounded state (lost grounded on {} frames, final y={})",
            ungrounded_while_pushing_wall, pos.y
        );
        assert!(
            pos.z >= -4.15,
            "Player must stop in front of wall face z=-4.5 (got z={})",
            pos.z
        );
        assert!(
            (0.89..=0.94).contains(&pos.y),
            "Player height must remain ~0.91 against wall (got y={})",
            pos.y
        );
    }

    #[test]
    fn test_degenerate_zero_and_nan_capsule_scale_is_clamped_safely() {
        let mut world = ae_ecs::World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();

        let bad = world.spawn((
            Position {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 0.0,
                y: -2.0,
                z: f32::NAN,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider {
                shape: ColliderShape::Capsule {
                    half_height: -0.5,
                    radius: 0.0,
                    center_y: 0.0,
                },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        physics.sync_ecs_to_physics(&mut world, |_| None);
        physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        assert!(world.contains(bad));
    }
}
