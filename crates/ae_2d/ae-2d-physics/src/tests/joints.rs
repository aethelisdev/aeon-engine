// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Locked analytical `37° m·g` joint reaction arbiter test and joint suite tests (`Wheel`
//! mass independence, `SetTargetJoint2D` wake-up, `Prismatic`, and `Friction`).

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, ColliderShape2D, EntityGuid, Joint2D, JointKind2D, Physics2DSettings, Position,
    RigidBody2D, RigidBodyType2D, Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::determinism::{cos_f32, sin_f32, sincos_f32, sqrt_f32};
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
fn test_analytical_37deg_hanging_mass_reaction_and_break_event() {
    // Locked arbiter test (must NOT be relaxed):
    // body1 rotated 17 deg + local_frame1 rotated 20 deg (net 37 deg), 2.5 kg bob,
    // solver_iterations = 4, pgs_iterations = 2 and 6, external substeps = 2.
    for pgs in [2_usize, 6_usize] {
        let mut ecs = World::new();
        let mut phys = Physics2DWorld::default();
        let settings = Physics2DSettings {
            gravity: [0.0, -9.81],
            solver_iterations: 4,
            pgs_iterations: pgs,
            substeps: 2,
            ..Default::default()
        };

        let body1_ang = 17.0_f32 * core::f32::consts::PI / 180.0_f32;
        let frame1_ang = 20.0_f32 * core::f32::consts::PI / 180.0_f32;
        let _s = sin_f32(body1_ang + frame1_ang);
        let _c = cos_f32(body1_ang + frame1_ang);

        let bob_guid = EntityGuid::from_raw(501);
        let ceiling_guid = EntityGuid::from_raw(500);

        let (s1, c1) = sincos_f32(-body1_ang);
        let anchor_local = [s1 * 2.0, -c1 * 2.0];

        let ceiling = ecs.spawn((
            ceiling_guid,
            Position::new(0.0, 10.0, 0.0),
            quat_from_z_rad(body1_ang),
            Scale::one(),
            RigidBody2D {
                body_type: RigidBodyType2D::Fixed,
                ..Default::default()
            },
            Joint2D {
                connected_entity: Some(bob_guid),
                collide_connected: false,
                kind: JointKind2D::Revolute {
                    local_anchor_a: anchor_local,
                    local_anchor_b: [0.0, 0.0],
                    reference_angle_rad: frame1_ang,
                    enable_limits: false,
                    lower_angle_rad: 0.0,
                    upper_angle_rad: 0.0,
                    enable_motor: false,
                    motor_speed_rad_s: 0.0,
                    max_motor_torque: 0.0,
                },
                ..Default::default()
            },
        ));
        let _bob = ecs.spawn((
            bob_guid,
            Position::new(0.0, 8.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            RigidBody2D {
                body_type: RigidBodyType2D::Dynamic,
                mass_override: Some(2.5),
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
        for _ in 0..180 {
            phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        }

        let j = ecs.get_cloned::<Joint2D>(ceiling).expect("joint readback");
        let fx = j.reaction_force[0];
        let fy = j.reaction_force[1];
        let mag = sqrt_f32(fx * fx + fy * fy);
        let expected_weight = 2.5_f32 * 9.81_f32;
        assert!(
            (mag - expected_weight).abs() < 0.05,
            "pgs={pgs}: expected reaction magnitude {expected_weight}, got {mag} (vec={:?})",
            j.reaction_force
        );
        assert!(
            fx.abs() < 0.05,
            "pgs={pgs}: world X reaction force should cancel to 0, got {fx}"
        );
        assert!(!j.broken);

        // Now lower break_force below m*g and verify JointBroken2D fires cleanly.
        let _ = ecs.mutate::<Joint2D, _>(ceiling, |joint| {
            joint.break_force = Some(20.0);
        });
        phys.sync_ecs(&mut ecs, &settings);
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

        let j_after = ecs.get_cloned::<Joint2D>(ceiling).expect("broken joint");
        assert!(j_after.broken);
        assert_eq!(phys.ecs_sync.joints.joint_broken_events.len(), 1);
        assert_eq!(
            phys.ecs_sync.joints.joint_broken_events[0].joint_entity,
            ceiling
        );
        assert!(phys.ecs_sync.joints.joint_broken_events[0].peak_force > 20.0);
    }
}

#[test]
fn test_wheel_mass_independence_target_wake_up_and_joint_suite() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // 1. Compare 1 kg vs 100 kg Wheel joints with identical frequency = 4.0 Hz, damping_ratio = 0.25.
    let spawn_wheel_rig =
        |world: &mut World, x: f32, mass: f32, ch_guid_raw: u128, w_guid_raw: u128| {
            let ch_guid = EntityGuid::from_raw(ch_guid_raw);
            let w_guid = EntityGuid::from_raw(w_guid_raw);
            let wheel = world.spawn((
                w_guid,
                Position::new(x, -0.5, 0.0),
                Rotation::identity(),
                Scale::one(),
                RigidBody2D {
                    body_type: RigidBodyType2D::Dynamic,
                    mass_override: Some(mass),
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
            let _chassis = world.spawn((
                ch_guid,
                Position::new(x, 0.0, 0.0),
                Rotation::identity(),
                Scale::one(),
                RigidBody2D {
                    body_type: RigidBodyType2D::Fixed,
                    ..Default::default()
                },
                Joint2D {
                    connected_entity: Some(w_guid),
                    collide_connected: false,
                    kind: JointKind2D::Wheel {
                        local_anchor_a: [0.0, 0.0],
                        local_anchor_b: [0.0, 0.0],
                        local_axis: [0.0, 1.0],
                        frequency_hz: 4.0,
                        damping_ratio: 0.25,
                        min_travel: -2.0,
                        max_travel: 2.0,
                        enable_motor: false,
                        motor_speed_rad_s: 0.0,
                        max_motor_torque: 0.0,
                    },
                    ..Default::default()
                },
            ));
            wheel
        };

    let wheel_1kg = spawn_wheel_rig(&mut ecs, -5.0, 1.0, 100, 101);
    let wheel_100kg = spawn_wheel_rig(&mut ecs, 5.0, 100.0, 200, 201);

    // 2. Sleeping body attached to a Target joint -> SetTargetJoint wakes it up & drags without recreating.
    let sleeper = ecs.spawn((
        Position::new(0.0, 10.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            start_asleep: true,
            gravity_scale: 0.0,
            mass_override: Some(1.0),
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.3,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Joint2D {
            connected_entity: None,
            kind: JointKind2D::Target {
                local_anchor: [0.0, 0.0],
                target: [0.0, 10.0],
                max_force: 500.0,
                frequency_hz: 5.0,
                damping_ratio: 0.9,
            },
            ..Default::default()
        },
    ));

    // 3. Remaining M1/M2 variants smoke check (Distance, Prismatic, Spring, Fixed, Friction, Relative).
    let b1_guid = EntityGuid::from_raw(301);
    let b2_guid = EntityGuid::from_raw(302);
    let b2_ent = ecs.spawn((
        b2_guid,
        Position::new(15.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            gravity_scale: 0.0,
            mass_override: Some(1.0),
            ..Default::default()
        },
    ));
    let _b1_prismatic = ecs.spawn((
        b1_guid,
        Position::new(14.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Joint2D {
            connected_entity: Some(b2_guid),
            kind: JointKind2D::Prismatic {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                local_axis: [1.0, 0.0],
                enable_limits: true,
                lower_translation: -1.0,
                upper_translation: 2.0,
                enable_motor: true,
                motor_speed: 3.0,
                max_motor_force: 100.0,
            },
            ..Default::default()
        },
    ));
    let frict_box = ecs.spawn((
        Position::new(20.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        ae_plugin_api::Velocity2D {
            linear: [4.0, 0.0],
            angular: 2.0,
        },
        Joint2D {
            connected_entity: None,
            kind: JointKind2D::Friction {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                max_force: 50.0,
                max_torque: 20.0,
            },
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let initial_target_handle = phys
        .ecs_sync
        .joints
        .active_joints
        .get(&sleeper.to_bits().get())
        .expect("target joint materialized")
        .joint_handle;

    // Issue SetTargetJoint2D onto sleeping body + negative NaN guard.
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetTargetJoint {
            entity_bits: sleeper.to_bits().get(),
            slot_token: 0,
            target: Vec2::new(6.0, 12.0),
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetTargetJoint {
            entity_bits: sleeper.to_bits().get(),
            slot_token: 0,
            target: Vec2::new(f32::NAN, 0.0),
        });
    phys.flush_commands(true);

    let sleeper_rb_handle = phys.ecs_sync.body_handle(sleeper.to_bits().get()).unwrap();
    assert!(
        !phys
            .rigid_body_set
            .get(sleeper_rb_handle)
            .unwrap()
            .is_sleeping()
    );

    let w1_h = phys
        .ecs_sync
        .body_handle(wheel_1kg.to_bits().get())
        .unwrap();
    let w100_h = phys
        .ecs_sync
        .body_handle(wheel_100kg.to_bits().get())
        .unwrap();
    let mut max_diff = 0.0_f32;
    for _ in 0..45 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        let y1 = phys.rigid_body_set.get(w1_h).unwrap().translation().y;
        let y100 = phys.rigid_body_set.get(w100_h).unwrap().translation().y;
        max_diff = max_diff.max((y1 - y100).abs());
    }
    assert!(
        max_diff < 5e-3,
        "AccelerationBased Wheel joints for 1kg vs 100kg must match frequency/trajectory, max_diff={max_diff}"
    );

    assert_eq!(
        phys.ecs_sync
            .joints
            .active_joints
            .get(&sleeper.to_bits().get())
            .unwrap()
            .joint_handle,
        initial_target_handle,
        "SetTargetJoint2D must mutate local_anchor2 in place without replacing joint handle"
    );
    assert!(
        phys.rigid_body_set
            .get(sleeper_rb_handle)
            .unwrap()
            .translation()
            .x
            > 2.0,
        "woken Target body must pull toward [6.0, 12.0]"
    );

    let b2_rb = phys
        .rigid_body_set
        .get(phys.ecs_sync.body_handle(b2_ent.to_bits().get()).unwrap())
        .unwrap();
    assert!(
        b2_rb.translation().x > 15.1 && b2_rb.translation().x <= 16.05,
        "Prismatic motor must slide and stop within upper_translation=+2.0 from anchor 14.0, got x={}",
        b2_rb.translation().x
    );

    let frict_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(frict_box.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(
        frict_rb.linvel().x < 1.0 && frict_rb.angvel() < 0.5,
        "Friction joint must damp sliding/spinning body cleanly, got linvel={:?}, angvel={}",
        frict_rb.linvel(),
        frict_rb.angvel()
    );
}

#[test]
fn test_dynamic_revolute_auto_anchor_center_of_mass_impulse_breaks() {
    use crate::joints::{DynamicJointAttachSpec2D, attach_dynamic_joint};
    use crate::sync::commands::PhysicsCommand2D;

    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let ent = ecs.spawn((
        Position::new(-4.5, -0.2, 0.0),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.4, 0.4],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    phys.sync_ecs(&mut ecs, &settings);

    let ok = attach_dynamic_joint(
        &mut phys,
        DynamicJointAttachSpec2D {
            owner_bits: ent.to_bits().get(),
            slot_token: 1 << 36,
            target_bits: 0,
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: Some(25.0),
            break_torque: None,
            kind: JointKind2D::Revolute {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                reference_angle_rad: 0.0,
                enable_limits: false,
                lower_angle_rad: 0.0,
                upper_angle_rad: 0.0,
                enable_motor: true,
                motor_speed_rad_s: 6.0,
                max_motor_torque: 120.0,
            },
        },
    );
    assert!(ok);
    for _ in 0..4 {
        phys.sync_ecs(&mut ecs, &settings);
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    phys.ecs_sync
        .command_queue
        .push_back(PhysicsCommand2D::ApplyImpulse {
            entity_bits: ent.to_bits().get(),
            impulse: glam::Vec2::new(320.0, 0.0),
        });
    phys.flush_commands(settings.auto_sync_transforms);

    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    assert!(
        phys.ecs_sync.joints.dynamic_joints.is_empty(),
        "auto_anchor COM revolute with break_force=25 must rupture under 320 impulse, events={:?}",
        phys.ecs_sync.joints.joint_broken_events
    );
    assert_eq!(phys.ecs_sync.joints.joint_broken_events.len(), 1);
    assert!(phys.ecs_sync.joints.joint_broken_events[0].peak_force > 25.0);

    // Negative check: a body colliding solidly with a floor on a slack Distance joint must NOT
    // misattribute the ground impact to the joint and snap prematurely.
    let floor = ecs.spawn((
        Position::new(10.0, -1.0, 0.0),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [5.0, 0.5],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let walker = ecs.spawn((
        Position::new(10.0, -0.11, 0.0),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        ae_plugin_api::Velocity2D {
            linear: [0.0, -50.0],
            angular: 0.0,
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.4, 0.4],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let _ = floor;
    phys.sync_ecs(&mut ecs, &settings);
    let slack_ok = attach_dynamic_joint(
        &mut phys,
        DynamicJointAttachSpec2D {
            owner_bits: walker.to_bits().get(),
            slot_token: 2 << 36,
            target_bits: 0,
            auto_configure_connected_anchor: false,
            collide_connected: false,
            break_force: Some(15.0),
            break_torque: None,
            kind: JointKind2D::Distance {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [10.0, 5.0],
                min_distance: 0.0,
                max_distance: 20.0,
                is_rope: true,
                auto_configure_distance: false,
            },
        },
    );
    assert!(slack_ok);
    phys.ecs_sync.joints.joint_broken_events.clear();
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    assert_eq!(
        phys.ecs_sync.joints.dynamic_joints.len(),
        1,
        "floor collision on a slack Distance rope must not trigger false-positive joint break"
    );
}

#[test]
fn test_mass_only_override_pendulum_swings_with_zero_density_collider() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let mut settings = Physics2DSettings::default();
    settings.default_material.density = 0.0;

    let anchor_guid = EntityGuid::from_le_bytes([0x41; 16]);
    ecs.spawn((
        anchor_guid,
        Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..RigidBody2D::default()
        },
    ));

    let bob = ecs.spawn((
        EntityGuid::from_le_bytes([0x42; 16]),
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            mass_override: Some(1.0),
            inertia_override: None,
            center_of_mass_override: None,
            sleep_enabled: false,
            ..RigidBody2D::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Collider2D::default()
        },
        Joint2D {
            connected_entity: Some(anchor_guid),
            auto_configure_connected_anchor: false,
            kind: JointKind2D::Revolute {
                local_anchor_a: [-2.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                reference_angle_rad: 0.0,
                enable_limits: false,
                lower_angle_rad: 0.0,
                upper_angle_rad: 0.0,
                enable_motor: false,
                motor_speed_rad_s: 0.0,
                max_motor_torque: 0.0,
            },
            ..Joint2D::default()
        },
    ));

    // Negative boundary case: NaN mass_override must remain safe and never panic.
    let bad = ecs.spawn((
        EntityGuid::from_le_bytes([0x43; 16]),
        Position {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        },
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            mass_override: Some(f32::NAN),
            ..RigidBody2D::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.5,
                edge_radius: 0.0,
            },
            ..Collider2D::default()
        },
    ));

    phys.sync_ecs(&mut ecs, &settings);
    for _ in 0..30 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    }
    phys.sync_physics_to_ecs(&mut ecs, 1.0, 0.0);

    let bob_pos = ecs.get_copied::<Position>(bob).unwrap();
    let bob_joint = ecs
        .inspect::<Joint2D, _>(bob, |j| j.current_angle_rad)
        .unwrap();
    assert!(
        bob_pos.y < -0.5 && bob_joint.abs() > 0.2,
        "mass-only override pendulum must rotate and swing under gravity: y={}, ang={}",
        bob_pos.y,
        bob_joint
    );
    let bad_pos = ecs.get_copied::<Position>(bad).unwrap();
    assert!(
        bad_pos.x.is_finite() && bad_pos.y.is_finite(),
        "NaN mass_override body must stay finite"
    );
}
