// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive Phase 1 dynamic multi-joint tests: 60-bit slot tokens, dual-body waking,
//! motor/target updates, same-tick flush ordering, ruptures, despawn cleanup, and snapshots.

use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, Joint2D, JointKind2D, Physics2DSettings, Position, RigidBody2D, RigidBodyType2D,
    Rotation, Scale,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::{
    MAX_DYNAMIC_JOINT_EPOCH, MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ, Physics2DWorld,
    PhysicsCommand2D, next_dynamic_joint_epoch, pack_dynamic_joint_token,
};

#[test]
fn test_dynamic_joints_60bit_tokens_wake_motors_ruptures_and_snapshot_restore() {
    assert_eq!(pack_dynamic_joint_token(0, 0, 0), None);
    assert_eq!(
        pack_dynamic_joint_token(MAX_DYNAMIC_JOINT_EPOCH + 1, 0, 0),
        None
    );
    assert_eq!(
        pack_dynamic_joint_token(1, MAX_DYNAMIC_JOINT_LANE + 1, 0),
        None
    );
    assert_eq!(
        pack_dynamic_joint_token(1, 0, MAX_DYNAMIC_JOINT_SEQ + 1),
        None
    );
    assert_eq!(next_dynamic_joint_epoch(MAX_DYNAMIC_JOINT_EPOCH), (1, true));

    let tok_max = pack_dynamic_joint_token(
        MAX_DYNAMIC_JOINT_EPOCH,
        MAX_DYNAMIC_JOINT_LANE,
        MAX_DYNAMIC_JOINT_SEQ,
    )
    .expect("max 60-bit bounds must succeed");
    assert!(tok_max > 0 && tok_max < (1_u64 << 60));

    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::default();

    let anchor_body = ecs.spawn((
        Position::new(0.0, 5.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
    ));
    let sleeper_a = ecs.spawn((
        Position::new(0.0, 3.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            start_asleep: true,
            ..Default::default()
        },
        Collider2D::default(),
    ));
    let sleeper_b = ecs.spawn((
        Position::new(2.0, 3.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            start_asleep: true,
            ..Default::default()
        },
        Collider2D::default(),
    ));
    let bodyless_collider = ecs.spawn((
        Position::new(5.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D::default(),
    ));
    // Authored ECS Joint2D on sleeper_a coexisting alongside dynamic slots.
    let _ = ecs.insert_one(
        sleeper_a,
        Joint2D {
            kind: JointKind2D::Spring {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                rest_length: 2.0,
                frequency_hz: 4.0,
                damping_ratio: 0.7,
                auto_configure_distance: false,
            },
            ..Default::default()
        },
    );
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let tok_bad_self =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 0).unwrap();
    let tok_bad_rb =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 1).unwrap();
    let tok_rev = pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 2).unwrap();
    let tok_fragile =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 3).unwrap();

    // Negative rejections: self-attach and bodyless target entity.
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_a.to_bits().get(),
            slot_token: tok_bad_self,
            target_bits: sleeper_a.to_bits().get(),
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Fixed {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                reference_angle_rad: 0.0,
            },
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_a.to_bits().get(),
            slot_token: tok_bad_rb,
            target_bits: bodyless_collider.to_bits().get(),
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Fixed {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                reference_angle_rad: 0.0,
            },
        });

    // Valid dynamic Revolute joint (sleeper_a -> sleeper_b) + fragile world-anchored Fixed joint (target == 0).
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_a.to_bits().get(),
            slot_token: tok_rev,
            target_bits: sleeper_b.to_bits().get(),
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Revolute {
                local_anchor_a: [1.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                reference_angle_rad: 0.0,
                enable_limits: true,
                lower_angle_rad: -1.5,
                upper_angle_rad: 1.5,
                enable_motor: true,
                motor_speed_rad_s: 3.0,
                max_motor_torque: 50.0,
            },
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_a.to_bits().get(),
            slot_token: tok_fragile,
            target_bits: 0,
            auto_configure_connected_anchor: false,
            collide_connected: false,
            break_force: Some(1.0),
            break_torque: None,
            kind: JointKind2D::Fixed {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 3.0],
                reference_angle_rad: 0.0,
            },
        });
    phys.flush_commands(true);

    assert_eq!(phys.ecs_sync.joints.dynamic_joint_epoch, 2);
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_a.to_bits().get(), tok_bad_self))
            .is_none()
    );
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_a.to_bits().get(), tok_bad_rb))
            .is_none()
    );
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_a.to_bits().get(), tok_rev))
            .is_some()
    );
    assert!(
        phys.ecs_sync
            .joints
            .active_joints
            .contains_key(&sleeper_a.to_bits().get())
    );

    // Both sleeping dynamic bodies must be woken on attach!
    let rb_a = phys
        .ecs_sync
        .body_handle(sleeper_a.to_bits().get())
        .unwrap();
    let rb_b = phys
        .ecs_sync
        .body_handle(sleeper_b.to_bits().get())
        .unwrap();
    assert!(!phys.rigid_body_set.get(rb_a).unwrap().is_sleeping());
    assert!(!phys.rigid_body_set.get(rb_b).unwrap().is_sleeping());

    // Snapshot before stepping -> restore twice -> bitwise identical after 10 steps + fragile break event.
    let snap = phys.capture_snapshot().expect("capture snapshot");
    let mut w1 = Physics2DWorld::restore_snapshot(&snap).expect("restore 1");
    let mut w2 = Physics2DWorld::restore_snapshot(&snap).expect("restore 2");
    let mut step_ecs = World::new();
    for _ in 0..10 {
        w1.step_ecs(&mut step_ecs, &settings, 1.0 / 60.0);
        w2.step_ecs(&mut step_ecs, &settings, 1.0 / 60.0);
    }
    let b1 = w1.drain_physics_events();
    let b2 = w2.drain_physics_events();
    assert!(
        b1.joint_broken
            .iter()
            .any(|ev| ev.dynamic_joint_id == Some(tok_fragile)),
        "fragile dynamic joint must break and emit dynamic_joint_id = Some(tok_fragile)"
    );
    assert_eq!(b1.joint_broken.len(), b2.joint_broken.len());
    let p1 = w1.rigid_body_set.get(rb_b).unwrap().position().translation;
    let p2 = w2.rigid_body_set.get(rb_b).unwrap().position().translation;
    assert_eq!(p1.x.to_bits(), p2.x.to_bits());
    assert_eq!(p1.y.to_bits(), p2.y.to_bits());

    // Test SetJointMotor on tok_rev + Target/Spring/Distance + same-tick Attach->Detach rank ordering.
    let tok_spring =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 4).unwrap();
    let tok_target =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 5).unwrap();
    let tok_transient =
        pack_dynamic_joint_token(phys.ecs_sync.joints.dynamic_joint_epoch, 0, 6).unwrap();

    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetJointMotor {
            entity_bits: sleeper_a.to_bits().get(),
            slot_token: tok_rev,
            enable_motor: true,
            motor_speed: -8.0,
            max_force_or_torque: 120.0,
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_b.to_bits().get(),
            slot_token: tok_spring,
            target_bits: anchor_body.to_bits().get(),
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Spring {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                rest_length: 1.5,
                frequency_hz: 5.0,
                damping_ratio: 0.8,
                auto_configure_distance: true,
            },
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_b.to_bits().get(),
            slot_token: tok_target,
            target_bits: 0,
            auto_configure_connected_anchor: false,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Target {
                local_anchor: [0.0, 0.0],
                target: [2.0, 3.0],
                max_force: 200.0,
                frequency_hz: 6.0,
                damping_ratio: 0.9,
            },
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::SetTargetJoint {
            entity_bits: sleeper_b.to_bits().get(),
            slot_token: tok_target,
            target: Vec2::new(4.0, 3.0),
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::DetachDynamicJoint {
            owner_bits: sleeper_b.to_bits().get(),
            slot_token: tok_transient,
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits: sleeper_b.to_bits().get(),
            slot_token: tok_transient,
            target_bits: 0,
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            kind: JointKind2D::Distance {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                min_distance: 1.0,
                max_distance: 2.0,
                is_rope: true,
                auto_configure_distance: true,
            },
        });
    phys.flush_commands(true);
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_b.to_bits().get(), tok_spring))
            .is_some()
    );
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_b.to_bits().get(), tok_target))
            .is_some()
    );
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_b.to_bits().get(), tok_transient))
            .is_none(),
        "same-tick attach+detach rank ordering must yield net detached"
    );

    // Despawning sleeper_b cleans tok_rev cleanly and wakes sleeper_a.
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::Sleep {
        entity_bits: sleeper_a.to_bits().get(),
    });
    phys.flush_commands(true);
    assert!(phys.rigid_body_set.get(rb_a).unwrap().is_sleeping());
    assert!(ecs.despawn(sleeper_b).is_ok());
    phys.sync_ecs(&mut ecs, &settings);
    assert!(
        phys.ecs_sync
            .joints
            .find_dynamic_joint((sleeper_a.to_bits().get(), tok_rev))
            .is_none()
    );
    assert!(!phys.rigid_body_set.get(rb_a).unwrap().is_sleeping());

    let _ = anchor_body;
}
