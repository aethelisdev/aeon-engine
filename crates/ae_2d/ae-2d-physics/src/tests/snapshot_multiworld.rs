// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Full-world snapshot tests: bit-exact `postcard` full-world snapshot/restore arbiter test (`KCC` coyote,
//! `drop_through`, sleeping body, `pending_joints`, active joint across `60+60` steps), determinism
//! profile mismatch rejection, `200 m/s` CCD anti-tunneling, `PhysicsWorld2DSet`, and trajectory prediction.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    CharacterController2D, Collider2D, ColliderShape2D, Effector2D, EffectorKind2D, EntityGuid,
    Joint2D, JointKind2D, Physics2DSettings, PhysicsSimulationMode2D, Position, RigidBody2D,
    RigidBodyType2D, Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::determinism::{DeterminismProfile2D, build_determinism_profile};
use crate::snapshot::{PhysicsWorldSnapshot2D, Snapshot2DError};
use crate::{
    Physics2DWorld, PhysicsCommand2D, PhysicsWorld2DId, PhysicsWorld2DSet,
    TrajectoryPredictConfig2D,
};

fn build_seeded_ecs_scene(
    ecs: &mut World,
    delayed_target_guid: EntityGuid,
) -> (Entity, Entity, Entity, Entity) {
    // 1. Wide static deck with PlatformOneWay (half_extents [10, 0.25] at y = 0.0).
    let _platform = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [10.0, 0.25],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
        Effector2D {
            kind: EffectorKind2D::PlatformOneWay {
                surface_arc_deg: 160.0,
                rotational_offset_deg: 0.0,
                allow_drop_through: true,
                penetration_skin: 0.03,
                use_side_friction: true,
                use_side_bounce: false,
                use_one_way_grouping: true,
            },
            ..Default::default()
        },
    ));

    // 2. Active pendulum joint (fixed pivot + swinging dynamic bob with mirrored Scale(-1, 1)).
    let bob_guid = EntityGuid::from_raw(0x1111_2222);
    let bob = ecs.spawn((
        bob_guid,
        Position::new(5.5, 4.0, 0.0),
        Rotation::identity(),
        Scale::new(-1.0, 1.0, 1.0),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.35,
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
    ));
    let _pivot = ecs.spawn((
        EntityGuid::from_raw(0x1111_2223),
        Position::new(4.0, 4.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Joint2D {
            connected_entity: Some(bob_guid),
            collide_connected: false,
            kind: JointKind2D::Revolute {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [-1.5, 0.0],
                reference_angle_rad: 0.0,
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

    // 3. Sleeping body (must remain bit-identically asleep across snapshot/restore).
    let sleeper = ecs.spawn((
        Position::new(-5.0, 3.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            start_asleep: true,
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

    // 4. Deferred pending_joints owner waiting for `delayed_target_guid` to spawn post-restore.
    let waiter = ecs.spawn((
        EntityGuid::from_raw(0x3333_4444),
        Position::new(-3.0, 5.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Joint2D {
            connected_entity: Some(delayed_target_guid),
            collide_connected: false,
            kind: JointKind2D::Spring {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                rest_length: 1.0,
                frequency_hz: 3.0,
                damping_ratio: 0.4,
                auto_configure_distance: false,
            },
            ..Default::default()
        },
    ));

    // 5. KCC character with coyote timer & active drop-through.
    let player = ecs.spawn((
        Position::new(15.0, 2.5, 0.0),
        Rotation::identity(),
        Scale::one(),
        CharacterController2D {
            half_height: 0.4,
            radius: 0.25,
            drop_through_timer: 0.5,
            ..Default::default()
        },
    ));

    update_hierarchy_transforms(ecs);
    (bob, sleeper, waiter, player)
}

fn copy_dynamic_ecs_state(src: &World, dst: &mut World, entities: &[Entity]) {
    for &ent in entities {
        if let Ok(pos) = src.get_copied::<Position>(ent) {
            let _ = dst.insert_one(ent, pos);
        }
        if let Ok(rot) = src.get_copied::<Rotation>(ent) {
            let _ = dst.insert_one(ent, rot);
        }
        if let Ok(gt) = src.get_copied::<ae_plugin_api::GlobalTransform>(ent) {
            let _ = dst.insert_one(ent, gt);
        }
        if let Ok(kcc) = src.get_copied::<CharacterController2D>(ent) {
            let _ = dst.insert_one(ent, kcc);
        }
        if let Ok(joint) = src.inspect::<Joint2D, _>(ent, Clone::clone) {
            let _ = dst.insert_one(ent, joint);
        }
    }
}

fn world_state_bit_digest(world: &Physics2DWorld, player_kcc: &CharacterController2D) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: [u8; 4]| {
        for b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };

    for (bits, &handle) in &world.ecs_sync.entity_to_body {
        mix((*bits as u32).to_le_bytes());
        mix(((*bits >> 32) as u32).to_le_bytes());
        if let Some(rb) = world.rigid_body_set.get(handle) {
            let pos = rb.translation();
            let ang = rb.rotation().angle();
            let lv = rb.linvel();
            let av = rb.angvel();
            for v in [
                pos.x.to_bits(),
                pos.y.to_bits(),
                ang.to_bits(),
                lv.x.to_bits(),
                lv.y.to_bits(),
                av.to_bits(),
                u32::from(rb.is_sleeping()),
            ] {
                mix(v.to_le_bytes());
            }
        }
    }
    for (bits, rec) in &world.ecs_sync.joints.active_joints {
        mix((*bits as u32).to_le_bytes());
        if let Some(j) = world.impulse_joint_set.get(rec.joint_handle) {
            for v in j.impulses.to_array() {
                mix(v.to_bits().to_le_bytes());
            }
        }
    }
    for (raw, rem) in &world.hooks.drop_through_colliders {
        mix(raw.0.to_le_bytes());
        mix(raw.1.to_le_bytes());
        mix(rem.to_bits().to_le_bytes());
    }
    for (k, v) in &world.ecs_sync.pending_joints {
        mix((*k as u32).to_le_bytes());
        mix((v.target_guid.as_u128() as u32).to_le_bytes());
    }
    mix(player_kcc.time_since_grounded.to_bits().to_le_bytes());
    mix(player_kcc.drop_through_timer.to_bits().to_le_bytes());
    mix(u32::from(player_kcc.is_grounded).to_le_bytes());
    hash
}

#[test]
fn test_locked_full_snapshot_restore_bit_exact_60_step_arbiter() {
    let settings = Physics2DSettings::default();
    let dt = 1.0_f32 / 60.0_f32;
    let delayed_guid = EntityGuid::from_raw(0x9999_8888);

    let mut orig_ecs = World::new();
    let (bob, sleeper, waiter, player) = build_seeded_ecs_scene(&mut orig_ecs, delayed_guid);
    let mut clone_ecs = World::new();
    let _ = build_seeded_ecs_scene(&mut clone_ecs, delayed_guid);

    let mut orig_phys = Physics2DWorld::default();
    orig_phys.sync_ecs(&mut orig_ecs, &settings);
    orig_phys
        .ecs_sync
        .enqueue_command(PhysicsCommand2D::SetDropThrough {
            entity_bits: bob.to_bits().get(),
            duration_secs: 0.75,
        });

    // Warm up 15 frames prior to snapshot.
    for _ in 0..15 {
        orig_phys.sync_ecs(&mut orig_ecs, &settings);
        let _ = orig_phys.move_character_2d(&mut orig_ecs, player, Vec2::new(0.05, -0.05), dt);
        orig_phys.step_ecs(&mut orig_ecs, &settings, dt);
        orig_phys.sync_physics_to_ecs(&mut orig_ecs, 1.0, 0.0);
    }
    assert!(
        orig_phys
            .ecs_sync
            .pending_joints
            .contains_key(&waiter.to_bits().get())
    );
    assert!(
        orig_phys
            .rigid_body_set
            .get(
                orig_phys
                    .ecs_sync
                    .body_handle(sleeper.to_bits().get())
                    .unwrap()
            )
            .unwrap()
            .is_sleeping()
    );

    // Capture full snapshot (Rapier + engine tables) and copy step-15 ECS state into clone_ecs.
    let snap_bytes = orig_phys.capture_snapshot().expect("capture snapshot");
    copy_dynamic_ecs_state(&orig_ecs, &mut clone_ecs, &[bob, sleeper, waiter, player]);
    let mut restored_phys =
        Physics2DWorld::restore_snapshot(&snap_bytes).expect("restore snapshot");

    // Step both worlds 60 steps forward, spawning the pending_joints target at step 30.
    let step_branch = |ecs: &mut World, phys: &mut Physics2DWorld, step_i: u32| {
        if step_i == 30 {
            let _delayed = ecs.spawn((
                delayed_guid,
                Position::new(-3.0, 3.0, 0.0),
                Rotation::identity(),
                Scale::one(),
                RigidBody2D {
                    body_type: RigidBodyType2D::Dynamic,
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
            update_hierarchy_transforms(ecs);
        }
        phys.sync_ecs(ecs, &settings);
        let _ = phys.move_character_2d(ecs, player, Vec2::new(0.05, -0.05), dt);
        phys.step_ecs(ecs, &settings, dt);
        phys.sync_physics_to_ecs(ecs, 1.0, 0.0);
    };

    for i in 0..60 {
        step_branch(&mut orig_ecs, &mut orig_phys, i);
        step_branch(&mut clone_ecs, &mut restored_phys, i);
    }

    assert_eq!(orig_phys.ecs_sync.teleport_count, 0);
    assert_eq!(restored_phys.ecs_sync.teleport_count, 0);
    assert!(orig_phys.ecs_sync.pending_joints.is_empty());
    assert!(restored_phys.ecs_sync.pending_joints.is_empty());
    assert!(
        restored_phys
            .ecs_sync
            .joints
            .active_joints
            .contains_key(&waiter.to_bits().get())
    );

    let kcc_orig = orig_ecs
        .get_copied::<CharacterController2D>(player)
        .unwrap();
    let kcc_rest = clone_ecs
        .get_copied::<CharacterController2D>(player)
        .unwrap();
    assert_eq!(
        world_state_bit_digest(&orig_phys, &kcc_orig),
        world_state_bit_digest(&restored_phys, &kcc_rest),
        "restored world must stay 100% bit-exact after 60 additional ECS + KCC + joint steps"
    );
}

#[test]
fn test_snapshot_rejects_profile_mismatch_and_corrupt_bytes() {
    let phys = Physics2DWorld::default();
    let raw = phys.capture_snapshot().expect("capture");
    let mut decoded: PhysicsWorldSnapshot2D = postcard::from_bytes(&raw).expect("decode");
    let current_profile = build_determinism_profile();
    decoded.rapier.profile = match current_profile {
        DeterminismProfile2D::Strict => DeterminismProfile2D::Fast,
        DeterminismProfile2D::Fast => DeterminismProfile2D::Strict,
    };
    let mismatched = postcard::to_allocvec(&decoded).expect("re-encode");
    assert!(matches!(
        Physics2DWorld::restore_snapshot(&mismatched),
        Err(Snapshot2DError::ProfileMismatch { .. })
    ));
    assert!(matches!(
        Physics2DWorld::restore_snapshot(&[0xff, 0x00, 0xaa]),
        Err(Snapshot2DError::Encode(_))
    ));
}

#[test]
fn test_200mps_ccd_prevents_tunneling_through_thin_wall() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings {
        gravity: [0.0, 0.0],
        max_ccd_substeps: 2,
        ..Default::default()
    };

    // Thin 0.05-wide wall centered at x = 10.0.
    let wall = ecs.spawn((
        Position::new(10.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.025, 5.0],
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
    ));
    // High-speed 200 m/s projectile moving +3.333 units/step with CCD enabled.
    let bullet = ecs.spawn((
        Position::new(5.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ccd_enabled: true,
            gravity_scale: 0.0,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.1,
                edge_radius: 0.0,
            },
            report_collision_events: true,
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetVelocity {
            entity_bits: bullet.to_bits().get(),
            linear: Vec2::new(200.0, 0.0),
            angular: 0.0,
        });
    phys.sync_ecs(&mut ecs, &settings);

    let mut hit_wall = false;
    for _ in 0..10 {
        phys.step_ecs(&mut ecs, &settings, 1.0 / 60.0);
        let batch = phys.drain_physics_events();
        if batch
            .collision_enter
            .iter()
            .any(|e| e.0.collider_a == wall || e.0.collider_b == wall)
        {
            hit_wall = true;
        }
        let pos = phys
            .rigid_body_set
            .get(phys.ecs_sync.body_handle(bullet.to_bits().get()).unwrap())
            .unwrap()
            .translation();
        assert!(
            pos.x <= 10.05,
            "CCD bullet must never tunnel past x=10.025 wall, got x={}",
            pos.x
        );
    }
    assert!(
        hit_wall,
        "CCD bullet must report CollisionEnter2D on impact"
    );
}

#[test]
fn test_multiworld_set_max_steps_cap_manual_mode_and_predict_trajectory() {
    let mut ecs = World::new();
    let settings = Physics2DSettings {
        substeps: 2,
        max_steps_per_frame: 2,
        ..Default::default()
    };
    let mut set = PhysicsWorld2DSet::new(Vec2::new(0.0, -9.81));
    let preview_id = PhysicsWorld2DId(1);
    set.ensure_world(preview_id, Vec2::new(0.0, 9.81));
    assert!(!set.remove_world(PhysicsWorld2DId::MAIN));
    assert_eq!(set.world_ids().count(), 2);

    // Spawn falling body in preview world (inverted +9.81 gravity).
    let up_orb = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Circle {
                radius: 0.2,
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    let _wall = ecs.spawn((
        Position::new(8.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 5.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    // Huge frame_dt = 0.5 with fixed_dt = 1/60 must be capped by max_steps_per_frame = 2.
    let outcome = set.step_fixed_accumulated(preview_id, &mut ecs, &settings, 0.5, 1.0 / 60.0);
    assert_eq!(outcome.steps_executed, 2);
    assert!(outcome.capped_by_max_steps);
    assert!(set.main().ecs_sync.entity_to_body.is_empty());

    // ScriptManual skips automatic accumulation and steps only on explicit step_manual.
    let manual_settings = Physics2DSettings {
        simulation_mode: PhysicsSimulationMode2D::ScriptManual,
        ..settings.clone()
    };
    let skipped =
        set.step_fixed_accumulated(preview_id, &mut ecs, &manual_settings, 0.1, 1.0 / 60.0);
    assert_eq!(skipped.steps_executed, 0);
    assert!(set.step_manual(preview_id, &mut ecs, &manual_settings, 1.0 / 60.0));

    // Side-effect-free trajectory prediction against preview world.
    let body_count_before = set.world(preview_id).unwrap().rigid_body_set.len();
    let cfg = TrajectoryPredictConfig2D {
        origin: Vec2::new(2.0, 0.0),
        initial_velocity: Vec2::new(30.0, 0.0),
        steps: 40,
        stop_on_impact: true,
        exclude_entity: Some(up_orb),
        ..Default::default()
    };
    let traj = set
        .world(preview_id)
        .unwrap()
        .predict_trajectory_2d(&cfg, &settings);
    assert_eq!(
        set.world(preview_id).unwrap().rigid_body_set.len(),
        body_count_before
    );
    assert!(traj.points.len() >= 2);
    assert!(
        traj.first_impact
            .is_some_and(|h| h.collider_entity == _wall),
        "predicted projectile must detect impact against wall"
    );

    // Negative trajectory & world removal checks.
    let bad_traj = set
        .world(preview_id)
        .unwrap()
        .predict_trajectory_2d(&TrajectoryPredictConfig2D { steps: 0, ..cfg }, &settings);
    assert!(bad_traj.points.is_empty());
    assert!(set.remove_world(preview_id));
}
