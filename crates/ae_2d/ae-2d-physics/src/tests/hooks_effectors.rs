// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Analytical Buoyancy arbiter test (`Circle` slice + restoring torque) and integration
//! tests for `hooks.rs` (`PlatformOneWay`, `SurfaceConveyor`, drop-through/ignore) and `effectors.rs`.

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, ColliderMaterial2D, ColliderShape2D, Effector2D, EffectorKind2D, Physics2DSettings,
    PointForceMode2D, Position, RigidBody2D, RigidBodyType2D, Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;
use rapier2d::parry::shape::Ball;
use rapier2d::prelude::{ColliderBuilder, Pose};

use crate::determinism::sincos_f32;
use crate::effectors::submerged_circle_segment;
use crate::{Physics2DWorld, PhysicsCommand2D};

fn quat_from_z_rad(angle_rad: f32) -> Rotation {
    let (s, c) = sincos_f32(angle_rad * 0.5);
    Rotation {
        x: 0.0,
        y: 0.0,
        z: s,
        w: c,
    }
}

#[test]
fn test_analytical_buoyancy_restoring_torque_and_circle_slice() {
    // 1. Exact analytical Circle half-submersion verification: area = pi*r^2/2, d = 4r/(3*pi).
    let r = 2.0_f32;
    let ball = Ball::new(r);
    let (full, sub, centroid) = submerged_circle_segment(&ball, Vec2::ZERO, Vec2::ZERO, Vec2::Y);
    let expected_full = core::f32::consts::PI * r * r;
    let expected_sub = expected_full * 0.5;
    let expected_d = (4.0 * r) / (3.0 * core::f32::consts::PI);
    assert!((full - expected_full).abs() < 1e-4);
    assert!((sub - expected_sub).abs() < 1e-4);
    assert!((centroid.y + expected_d).abs() < 1e-4);

    // 2. Locked analytical Buoyancy restoring torque test:
    // +18 deg tilted plank sitting right across surface_level_y = 0.0; right side sinks deeper,
    // shifting submerged centroid right of CoM -> positive +Y buoyancy creates negative torque.
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let _water = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            is_sensor: true,
            shape: ColliderShape2D::Cuboid {
                half_extents: [20.0, 10.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            enabled: true,
            use_collider_mask: false,
            force_scale: 1.0,
            kind: EffectorKind2D::Buoyancy {
                surface_level_y: 0.0,
                density: 1.5,
                linear_drag: 2.0,
                angular_drag: 0.1,
                flow_angle_deg: 0.0,
                flow_magnitude: 0.0,
            },
            ..Default::default()
        },
    ));

    // Rotate -18 deg so right end dips deeper into water (x > 0, y < 0)!
    let tilt_rad = -18.0_f32 * core::f32::consts::PI / 180.0_f32;
    let plank = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        quat_from_z_rad(tilt_rad),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [2.0, 0.5],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                density: 0.5,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    phys.sync_ecs(&mut ecs, &settings);
    // Initial step builds intersection pairs in NarrowPhase before stepping again.
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

    let plank_handle = phys.ecs_sync.body_handle(plank.to_bits().get()).unwrap();
    let rb = phys.rigid_body_set.get(plank_handle).unwrap();
    assert!(
        rb.angvel() > 0.0,
        "right-tilted (-18 deg) plank must receive CCW (+angvel) righting torque back toward 0 deg, got angvel={}",
        rb.angvel()
    );

    // 3. Rotated Buoyancy effector (`+15 deg`) tilts the fluid surface along its local Y axis,
    // generating horizontal drift/righting torque on an unrotated box floating across the plane.
    let mut rot_ecs = World::new();
    let mut rot_phys = Physics2DWorld::default();
    let water_tilt = 15.0_f32 * core::f32::consts::PI / 180.0_f32;
    let _tilted_water = rot_ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        quat_from_z_rad(water_tilt),
        Scale::one(),
        Collider2D {
            is_sensor: true,
            shape: ColliderShape2D::Cuboid {
                half_extents: [20.0, 10.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            use_collider_mask: false,
            kind: EffectorKind2D::Buoyancy {
                surface_level_y: 0.0,
                density: 1.5,
                linear_drag: 0.5,
                angular_drag: 0.1,
                flow_angle_deg: 0.0,
                flow_magnitude: 0.0,
            },
            ..Default::default()
        },
    ));
    let level_plank = rot_ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [2.0, 0.5],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                density: 0.5,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut rot_ecs);
    rot_phys.sync_ecs(&mut rot_ecs, &settings);
    rot_phys.step_ecs(&mut rot_ecs, &settings, 1.0 / 60.0);
    rot_phys.step_ecs(&mut rot_ecs, &settings, 1.0 / 60.0);
    let lp_rb = rot_phys
        .rigid_body_set
        .get(
            rot_phys
                .ecs_sync
                .body_handle(level_plank.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(
        lp_rb.angvel().abs() > 1e-4,
        "rotated Buoyancy effector must tilt local fluid surface and torque horizontal plank, got {}",
        lp_rb.angvel()
    );
}

#[test]
fn test_oneway_tilted_rotating_drop_through_and_generational_ignore_pairs() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let tilt = 25.0_f32 * core::f32::consts::PI / 180.0_f32;
    let _platform = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        quat_from_z_rad(tilt),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::KinematicVelocity,
            ..Default::default()
        },
        ae_plugin_api::Velocity2D {
            linear: [0.0, 0.0],
            angular: 0.25,
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [3.0, 0.2],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            kind: EffectorKind2D::PlatformOneWay {
                surface_arc_deg: 170.0,
                rotational_offset_deg: 0.0,
                allow_drop_through: true,
                penetration_skin: 0.02,
                use_side_friction: false,
                use_side_bounce: false,
                use_one_way_grouping: true,
            },
            ..Default::default()
        },
    ));

    // Ball rising from BELOW through tilted rotating platform must pass cleanly with zero bounce-back.
    let rising_ball = ecs.spawn((
        Position::new(-1.2, -1.2, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 0.0,
            ..Default::default()
        },
        ae_plugin_api::Velocity2D {
            linear: [0.0, 6.0],
            angular: 0.0,
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.25,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    // Ball falling from ABOVE must land and stay above the platform (`y > 0.0`).
    let landing_ball = ecs.spawn((
        Position::new(1.2, 1.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.25,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    for _ in 0..45 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }

    let rising_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(rising_ball.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(
        rising_rb.translation().y > 1.5,
        "ball rising from below must pass smoothly through one-way surface, got y={}",
        rising_rb.translation().y
    );

    let landing_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(landing_ball.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(
        landing_rb.translation().y > 0.0,
        "ball landing from above must stay supported on tilted one-way platform, got y={}",
        landing_rb.translation().y
    );

    // Trigger drop-through on resting `landing_ball` and verify it falls beneath `y = -1.0`.
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetDropThrough {
            entity_bits: landing_ball.to_bits().get(),
            duration_secs: 0.6,
        });
    phys.flush_commands(true);
    for _ in 0..40 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    let dropped_y = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(landing_ball.to_bits().get())
                .unwrap(),
        )
        .unwrap()
        .translation()
        .y;
    assert!(
        dropped_y < -1.0,
        "drop_through should fall past platform, got {dropped_y}"
    );

    // Generational ignore-pair safety: despawning/removing a collider clears `(idx, gen)` rules so
    // an unrelated collider inserted into the recycled arena slot does NOT inherit ignore rules.
    let floor_col = phys
        .collider_set
        .insert(ColliderBuilder::cuboid(5.0, 0.5).build());
    let temp_col = phys.collider_set.insert(
        ColliderBuilder::ball(0.5)
            .position(Pose::translation(0.0, 1.0))
            .build(),
    );
    let temp_raw = temp_col.into_raw_parts();
    phys.hooks
        .set_pair_ignored(&mut phys.collider_set, floor_col, temp_col, true);
    assert_eq!(phys.hooks.ignored_pairs.len(), 1);

    phys.hooks.remove_collider(temp_col);
    phys.collider_set.remove(
        temp_col,
        &mut phys.island_manager,
        &mut phys.rigid_body_set,
        &mut phys.soft_body_set,
        true,
    );
    let recycled_col = phys.collider_set.insert(
        ColliderBuilder::ball(0.5)
            .position(Pose::translation(0.0, 1.0))
            .build(),
    );
    assert_eq!(recycled_col.into_raw_parts().0, temp_raw.0);
    assert_ne!(recycled_col.into_raw_parts().1, temp_raw.1);
    assert!(phys.hooks.ignored_pairs.is_empty());
}

#[test]
fn test_surface_conveyor_area_force_point_gravity_and_collider_mask() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // 1. Flat static SurfaceConveyor pushing crates toward +X.
    let _belt = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [10.0, 0.5],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 1.0,
                ..Default::default()
            }),
            ..Default::default()
        },
        Effector2D {
            kind: EffectorKind2D::SurfaceConveyor {
                speed: 5.0,
                max_force: 500.0,
                surface_scale: 1.0,
            },
            ..Default::default()
        },
    ));
    let crate_ent = ecs.spawn((
        Position::new(0.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.4, 0.4],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 1.0,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));

    // 2. AreaForce sensor pushing layer 3 entities + PointGravity magnet at (25, 0) excluding layer 4.
    let _wind = ecs.spawn((
        Position::new(-25.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            is_sensor: true,
            shape: ColliderShape2D::Cuboid {
                half_extents: [5.0, 5.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            use_collider_mask: true,
            collider_mask: 1 << 3,
            kind: EffectorKind2D::AreaForce {
                direction: [1.0, 0.0],
                magnitude: 20.0,
                force_angle_global: true,
                linear_drag: 0.0,
                angular_drag: 0.0,
            },
            ..Default::default()
        },
    ));
    let leaf_included = ecs.spawn((
        Position::new(-25.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            layer: 3,
            shape: ColliderShape2D::Circle {
                radius: 0.3,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let rock_excluded = ecs.spawn((
        Position::new(-25.0, 2.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            layer: 4,
            shape: ColliderShape2D::Circle {
                radius: 0.3,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    let _magnet = ecs.spawn((
        Position::new(25.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            is_sensor: true,
            shape: ColliderShape2D::Circle {
                radius: 6.0,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            use_collider_mask: false,
            kind: EffectorKind2D::PointGravity {
                force_mode: PointForceMode2D::InverseSquare,
                distance_scale: 1.0,
                force_magnitude: 40.0,
                linear_drag: 0.0,
                angular_drag: 0.0,
            },
            ..Default::default()
        },
    ));
    let orb = ecs.spawn((
        Position::new(23.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.25,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    for _ in 0..45 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }

    let crate_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(crate_ent.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(
        crate_rb.translation().x > 0.5 && crate_rb.linvel().x > 1.0,
        "SurfaceConveyor +5.0 must accelerate resting crate along +X, got pos={:?}, vel={:?}",
        crate_rb.translation(),
        crate_rb.linvel()
    );

    let leaf_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(leaf_included.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    let rock_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(rock_excluded.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(leaf_rb.translation().x > -24.5);
    assert!((rock_rb.translation().x + 25.0).abs() < 1e-5);

    let orb_rb = phys
        .rigid_body_set
        .get(phys.ecs_sync.body_handle(orb.to_bits().get()).unwrap())
        .unwrap();
    assert!(
        orb_rb.translation().x > 23.1,
        "PointGravity must pull orb toward (25, 0), got x={}",
        orb_rb.translation().x
    );
}

#[test]
fn test_rotation_locked_dynamic_body_slides_down_vertical_wall_under_horizontal_push() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    // Tall fixed wall on the left (`x in [-1, 0]`) with high friction.
    let _wall = ecs.spawn((
        Position::new(-0.5, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 10.0],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 0.85,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));

    // Dynamic rotation-locked body pressed flush against the right face of the wall.
    let actor = ecs.spawn((
        Position::new(0.5, 4.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 5.0,
            constraints: ae_plugin_api::BodyConstraints2D {
                freeze_rotation: true,
                ..Default::default()
            },
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 1.0],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 0.85,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));

    // Horizontal floor control entity to confirm floor friction is preserved.
    let _floor = ecs.spawn((
        Position::new(20.0, -0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [10.0, 0.5],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 0.85,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));
    let walker = ecs.spawn((
        Position::new(20.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 1.0,
            constraints: ae_plugin_api::BodyConstraints2D {
                freeze_rotation: true,
                ..Default::default()
            },
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 1.0],
                edge_radius: 0.0,
            },
            material_override: Some(ColliderMaterial2D {
                friction: 0.85,
                ..Default::default()
            }),
            ..Default::default()
        },
    ));

    phys.sync_ecs(&mut ecs, &Physics2DSettings::default());
    let actor_h = phys
        .ecs_sync
        .body_handle(actor.to_bits().get())
        .expect("actor body handle");
    let walker_h = phys
        .ecs_sync
        .body_handle(walker.to_bits().get())
        .expect("walker body handle");
    phys.rigid_body_set
        .get_mut(walker_h)
        .unwrap()
        .set_linvel(Vec2::new(6.0, 0.0), true);

    let dt = 1.0 / 60.0;
    for _ in 0..30 {
        if let Some(rb) = phys.rigid_body_set.get_mut(actor_h) {
            let vy = rb.linvel().y;
            rb.set_linvel(Vec2::new(-14.0, vy), true);
        }
        phys.step_with_substeps(dt, 1);
    }

    let actor_rb = phys.rigid_body_set.get(actor_h).unwrap();
    assert!(
        actor_rb.translation().y < 2.0,
        "rotation-locked dynamic body must slide down vertical wall under gravity, got y={} vy={}",
        actor_rb.translation().y,
        actor_rb.linvel().y
    );

    let walker_rb = phys.rigid_body_set.get(walker_h).unwrap();
    assert!(
        walker_rb.linvel().x.abs() < 2.0,
        "horizontal floor friction must remain active, got walker vx={}",
        walker_rb.linvel().x
    );
}
