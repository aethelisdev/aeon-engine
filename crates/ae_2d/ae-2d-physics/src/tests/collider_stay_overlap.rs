// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime collider enable/disable mass preservation, passive-sleep/teleport Stay contracts,
//! despawn exit emission, and unbounded deterministic capsule overlap tests.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Collider2D, ColliderShape2D, Physics2DSettings, Position, RigidBody2D, RigidBodyType2D,
    Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::{ContactFilter2D, Physics2DWorld, PhysicsCommand2D, QuerySensorMode2D};

fn spawn_box_body(
    ecs: &mut World,
    pos: [f32; 2],
    half: [f32; 2],
    body_type: RigidBodyType2D,
    is_sensor: bool,
    report_stay: bool,
) -> Entity {
    ecs.spawn((
        Position::new(pos[0], pos[1], 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type,
            sleep_enabled: true,
            sleep_linear_threshold: 0.5,
            sleep_angular_threshold: 0.5,
            sleep_time_until_sleep: 0.03,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: half,
                edge_radius: 0.0,
            },
            is_sensor,
            report_collision_events: !is_sensor,
            report_stay_events: report_stay,
            ..Default::default()
        },
    ))
}

#[test]
fn test_collider_enabled_mass_guard_free_fall_no_doubling_and_sleeping_reenter() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::default();

    let body = ecs.spawn((
        Position::new(0.0, 10.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let rb_h = phys.ecs_sync.body_handle(body.to_bits().get()).unwrap();
    let initial_mass = phys.rigid_body_set.get(rb_h).unwrap().mass();
    assert!(initial_mass > 0.5 && initial_mass.is_finite());

    // Toggle disabled -> enabled repeatedly and verify mass never doubles or zeroes.
    for _ in 0..4 {
        phys.ecs_sync
            .enqueue_command(PhysicsCommand2D::SetColliderEnabled {
                entity_bits: body.to_bits().get(),
                enabled: false,
            });
        phys.sync_ecs(&mut ecs, &settings);
        let mass_disabled = phys.rigid_body_set.get(rb_h).unwrap().mass();
        assert!((mass_disabled - initial_mass).abs() < 1e-4);

        phys.ecs_sync
            .enqueue_command(PhysicsCommand2D::SetColliderEnabled {
                entity_bits: body.to_bits().get(),
                enabled: true,
            });
        phys.sync_ecs(&mut ecs, &settings);
        let mass_reenabled = phys.rigid_body_set.get(rb_h).unwrap().mass();
        assert!(
            (mass_reenabled - initial_mass).abs() < 1e-4,
            "mass doubled or drifted: {mass_reenabled} vs {initial_mass}"
        );
    }

    // Disable sole collider and verify queries exclude it while body continues falling under gravity.
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetColliderEnabled {
            entity_bits: body.to_bits().get(),
            enabled: false,
        });
    phys.sync_ecs(&mut ecs, &settings);

    let mut hits = Vec::new();
    let filter_all = ContactFilter2D {
        sensor_mode: Some(QuerySensorMode2D::All),
        ..Default::default()
    };
    assert_eq!(
        phys.overlap_box_2d_into(
            Vec2::new(0.0, 10.0),
            Vec2::new(2.0, 2.0),
            0.0,
            &filter_all,
            &settings,
            &mut hits,
        ),
        0
    );
    assert!(
        phys.raycast_2d(Vec2::new(-3.0, 10.0), Vec2::X, 6.0, &filter_all, &settings,)
            .is_none()
    );

    let y_before = phys
        .rigid_body_set
        .get(rb_h)
        .unwrap()
        .position()
        .translation
        .y;
    for _ in 0..20 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    let y_after = phys
        .rigid_body_set
        .get(rb_h)
        .unwrap()
        .position()
        .translation
        .y;
    assert!(
        y_after < y_before - 0.1,
        "body with disabled collider must keep falling under gravity: {y_before} -> {y_after}"
    );

    // Re-enable collider on sleeper overlapping disabled sensor -> wakes sleeper and fires TriggerEnter2D.
    let sleeper = ecs.spawn((
        Position::new(20.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 0.0,
            start_asleep: true,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let gate_sensor = ecs.spawn((
        Position::new(20.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.5, 1.5],
                edge_radius: 0.0,
            },
            is_sensor: true,
            enabled: false,
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    phys.clear_physics_events();

    let sleeper_rb = phys.ecs_sync.body_handle(sleeper.to_bits().get()).unwrap();
    assert!(phys.rigid_body_set.get(sleeper_rb).unwrap().is_sleeping());

    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetColliderEnabled {
            entity_bits: gate_sensor.to_bits().get(),
            enabled: true,
        });
    phys.sync_ecs(&mut ecs, &settings);
    assert!(
        !phys.rigid_body_set.get(sleeper_rb).unwrap().is_sleeping(),
        "re-enabling overlapping collider must wake sleeping body"
    );
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let batch = phys.drain_physics_events();
    assert_eq!(batch.trigger_enter.len(), 1);
    assert!(phys.is_touching(sleeper, gate_sensor));
}

#[test]
fn test_sleep_fixed_stay_teleport_invalidation_neversleep_and_despawn_exit() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::default();

    let floor = spawn_box_body(
        &mut ecs,
        [0.0, -0.5],
        [10.0, 0.5],
        RigidBodyType2D::Fixed,
        false,
        true,
    );
    let player = spawn_box_body(
        &mut ecs,
        [0.0, 0.5],
        [0.5, 0.5],
        RigidBodyType2D::Dynamic,
        false,
        true,
    );
    let poison_sensor = ecs.spawn((
        Position::new(0.0, 0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.5, 1.5],
                edge_radius: 0.0,
            },
            is_sensor: true,
            report_stay_events: true,
            ..Default::default()
        },
    ));
    let quiet_sensor = ecs.spawn((
        Position::new(0.0, 0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.5, 1.5],
                edge_radius: 0.0,
            },
            is_sensor: true,
            report_stay_events: false,
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let player_rb = phys.ecs_sync.body_handle(player.to_bits().get()).unwrap();
    let mut saw_sleep = false;
    for _ in 0..90 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        if phys.rigid_body_set.get(player_rb).unwrap().is_sleeping() {
            saw_sleep = true;
            break;
        }
    }
    assert!(saw_sleep, "player must fall asleep on Fixed floor");
    let pre_sleep_batch = phys.drain_physics_events();
    assert!(
        pre_sleep_batch.collision_exit.is_empty() && pre_sleep_batch.trigger_exit.is_empty(),
        "sleeping on Fixed floor / static sensor must never emit spurious Exit"
    );

    // Step 5 frames while sleeping: NeverSleep sensor keeps emitting TriggerStay2D, quiet emits 0,
    // solid CollisionStay2D pauses cleanly while is_touching stays true.
    let mut poison_stays = 0usize;
    let mut quiet_stays = 0usize;
    let mut solid_stays_while_asleep = 0usize;
    for _ in 0..5 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        let batch = phys.drain_physics_events();
        assert!(batch.collision_exit.is_empty() && batch.trigger_exit.is_empty());
        solid_stays_while_asleep += batch.collision_stay.len();
        for ev in &batch.trigger_stay {
            if ev.0.collider_a == poison_sensor || ev.0.collider_b == poison_sensor {
                poison_stays += 1;
            }
            if ev.0.collider_a == quiet_sensor || ev.0.collider_b == quiet_sensor {
                quiet_stays += 1;
            }
        }
    }
    assert_eq!(
        poison_stays, 5,
        "NeverSleep sensor must keep emitting TriggerStay2D"
    );
    assert_eq!(
        quiet_stays, 0,
        "unsubscribed sensor must emit 0 TriggerStay2D"
    );
    assert_eq!(solid_stays_while_asleep, 0);
    assert!(phys.is_touching(player, floor));
    assert!(phys.is_touching(player, poison_sensor));

    // Wake player slightly and verify CollisionStay2D resumes without re-firing CollisionEnter2D.
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::WakeUp {
        entity_bits: player.to_bits().get(),
    });
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let wake_batch = phys.drain_physics_events();
    assert!(wake_batch.collision_enter.is_empty());
    assert!(!wake_batch.collision_stay.is_empty());

    // Put player back to sleep and teleport the RB-less poison sensor 100 units away -> immediate Exit.
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::Sleep {
        entity_bits: player.to_bits().get(),
    });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::MovePosition {
            entity_bits: poison_sensor.to_bits().get(),
            position: Vec2::new(100.0, 0.5),
        });
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let tp_batch = phys.drain_physics_events();
    assert!(
        tp_batch
            .trigger_exit
            .iter()
            .any(|ev| ev.0.collider_a == poison_sensor || ev.0.collider_b == poison_sensor),
        "teleporting sensor away must emit TriggerExit2D instead of ghost retention"
    );
    assert!(!phys.is_touching(player, poison_sensor));

    // Despawn quiet_sensor while overlapping sleeping player -> must emit TriggerExit2D safely.
    assert!(ecs.despawn(quiet_sensor).is_ok());
    phys.sync_ecs(&mut ecs, &settings);
    let despawn_batch = phys.drain_physics_events();
    assert!(
        despawn_batch
            .trigger_exit
            .iter()
            .any(|ev| ev.0.collider_a == quiet_sensor || ev.0.collider_b == quiet_sensor),
        "despawning overlapping sensor must notify surviving entity via TriggerExit2D"
    );

    let _ = floor;
}

#[test]
fn test_overlap_capsule_unbounded_deterministic_order_and_sensor_modes() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::default();

    let mut solid_ids = Vec::new();
    let mut sensor_ids = Vec::new();
    for i in 0..70_u32 {
        let is_sensor = i % 2 == 1;
        let ent = ecs.spawn((
            Position::new((i as f32) * 0.05 - 1.5, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            Collider2D {
                shape: ColliderShape2D::Circle {
                    radius: 0.25,
                    edge_radius: 0.0,
                },
                is_sensor,
                ..Default::default()
            },
        ));
        if is_sensor {
            sensor_ids.push(ent.to_bits().get());
        } else {
            solid_ids.push(ent.to_bits().get());
        }
    }
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let mut out = Vec::new();
    let total_all = phys.overlap_capsule_2d_into(
        Vec2::new(-3.0, 0.0),
        Vec2::new(3.0, 0.0),
        1.0,
        &ContactFilter2D {
            sensor_mode: Some(QuerySensorMode2D::All),
            ..Default::default()
        },
        &settings,
        &mut out,
    );
    assert_eq!(total_all, 70, "core overlap must not cap at 64");
    assert_eq!(out.len(), 70);
    assert!(
        out.windows(2)
            .all(|w| w[0].collider_entity.to_bits().get() < w[1].collider_entity.to_bits().get())
    );

    let total_solids = phys.overlap_capsule_2d_into(
        Vec2::new(-3.0, 0.0),
        Vec2::new(3.0, 0.0),
        1.0,
        &ContactFilter2D {
            sensor_mode: Some(QuerySensorMode2D::SolidsOnly),
            ..Default::default()
        },
        &settings,
        &mut out,
    );
    assert_eq!(total_solids, solid_ids.len());
    assert!(out.iter().all(|h| !h.is_sensor));

    let total_sensors = phys.overlap_capsule_2d_into(
        Vec2::new(-3.0, 0.0),
        Vec2::new(3.0, 0.0),
        1.0,
        &ContactFilter2D {
            sensor_mode: Some(QuerySensorMode2D::SensorsOnly),
            ..Default::default()
        },
        &settings,
        &mut out,
    );
    assert_eq!(total_sensors, sensor_ids.len());
    assert!(out.iter().all(|h| h.is_sensor));

    // Degenerate p0 == p1 falls back to circle overlap cleanly; NaN/non-positive radius rejected.
    let deg_count = phys.overlap_capsule_2d_into(
        Vec2::ZERO,
        Vec2::ZERO,
        0.5,
        &ContactFilter2D {
            sensor_mode: Some(QuerySensorMode2D::All),
            ..Default::default()
        },
        &settings,
        &mut out,
    );
    assert!(deg_count > 0);
    assert_eq!(
        phys.overlap_capsule_2d_into(
            Vec2::new(f32::NAN, 0.0),
            Vec2::X,
            0.5,
            &ContactFilter2D::default(),
            &settings,
            &mut out,
        ),
        0
    );
    assert_eq!(
        phys.overlap_capsule_2d_into(
            Vec2::ZERO,
            Vec2::X,
            0.0,
            &ContactFilter2D::default(),
            &settings,
            &mut out,
        ),
        0
    );
}

#[test]
fn test_runtime_collider_resize_offset_and_gravity_scale_commands() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    let body = ecs.spawn((
        Position::new(0.0, 5.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 1.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            offset: [0.0, 0.0],
            enabled: true,
            ..Default::default()
        },
    ));
    let bits = body.to_bits().get();
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    // Resize shape and offset collider in place, invert gravity scale, and verify immediate BVH query + simulation.
    let mut resized_shape = ColliderShape2D::Cuboid {
        half_extents: [0.5, 0.5],
        edge_radius: 0.0,
    };
    assert!(resized_shape.resize_planar([4.0, 2.0]));
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetColliderShape {
            entity_bits: bits,
            shape: resized_shape,
            world_scale: Vec2::ONE,
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetColliderPose {
            entity_bits: bits,
            pose: rapier2d::prelude::Pose::from_translation(Vec2::new(2.0, 0.0)),
            has_parent_body: true,
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetGravityScale {
            entity_bits: bits,
            gravity_scale: -2.0,
        });
    phys.sync_ecs(&mut ecs, &settings);

    // Collider is now centered at world x=2.0 with half_width=2.0 -> covers x in [0.0, 4.0], y in [4.0, 6.0].
    let mut out = Vec::new();
    let hits = phys.overlap_point_all_2d_into(
        Vec2::new(3.5, 5.0),
        &ContactFilter2D::default(),
        &settings,
        &mut out,
    );
    assert_eq!(hits, 1);

    // Step world and confirm upward acceleration due to negative gravity_scale.
    let rb_h = phys.ecs_sync.body_handle(bits).unwrap();
    let start_y = phys.rigid_body_set.get(rb_h).unwrap().translation().y;
    for _ in 0..10 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    let end_y = phys.rigid_body_set.get(rb_h).unwrap().translation().y;
    assert!(
        end_y > start_y + 0.1,
        "negative gravity_scale (-2.0) must accelerate body upward: start={start_y}, end={end_y}"
    );

    // Negative cases: NaN gravity_scale, NaN pose, and non-finite scale must safely no-op.
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetGravityScale {
            entity_bits: bits,
            gravity_scale: f32::NAN,
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetColliderPose {
            entity_bits: bits,
            pose: rapier2d::prelude::Pose::from_translation(Vec2::new(f32::NAN, 0.0)),
            has_parent_body: true,
        });
    phys.flush_commands(settings.auto_sync_transforms);
    assert_eq!(phys.rigid_body_set.get(rb_h).unwrap().gravity_scale(), -2.0);
}
