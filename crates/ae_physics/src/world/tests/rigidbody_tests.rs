// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! AE Physics — RigidBody and Gravity simulation unit tests.

#[cfg(test)]
mod tests {
    use super::super::super::*;
    use ae_ecs::World;
    use ae_plugin_api::{
        Collider, ColliderShape, Position, RigidBody, RigidBodyType, Rotation, Scale, Velocity,
    };

    #[test]
    fn test_physics_gravity_falling() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();

        // Spawn a dynamic rigid body entity at y = 10.0 with a collider
        let entity = world.spawn((
            Position {
                x: 0.0,
                y: 10.0,
                z: 0.0,
            },
            Rotation::identity(),
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider {
                shape: ColliderShape::Sphere { radius: 0.5 },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        // Sync initially
        physics.sync_ecs_to_physics(&mut world, |_| None);
        assert!(physics.entity_to_body.contains_key(&entity));

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        // Step physics multiple times
        for _ in 0..10 {
            physics.step(&mut world, |_| None, 0.1, &mut event_bus);
        }

        // Verify the entity fell down (y < 10.0)
        let pos = world.get_copied::<Position>(entity).unwrap();
        assert!(
            pos.y < 10.0,
            "Entity should have fallen under gravity, got y = {}",
            pos.y
        );
    }

    #[test]
    fn test_scaled_ground_collision() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();

        // Scaled ground platform at y = 0.0, extending from x = -25 to x = +25
        let _ground = world.spawn((
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 50.0,
                y: 1.0,
                z: 50.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 1.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        // Dynamic cube positioned at x = 10.0 (far outside default 0.5 extent), y = 5.0
        let cube = world.spawn((
            Position {
                x: 10.0,
                y: 5.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        // Step physics for 60 steps (1 second)
        for _ in 0..60 {
            physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        }

        let cube_pos = world.get_copied::<Position>(cube).unwrap();
        // Cube should land on top of the ground platform surface (y >= 0.8) and NOT fall through to y < 0
        assert!(
            cube_pos.y >= 0.8,
            "Cube should land on scaled ground platform, but got y = {}",
            cube_pos.y
        );
    }

    #[test]
    fn test_dynamic_object_lands_on_fallback_and_scaled_ground() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();

        // 1. Spawn a ground plane with Shape::Cube and RigidBody static component
        let ground = world.spawn((
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 50.0,
                y: 1.0,
                z: 50.0,
            },
            ae_plugin_api::Shape::Cube,
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 1.0,
                gravity_scale: 1.0,
            },
        ));

        // 2. Spawn a dynamic cube far from center at x = 15.0, y = 5.0
        let cube1 = world.spawn((
            Position {
                x: 15.0,
                y: 5.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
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

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        for _ in 0..120 {
            physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        }

        let c1_y = world.get_copied::<Position>(cube1).unwrap().y;
        assert!(
            c1_y >= 0.8,
            "Dynamic cube at x=15 should land on 50m ground plane, but got y = {}",
            c1_y
        );

        // 3. Now scale ground further to 100m in editor
        if let Ok(scale) = world.get_mut::<Scale>(ground) {
            scale.x = 100.0;
            scale.z = 100.0;
        }
        let _ = world.insert_one(ground, ae_plugin_api::TransformDirty);

        // 4. Spawn another dynamic cube at x = 35.0, y = 5.0
        let cube2 = world.spawn((
            Position {
                x: 35.0,
                y: 5.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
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

        for _ in 0..120 {
            physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        }

        let c2_y = world.get_copied::<Position>(cube2).unwrap().y;
        assert!(
            c2_y >= 0.8,
            "Dynamic cube at x=35 should land on updated 100m ground plane, but got y = {}",
            c2_y
        );
    }

    #[test]
    fn test_inspector_created_static_ground_and_dynamic_cube() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();

        // 1. Spawn ground object as created in Inspector UI
        let _ground = world.spawn((
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 20.0,
                y: 1.0,
                z: 20.0,
            },
            ae_plugin_api::Shape::Cube,
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 1.0,
                gravity_scale: 1.0,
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

        // 2. Sync in Edit mode first
        physics.sync_ecs_to_physics(&mut world, |_| None);

        // 3. Spawn dynamic cube as created in Inspector UI
        let cube = world.spawn((
            Position {
                x: 0.0,
                y: 5.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            ae_plugin_api::Shape::Cube,
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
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

        // 4. Sync in Edit mode
        physics.sync_ecs_to_physics(&mut world, |_| None);

        // 5. Toggle Play mode -> reset_simulation_poses
        physics.reset_simulation_poses(&mut world);

        // 6. Step physics simulation for 120 frames (2 seconds)
        for _ in 0..120 {
            physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        }

        let cube_y = world.get_copied::<Position>(cube).unwrap().y;
        assert!(
            cube_y >= 0.8,
            "Dynamic cube should land on static ground plane at y >= 0.8, but got y = {}",
            cube_y
        );
    }

    #[test]
    fn test_entities_without_physics_are_pass_through() {
        let mut physics = PhysicsWorld::new();
        let mut world = World::new();

        // Spawn a purely visual Shape::Cube mesh entity without RigidBody, Collider, or CharacterController
        let visual_cube = world.spawn((
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 5.0,
                y: 5.0,
                z: 5.0,
            },
            ae_plugin_api::Shape::Cube,
        ));

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        physics.step(&mut world, |_| None, 0.016, &mut event_bus);

        // Verify that visual_cube is NOT added to Rapier simulation physics bodies
        assert!(
            !physics.entity_to_body.contains_key(&visual_cube),
            "Purely visual entity without RigidBody/Collider must NOT create a Rapier physics body"
        );
    }

    #[test]
    fn test_dynamic_rigid_body_impulse_retention_across_steps() {
        let mut physics = PhysicsWorld::new();
        let mut world = World::new();

        let entity = world.spawn((
            Position {
                x: 0.0,
                y: 10.0,
                z: 0.0,
            },
            Rotation::identity(),
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 2.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        // Initial physics step to register entity into Rapier
        physics.step(&mut world, |_| None, 0.016, &mut event_bus);

        // Apply 10.0 N*s impulse along the +X axis to the 2.0 kg body
        physics.apply_impulse(entity, glam::Vec3::new(10.0, 0.0, 0.0));

        // Step physics again (sync_ecs_to_physics must NOT wipe out this impulse)
        physics.step(&mut world, |_| None, 0.1, &mut event_bus);

        // Total mass = collider mass (~1.0) + additional_mass (2.0) = ~3.0 kg
        // Impulse 10.0 => Expected delta velocity = ~3.33 m/s
        let vel = world.get_copied::<Velocity>(entity).unwrap();
        assert!(
            vel.x > 3.0,
            "Velocity along X must be preserved around ~3.3 m/s, but got {}",
            vel.x
        );

        let pos = world.get_copied::<Position>(entity).unwrap();
        assert!(
            pos.x > 0.2,
            "Dynamic body position must advance along X axis, but got {}",
            pos.x
        );
    }

    #[test]
    fn test_scale_modification_zeroes_residual_velocity_and_clamps_extreme_speed() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();

        let entity = world.spawn((
            Position {
                x: 0.0,
                y: 5.0,
                z: 0.0,
            },
            Rotation::identity(),
            Scale {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },
        ));

        let mut event_bus = ae_core::events::DynamicEventBus::new();
        physics.step(&mut world, |_| None, 0.016, &mut event_bus);

        // 1. Manually inject a massive velocity into Rapier body to simulate extreme impulse
        let handle = *physics.entity_to_body.get(&entity).unwrap();
        if let Some(body) = physics.rigid_body_set.get_mut(handle) {
            body.set_linvel(glam::Vec3::new(0.0, 9999.0, 0.0), true);
            body.set_angvel(glam::Vec3::new(0.0, 9999.0, 0.0), true);
        }

        // Stepping physics must clamp this velocity to MAX_LINEAR_SPEED (500.0)
        physics.step(&mut world, |_| None, 0.016, &mut event_bus);
        let vel_y = world.get_copied::<Velocity>(entity).unwrap().y;
        assert!(
            vel_y <= 500.1,
            "Velocity Y must be clamped to 500.0, but got {}",
            vel_y
        );

        // 2. Now simulate user changing Scale in Inspector (Scale Z -> 9.0)
        if let Ok(scale) = world.get_mut::<Scale>(entity) {
            scale.z = 9.0;
        }
        // When syncing ECS, the collider is rebuilt and residual velocity MUST be zeroed out
        physics.sync_ecs_to_physics(&mut world, |_| None);

        let handle = *physics.entity_to_body.get(&entity).unwrap();
        let body = physics.rigid_body_set.get(handle).unwrap();
        assert_eq!(
            body.linvel().length(),
            0.0,
            "Residual linear velocity must be 0 after collider rebuild"
        );
        assert_eq!(
            body.angvel().length(),
            0.0,
            "Residual angular velocity must be 0 after collider rebuild"
        );
    }

    #[test]
    fn test_dynamic_rigidbody_sync_marks_living_children_dirty_without_dirtying_parent() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();

        let parent = world.spawn((
            Position::new(0.0, 10.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider::default(),
            ae_plugin_api::TransformDirty,
        ));
        let living_child = world.spawn((
            ae_plugin_api::Parent(parent),
            Position::new(0.0, 2.0, 0.0),
            Rotation::identity(),
            Scale::one(),
        ));
        let stale_child = world.spawn((Position::zero(),));
        let _ = world.despawn(stale_child);
        let _ = world.insert_one(
            parent,
            ae_plugin_api::Children(vec![living_child, stale_child]),
        );

        ae_transform::update_hierarchy_transforms(&mut world);
        physics.sync_ecs_to_physics(&mut world, |_| None);
        ae_transform::clear_transform_dirty(&mut world);

        physics.step(&mut world, |_| None, 1.0 / 60.0, &mut event_bus);

        assert!(!world.has::<ae_plugin_api::TransformDirty>(parent));
        assert!(world.has::<ae_plugin_api::TransformDirty>(living_child));

        let parent_pos = world.get_copied::<Position>(parent).expect("parent pos");
        assert!(parent_pos.y < 10.0);

        ae_transform::update_hierarchy_transforms(&mut world);
        let child_gt = world
            .get_copied::<ae_plugin_api::GlobalTransform>(living_child)
            .expect("child gt");
        assert!((child_gt.0.w.y - (parent_pos.y + 2.0)).abs() < 1e-4);
    }

    #[test]
    fn test_remove_despawned_entities_preserves_other_scene_bodies() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let e_keep = world.spawn((
            Position::new(0.0, 2.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider::default(),
            ae_plugin_api::TransformDirty,
        ));
        let e_drop = world.spawn((
            Position::new(5.0, 2.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider::default(),
            ae_plugin_api::TransformDirty,
        ));
        physics.sync_ecs_to_physics(&mut world, |_| None);
        assert_eq!(physics.entity_to_body.len(), 2);

        let keep_handle = physics.entity_to_body[&e_keep];
        let drop_handle = physics.entity_to_body[&e_drop];
        let joint = rapier3d::prelude::FixedJointBuilder::new();
        let joint_handle = physics
            .impulse_joint_set
            .insert(keep_handle, drop_handle, joint, true);
        assert_eq!(physics.impulse_joint_set.len(), 1);

        assert_eq!(physics.remove_despawned_entities(&[e_drop]), 1);
        assert_eq!(physics.remove_despawned_entities(&[e_drop]), 0);
        assert_eq!(physics.entity_to_body.len(), 1);
        assert_eq!(physics.entity_to_body[&e_keep], keep_handle);
        assert!(physics.rigid_body_set.get(keep_handle).is_some());
        assert!(
            physics.impulse_joint_set.get(joint_handle).is_none(),
            "cross-scene 3D impulse joint attached to removed body must be cleaned up"
        );
        assert!(!physics.entity_to_collider_scale.contains_key(&e_drop));
        assert_eq!(physics.remove_despawned_entities(&[]), 0);

        let e_unknown = world.spawn((Position::zero(),));
        assert_eq!(physics.remove_despawned_entities(&[e_unknown]), 0);
    }

    #[test]
    fn test_dynamic_body_slides_down_vertical_wall_under_horizontal_push() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let mut event_bus = ae_core::events::DynamicEventBus::new();

        // High-friction fixed wall on the left (`x in [-1, 0]`).
        let _wall = world.spawn((
            Position::new(-0.5, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 0.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 10.0, 4.0],
                },
                friction: 0.85,
                restitution: 0.0,
                is_sensor: false,
            },
            ae_plugin_api::TransformDirty,
        ));

        // Dynamic body pressed flush against the right wall face.
        let actor = world.spawn((
            Position::new(0.5, 4.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 3.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 1.0, 0.5],
                },
                friction: 0.85,
                restitution: 0.0,
                is_sensor: false,
            },
            ae_plugin_api::TransformDirty,
        ));

        // Floor friction control entity.
        let _floor = world.spawn((
            Position::new(20.0, -0.5, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 0.0,
                gravity_scale: 0.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [10.0, 0.5, 4.0],
                },
                friction: 0.85,
                restitution: 0.0,
                is_sensor: false,
            },
            ae_plugin_api::TransformDirty,
        ));
        let walker = world.spawn((
            Position::new(20.0, 1.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 1.0,
                gravity_scale: 1.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 1.0, 0.5],
                },
                friction: 0.85,
                restitution: 0.0,
                is_sensor: false,
            },
            ae_plugin_api::TransformDirty,
        ));

        physics.sync_ecs_to_physics(&mut world, |_| None);
        let actor_h = physics.entity_to_body[&actor];
        let walker_h = physics.entity_to_body[&walker];
        physics
            .rigid_body_set
            .get_mut(walker_h)
            .unwrap()
            .set_linvel(glam::Vec3::new(6.0, 0.0, 0.0), true);

        let dt = 1.0 / 60.0;
        for _ in 0..30 {
            if let Some(rb) = physics.rigid_body_set.get_mut(actor_h) {
                let vy = rb.linvel().y;
                rb.set_linvel(glam::Vec3::new(-14.0, vy, 0.0), true);
            }
            physics.step(&mut world, |_| None, dt, &mut event_bus);
        }

        let actor_rb = physics.rigid_body_set.get(actor_h).unwrap();
        assert!(
            actor_rb.translation().y < 2.0,
            "3D dynamic body must slide down vertical wall under gravity, got y={} vy={}",
            actor_rb.translation().y,
            actor_rb.linvel().y
        );

        let walker_rb = physics.rigid_body_set.get(walker_h).unwrap();
        assert!(
            walker_rb.linvel().x < 4.5,
            "horizontal floor friction must remain active in 3D (decelerating from 6.0), got walker vx={}",
            walker_rb.linvel().x
        );
    }
}
