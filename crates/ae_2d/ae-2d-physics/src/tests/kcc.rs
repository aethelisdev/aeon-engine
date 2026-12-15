// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Kinematic character controller tests: rotating platform `Δθ` rigid carry (`libm`), dynamic body push,
//! ceiling corner correction vs `ceiling_blocked`, coyote `time_since_grounded`, and drop-through.

use ae_ecs::World;
use ae_plugin_api::{
    CharacterController2D, Collider2D, ColliderShape2D, Effector2D, EffectorKind2D,
    Physics2DSettings, Position, RigidBody2D, RigidBodyType2D, Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::determinism::sincos_f32;
use crate::{Physics2DWorld, PhysicsCommand2D};

#[test]
fn test_kcc_rotating_platform_carry_coyote_time_and_drop_through() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // Wide kinematic platform at origin rotated dynamically during test.
    let platform = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::KinematicPosition,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [5.0, 0.25],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    // Character standing off-center at x = 2.0 on top of the platform (half_h 0.45 + radius 0.3 + half_plat 0.25 + skin 0.02 = 1.02).
    let player = ecs.spawn((
        Position::new(2.0, 1.02, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.45,
            radius: 0.3,
            snap_to_ground: 0.25,
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

    // Frame 1 establishes grounded reference on `platform`.
    let out1 = phys.move_character_2d(&mut ecs, player, Vec2::new(0.0, -0.02), 1.0 / 60.0);
    assert!(out1.is_grounded);
    assert_eq!(out1.time_since_grounded, 0.0);
    assert_eq!(out1.ground_entity_bits, Some(platform.to_bits().get()));

    // Rotate & translate platform: Δpos = (0.4, 0.2), Δθ = 0.15 rad.
    let delta_pos = Vec2::new(0.4, 0.2);
    let delta_angle = 0.15_f32;
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::MovePose {
        entity_bits: platform.to_bits().get(),
        position: delta_pos,
        angle_rad: delta_angle,
    });
    phys.sync_ecs(&mut ecs, &settings);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);

    let pre_pos = ecs.get_copied::<Position>(player).unwrap();
    let rel = Vec2::new(pre_pos.x, pre_pos.y);
    let (s, c) = sincos_f32(delta_angle);
    let expected_carried = delta_pos + Vec2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y);

    let out2 = phys.move_character_2d(&mut ecs, player, Vec2::new(0.0, -0.02), 1.0 / 60.0);
    assert!(out2.is_grounded);
    let after_carry_delta = out2.platform_carry_delta - (expected_carried - rel);
    assert!(
        after_carry_delta.length() < 1e-4,
        "rotating platform Δθ carry delta must match exact arc: diff={after_carry_delta:?}"
    );

    // Walk far off platform into open air -> time_since_grounded increments monotonically.
    let _ = phys.move_character_2d(&mut ecs, player, Vec2::new(20.0, 10.0), 0.05);
    let air_out1 = phys.move_character_2d(&mut ecs, player, Vec2::new(0.0, 0.1), 0.05);
    assert!(!air_out1.is_grounded);
    let air_out2 = phys.move_character_2d(&mut ecs, player, Vec2::new(0.0, 0.1), 0.05);
    assert!(!air_out2.is_grounded);
    assert!(air_out2.time_since_grounded > air_out1.time_since_grounded);
}

#[test]
fn test_kcc_corner_correction_ceiling_blocked_push_and_oneway_drop_through() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // Ceiling block covering x in [0.0, 4.0], y in [2.0, 3.0].
    let _ceiling = ecs.spawn((
        Position::new(2.0, 2.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [2.0, 0.5],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    // Dynamic pushable crate at x = 8.0, y = 0.0.
    let crate_ent = ecs.spawn((
        Position::new(8.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    // One-way platform at (20.0, 0.0).
    let _oneway = ecs.spawn((
        Position::new(20.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [3.0, 0.25],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            kind: EffectorKind2D::PlatformOneWay {
                surface_arc_deg: 180.0,
                rotational_offset_deg: 0.0,
                allow_drop_through: true,
                penetration_skin: 0.02,
                use_side_friction: true,
                use_side_bounce: false,
                use_one_way_grouping: true,
            },
            ..Default::default()
        },
    ));

    // Character A slightly overlapping left ceiling corner x = -0.22 (corner margin ~0.08 < 0.2).
    let jumper_corner = ecs.spawn((
        Position::new(-0.22, 1.15, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.45,
            radius: 0.3,
            corner_correction_distance: 0.2,
            ..Default::default()
        },
    ));
    // Character B centered squarely under ceiling x = 2.0.
    let jumper_blocked = ecs.spawn((
        Position::new(2.0, 1.15, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.45,
            radius: 0.3,
            corner_correction_distance: 0.2,
            ..Default::default()
        },
    ));
    // Character C pushing right into `crate_ent`.
    let pusher = ecs.spawn((
        Position::new(7.1, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.45,
            radius: 0.3,
            push_dynamic_bodies: true,
            push_mass: 80.0,
            ..Default::default()
        },
    ));
    // Character D standing on one-way platform with active drop_through_timer.
    let dropper = ecs.spawn((
        Position::new(20.0, 1.02, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.45,
            radius: 0.3,
            drop_through_timer: 0.25,
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let corner_out =
        phys.move_character_2d(&mut ecs, jumper_corner, Vec2::new(0.0, 0.4), 1.0 / 60.0);
    assert!(!corner_out.ceiling_blocked);
    assert!(
        corner_out.applied_translation.x < -0.05 && corner_out.applied_translation.y > 0.35,
        "corner correction must nudge left and finish upward jump: {corner_out:?}"
    );

    let blocked_out =
        phys.move_character_2d(&mut ecs, jumper_blocked, Vec2::new(0.0, 0.4), 1.0 / 60.0);
    assert!(blocked_out.ceiling_blocked);

    let _ = phys.move_character_2d(&mut ecs, pusher, Vec2::new(0.3, 0.0), 1.0 / 60.0);
    phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
    let crate_rb = phys
        .rigid_body_set
        .get(
            phys.ecs_sync
                .body_handle(crate_ent.to_bits().get())
                .unwrap(),
        )
        .unwrap();
    assert!(crate_rb.linvel().x > 0.1 || crate_rb.translation().x > 8.01);

    let drop_out = phys.move_character_2d(&mut ecs, dropper, Vec2::new(0.0, -0.5), 1.0 / 60.0);
    assert!(!drop_out.is_grounded);
    assert!(drop_out.applied_translation.y < -0.45);

    // Negative boundary checks: NaN desired translation & negative dt safely no-op.
    let bad = phys.move_character_2d(&mut ecs, dropper, Vec2::new(f32::NAN, 0.0), 1.0 / 60.0);
    assert_eq!(bad.applied_translation, Vec2::ZERO);
    let bad_dt = phys.move_character_2d(&mut ecs, dropper, Vec2::X, -1.0);
    assert_eq!(bad_dt.applied_translation, Vec2::ZERO);
}
