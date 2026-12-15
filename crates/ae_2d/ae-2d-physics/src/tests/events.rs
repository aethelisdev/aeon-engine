// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Phase 5 event pipeline tests: opt-in collision gating, dual-sided parent/child manifold
//! emission (`Enter`/`Stay`/`Exit`, `ContactForce2D`), Spike-2 one-way event suppression,
//! sensor trigger lifecycle, `is_touching`/`get_contacts_2d`, and deterministic sorting.

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, ColliderShape2D, CollisionEnter2D, DynamicEventBus, Effector2D, EffectorKind2D,
    Parent, Physics2DSettings, Position, RigidBody2D, RigidBodyType2D, Rotation, Scale,
    TriggerEnter2D, TriggerExit2D, TriggerStay2D,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::{ContactFilter2D, Physics2DWorld, PhysicsCommand2D};

#[test]
fn test_opt_in_collision_events_dual_sided_child_manifold_and_exit() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // Body-less static floor with opt-in disabled.
    let floor = ecs.spawn((
        Position::new(0.0, -1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [10.0, 0.5],
                edge_radius: 0.0,
            },
            report_collision_events: false,
            ..Default::default()
        },
    ));
    // Parent body + un-opted child collide silently first.
    let parent_body = ecs.spawn((
        Position::new(0.0, 0.55, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
    ));
    let child_col = ecs.spawn((
        Parent(parent_body),
        Position::new(0.0, -0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            report_collision_events: false,
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    for _ in 0..10 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    let quiet_batch = phys.drain_physics_events();
    assert!(
        quiet_batch.collision_enter.is_empty()
            && quiet_batch.collision_stay.is_empty()
            && quiet_batch.collision_exit.is_empty()
            && quiet_batch.contact_forces.is_empty(),
        "collision events must remain completely silent when neither collider opts in"
    );

    // Enable report_collision_events + force threshold on child_col and drop a fresh box above.
    let _ = ecs.mutate::<Collider2D, _>(child_col, |c| {
        c.report_collision_events = true;
        c.report_stay_events = true;
        c.contact_force_threshold = 0.5;
    });
    let _ = ecs.mutate::<Position, _>(parent_body, |p| p.y = 0.8);
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.clear_physics_events();

    let mut saw_enter = false;
    let mut saw_stay = false;
    let mut saw_force = false;
    for _ in 0..25 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        let batch = phys.drain_physics_events();
        if let Some(enter) = batch.collision_enter.first() {
            saw_enter = true;
            assert!(!enter.0.contacts().is_empty() && enter.0.contacts().len() <= 2);
            let pair_matches = (enter.0.collider_a == child_col
                && enter.0.body_a == Some(parent_body)
                && enter.0.collider_b == floor
                && enter.0.body_b.is_none())
                || (enter.0.collider_a == floor
                    && enter.0.body_a.is_none()
                    && enter.0.collider_b == child_col
                    && enter.0.body_b == Some(parent_body));
            assert!(pair_matches, "must carry both child collider & parent body");
        }
        if !batch.collision_stay.is_empty() {
            saw_stay = true;
        }
        if !batch.contact_forces.is_empty() {
            saw_force = true;
        }
    }
    assert!(saw_enter && saw_stay && saw_force);
    assert!(phys.is_touching(child_col, floor));

    let contacts = phys.get_contacts_2d(child_col, &ContactFilter2D::default(), &settings);
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].other_collider_entity, floor);
    assert!(contacts[0].contact_count >= 1);

    // Move parent far above floor -> verifies CollisionExit2D on separation.
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::MovePose {
        entity_bits: parent_body.to_bits().get(),
        position: Vec2::new(0.0, 20.0),
        angle_rad: 0.0,
    });
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let mut bus = DynamicEventBus::new();
    phys.drain_physics_events_to_bus(&mut bus);
    assert_eq!(
        bus.inspect_events::<CollisionEnter2D>()
            .map_or(0, |q| q.len()),
        0
    );
    let exits = phys.ecs_sync.events.active_solid_contacts.len();
    assert_eq!(exits, 0);
    // Exit was forwarded into `bus` cleanly.
    let bus_exits = bus
        .receive::<ae_plugin_api::CollisionExit2D>()
        .expect("CollisionExit2D queue");
    assert_eq!(bus_exits.len(), 1);
}

#[test]
fn test_spike2_one_way_pass_through_suppresses_events_and_triggers_lifecycle() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // Tilted 15-deg one-way platform with opt-in collision events enabled.
    let _platform = ecs.spawn((
        Position::new(0.0, 2.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [3.0, 0.25],
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
        Effector2D {
            kind: EffectorKind2D::PlatformOneWay {
                surface_arc_deg: 160.0,
                rotational_offset_deg: 0.0,
                allow_drop_through: true,
                penetration_skin: 0.05,
                use_side_friction: true,
                use_side_bounce: false,
                use_one_way_grouping: true,
            },
            ..Default::default()
        },
    ));
    // Jumper launched from below upward through the one-way platform.
    let jumper = ecs.spawn((
        Position::new(0.0, 0.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.3,
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
    ));
    // Standalone sensor zone at x = 10.0 to verify TriggerEnter/Stay/Exit.
    let _zone = ecs.spawn((
        Position::new(10.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.0, 1.0],
                edge_radius: 0.0,
            },
            is_sensor: true,
            report_stay_events: true,
            ..Default::default()
        },
    ));
    let visitor = ecs.spawn((
        Position::new(10.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::KinematicPosition,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.3,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetVelocity {
            entity_bits: jumper.to_bits().get(),
            linear: Vec2::new(0.0, 12.0),
            angular: 0.0,
        });
    phys.sync_ecs(&mut ecs, &settings);

    for _ in 0..20 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    let mut bus = DynamicEventBus::new();
    phys.drain_physics_events_to_bus(&mut bus);

    assert_eq!(
        bus.inspect_events::<CollisionEnter2D>()
            .map_or(0, |q| q.len()),
        0,
        "upward pass-through on PlatformOneWay must suppress CollisionEnter2D"
    );
    assert_eq!(
        bus.inspect_events::<TriggerEnter2D>()
            .map_or(0, |q| q.len()),
        1
    );
    assert!(bus.inspect_events::<TriggerStay2D>().map_or(0, |q| q.len()) >= 1);

    // Move visitor out of sensor zone -> verifies TriggerExit2D.
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::MovePose {
        entity_bits: visitor.to_bits().get(),
        position: Vec2::new(20.0, 0.0),
        angle_rad: 0.0,
    });
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    // KinematicPosition advances during step 1; step 2 updates narrow_phase separation.
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let mut bus2 = DynamicEventBus::new();
    phys.drain_physics_events_to_bus(&mut bus2);
    assert_eq!(
        bus2.inspect_events::<TriggerExit2D>()
            .map_or(0, |q| q.len()),
        1
    );
}
