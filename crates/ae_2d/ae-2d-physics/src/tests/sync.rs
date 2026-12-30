// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS synchronization unit & boundary tests covering hierarchy, bitwise teleport detection, shear, materials,
//! broadphase groups, FIFO commands, and out-of-order pending joint resolution.

use ae_ecs::World;
use ae_plugin_api::{
    AssetGuid, Collider2D, ColliderShape2D, EntityGuid, GlobalTransform, InterpolationMode2D,
    Joint2D, Parent, Physics2DSettings, PhysicsMaterial2DAsset, Position, RigidBody2D,
    RigidBodyType2D, Rotation, Scale, TransformDirty, Velocity2D,
};
use ae_transform::update_hierarchy_transforms;
use glam::Vec2;

use crate::{Physics2DWorld, PhysicsCommand2D, resolve_entity_planar_transform};

#[test]
fn test_hierarchy_child_collider_and_interpolated_parent_zero_false_teleports() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let parent = ecs.spawn((
        Position::new(0.0, 10.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            interpolation: InterpolationMode2D::Interpolate,
            ..Default::default()
        },
        Velocity2D::default(),
    ));
    let child = ecs.spawn((
        Parent(parent),
        Position::new(1.5, -0.25, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    phys.sync_ecs(&mut ecs, &settings);
    let parent_handle = phys
        .ecs_sync
        .body_handle(parent.to_bits().get())
        .expect("parent rigid body spawned");
    let child_handle = phys
        .ecs_sync
        .collider_handle(child.to_bits().get())
        .expect("child collider attached");
    let rapier_col = phys.collider_set.get(child_handle).expect("child collider");
    assert_eq!(rapier_col.parent(), Some(parent_handle));
    assert!((rapier_col.position_wrt_parent().unwrap().translation.x - 1.5).abs() < 1e-5);
    assert!((rapier_col.position_wrt_parent().unwrap().translation.y + 0.25).abs() < 1e-5);

    // Step 10 frames with midpoint render interpolation (`alpha = 0.5`) between every fixed step.
    for _ in 0..10 {
        phys.sync_ecs(&mut ecs, &settings);
        phys.step(1.0 / 60.0);
        phys.sync_physics_to_ecs(&mut ecs, 0.5, 0.0);
    }

    assert_eq!(
        phys.ecs_sync.teleport_count, 0,
        "parent interpolation and propagated child GlobalTransform must NEVER cause false teleports"
    );

    let interp = phys
        .ecs_sync
        .pose_tracker
        .interp_poses
        .get(&parent.to_bits().get())
        .copied()
        .expect("interp pose");
    assert!(interp.curr_pos.y < interp.prev_pos.y);

    let parent_pos = ecs.get_copied::<Position>(parent).expect("parent pos");
    let expected_mid_y = (interp.prev_pos.y + interp.curr_pos.y) * 0.5;
    assert!(
        (parent_pos.y - expected_mid_y).abs() < 1e-4,
        "expected interpolated y={expected_mid_y}, got {}",
        parent_pos.y
    );

    let child_gt = ecs
        .get_copied::<GlobalTransform>(child)
        .expect("child gt propagated");
    assert!(
        (child_gt.0.w.y - (expected_mid_y - 0.25)).abs() < 1e-4,
        "child GlobalTransform should track parent interpolated pose cleanly"
    );

    // Confirm a final sync_ecs right after interpolated child write-back still produces 0 teleports.
    phys.sync_ecs(&mut ecs, &settings);
    assert_eq!(phys.ecs_sync.teleport_count, 0);
}

#[test]
fn test_external_teleport_non_streak_same_frame_bvh_and_nan_rejection() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let body = ecs.spawn((
        Position::new(0.0, 5.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::Dynamic,
            interpolation: InterpolationMode2D::Interpolate,
            ..Default::default()
        },
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.0, 1.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    phys.sync_ecs(&mut ecs, &settings);
    phys.step(1.0 / 60.0);
    phys.sync_physics_to_ecs(&mut ecs, 0.5, 0.0);
    assert_eq!(phys.ecs_sync.teleport_count, 0);

    // Externally teleport entity via Position + TransformDirty -> update_hierarchy_transforms.
    if let Ok(pos) = ecs.get_mut::<Position>(body) {
        pos.x = 40.0;
        pos.y = 2.0;
    }
    let _ = ecs.insert_one(body, TransformDirty);
    update_hierarchy_transforms(&mut ecs);

    phys.sync_ecs(&mut ecs, &settings);
    assert_eq!(phys.ecs_sync.teleport_count, 1);

    // Non-streak check: `alpha = 0.25` right after teleport must sample `(40.0, 2.0)`, NOT smear.
    phys.sync_physics_to_ecs(&mut ecs, 0.25, 0.0);
    let post_pos = ecs.get_copied::<Position>(body).expect("pos");
    assert!((post_pos.x - 40.0).abs() < 1e-5);
    assert!((post_pos.y - 2.0).abs() < 1e-5);

    // Same-frame raycast must hit at new location `(40.0, 2.0)` without stepping!
    assert!(
        phys.cast_ray(Vec2::new(40.0, 6.0), Vec2::new(0.0, -1.0), 10.0, true)
            .is_some(),
        "auto_sync_transforms must immediately refresh BroadPhaseBvh on teleport"
    );
    assert!(
        phys.cast_ray(Vec2::new(0.0, 8.0), Vec2::new(0.0, -1.0), 10.0, true)
            .is_none(),
        "old AABB must be cleared immediately on teleport"
    );

    // Negative test: injecting NaN GlobalTransform must not corrupt Rapier body pose.
    if let Ok(gt) = ecs.get_mut::<GlobalTransform>(body) {
        gt.0.w.x = f32::NAN;
    }
    phys.sync_ecs(&mut ecs, &settings);
    let handle = phys.ecs_sync.body_handle(body.to_bits().get()).unwrap();
    let rb = phys.rigid_body_set.get(handle).unwrap();
    assert!(rb.translation().x.is_finite());
    assert!((rb.translation().x - 40.0).abs() < 1e-5);
}

#[test]
fn test_negative_scale_flip_and_rotated_parent_shear_orthonormalization() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    // 1. Negative X scale flip with asymmetric triangle and collider offset.
    let flipped = ecs.spawn((
        Position::new(5.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::new(-1.0, 1.0, 1.0),
        RigidBody2D {
            body_type: RigidBodyType2D::Fixed,
            ..Default::default()
        },
        Collider2D {
            offset: [2.0, 0.5],
            rotation_offset_rad: 0.3,
            shape: ColliderShape2D::Triangle {
                a: [0.0, 0.0],
                b: [2.0, 0.0],
                c: [0.0, 2.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));

    // 2. Rotated 45-deg parent + non-uniform scaled child creates genuine 2D affine shear.
    let angle_half = core::f32::consts::FRAC_PI_8; // rot = 45 deg -> half = pi/8
    let (s, c) = crate::determinism::sincos_f32(angle_half);
    let rot_parent = ecs.spawn((
        Position::zero(),
        Rotation {
            x: 0.0,
            y: 0.0,
            z: s,
            w: c,
        },
        Scale::new(2.0, 0.5, 1.0),
    ));
    let sheared_child = ecs.spawn((
        Parent(rot_parent),
        Position::zero(),
        Rotation {
            x: 0.0,
            y: 0.0,
            z: s,
            w: c,
        },
        Scale::new(1.0, 2.0, 1.0),
        Collider2D {
            shape: ColliderShape2D::Cuboid {
                half_extents: [1.0, 1.0],
                edge_radius: 0.0,
            },
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    let tf_shear = resolve_entity_planar_transform(&ecs, sheared_child).expect("shear tf");
    assert!(
        tf_shear.had_shear,
        "rotated parent with non-uniform scale must detect affine shear"
    );

    phys.sync_ecs(&mut ecs, &settings);

    // Flipped entity collider check.
    let flipped_col = phys
        .ecs_sync
        .collider_handle(flipped.to_bits().get())
        .and_then(|h| phys.collider_set.get(h))
        .expect("flipped collider");
    assert!((flipped_col.position_wrt_parent().unwrap().translation.x + 2.0).abs() < 1e-5);
    assert!((flipped_col.position_wrt_parent().unwrap().rotation.angle() + 0.3).abs() < 1e-5);

    // Sheared child static collider check: warned once + valid orthogonalized collider inserted.
    assert!(
        phys.ecs_sync
            .shear_warned_entities
            .contains(&sheared_child.to_bits().get())
    );
    let shear_col = phys
        .ecs_sync
        .collider_handle(sheared_child.to_bits().get())
        .and_then(|h| phys.collider_set.get(h))
        .expect("sheared bodyless static collider");
    assert!(shear_col.parent().is_none());
    assert!(shear_col.position().translation.x.is_finite());
}

#[test]
fn test_shared_ice_material_hot_reload_and_layer_matrix_broadphase() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let mut settings = Physics2DSettings::default();

    let ice_guid = AssetGuid::from_raw(777);
    settings.materials.insert(
        ice_guid,
        PhysicsMaterial2DAsset {
            friction: 0.85,
            restitution: 0.1,
            revision: 1,
            ..Default::default()
        },
    );

    let e1 = ecs.spawn((
        Position::new(0.0, 2.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D {
            layer: 1,
            material_asset: Some(ice_guid),
            ..Default::default()
        },
    ));
    let e2 = ecs.spawn((
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        Collider2D {
            layer: 2,
            material_asset: Some(ice_guid),
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    phys.sync_ecs(&mut ecs, &settings);
    let h1 = phys.ecs_sync.collider_handle(e1.to_bits().get()).unwrap();
    let h2 = phys.ecs_sync.collider_handle(e2.to_bits().get()).unwrap();
    assert!((phys.collider_set.get(h1).unwrap().friction() - 0.85).abs() < 1e-5);
    assert!((phys.collider_set.get(h2).unwrap().friction() - 0.85).abs() < 1e-5);
    assert!(
        phys.collider_set
            .get(h1)
            .unwrap()
            .collision_groups()
            .test(phys.collider_set.get(h2).unwrap().collision_groups())
    );

    // Hot-reload Ice material friction + disable layer 1 <-> layer 2 collision in matrix.
    let ice = settings.materials.get_mut(&ice_guid).unwrap();
    ice.friction = 0.01;
    ice.bump_revision();
    settings.set_layers_collide(1, 2, false);
    // Out-of-bounds layer index should safely no-op.
    settings.set_layers_collide(42, 0, false);

    phys.sync_ecs(&mut ecs, &settings);
    assert!((phys.collider_set.get(h1).unwrap().friction() - 0.01).abs() < 1e-5);
    assert!((phys.collider_set.get(h2).unwrap().friction() - 0.01).abs() < 1e-5);
    assert!(
        !phys
            .collider_set
            .get(h1)
            .unwrap()
            .collision_groups()
            .test(phys.collider_set.get(h2).unwrap().collision_groups())
    );

    // Step dynamic e1 at x=0,y=2 right through static e2 at x=0,y=0 since layer 1 & 2 no longer collide.
    for _ in 0..60 {
        phys.step(1.0 / 60.0);
    }
    let rb1 = phys
        .rigid_body_set
        .get(phys.ecs_sync.body_handle(e1.to_bits().get()).unwrap())
        .unwrap();
    assert!(
        rb1.translation().y < -2.0,
        "incompatible broadphase InteractionGroups must allow pass-through, got y={}",
        rb1.translation().y
    );
}

#[test]
fn test_pending_joints_deferred_resolution_and_fifo_sleep_kinematic_commands() {
    let mut ecs = World::new();
    let mut phys = Physics2DWorld::default();
    let settings = Physics2DSettings::default();

    let target_guid = EntityGuid::from_raw(9001);
    let anchor = ecs.spawn((
        EntityGuid::from_raw(9000),
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            body_type: RigidBodyType2D::KinematicPosition,
            ..Default::default()
        },
        Joint2D {
            connected_entity: Some(target_guid),
            ..Default::default()
        },
    ));
    update_hierarchy_transforms(&mut ecs);

    // Target entity does not exist yet -> queued in `pending_joints`.
    phys.sync_ecs(&mut ecs, &settings);
    assert_eq!(phys.ecs_sync.pending_joints.len(), 1);
    assert!(phys.ecs_sync.resolved_joints.is_empty());

    // Now spawn target rigid body entity with matching `EntityGuid`.
    let follower = ecs.spawn((
        target_guid,
        Position::new(2.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    assert!(phys.ecs_sync.pending_joints.is_empty());
    let link = phys
        .ecs_sync
        .resolved_joints
        .get(&anchor.to_bits().get())
        .copied()
        .expect("joint resolved");
    assert_eq!(
        link.body_a,
        phys.ecs_sync.body_handle(anchor.to_bits().get()).unwrap()
    );
    assert_eq!(
        link.body_b,
        phys.ecs_sync.body_handle(follower.to_bits().get())
    );

    // FIFO commands: Sleep -> WakeUp -> MovePosition (kinematic) + NaN guard.
    let f_bits = follower.to_bits().get();
    let a_bits = anchor.to_bits().get();
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::Sleep {
        entity_bits: f_bits,
    });
    phys.ecs_sync.enqueue_command(PhysicsCommand2D::WakeUp {
        entity_bits: f_bits,
    });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::MovePosition {
            entity_bits: a_bits,
            position: Vec2::new(5.0, 1.0),
        });
    phys.ecs_sync
        .enqueue_command(PhysicsCommand2D::MovePosition {
            entity_bits: a_bits,
            position: Vec2::new(f32::NAN, 1.0),
        });
    phys.flush_commands(settings.auto_sync_transforms);
    phys.step(1.0 / 60.0);

    let f_rb = phys.rigid_body_set.get(link.body_b.unwrap()).unwrap();
    assert!(!f_rb.is_sleeping());

    let a_rb = phys.rigid_body_set.get(link.body_a).unwrap();
    assert!((a_rb.translation().x - 5.0).abs() < 1e-4);
    assert!((a_rb.translation().y - 1.0).abs() < 1e-4);
}

#[test]
fn test_remove_despawned_entities_preserves_survivor_and_clears_cross_scene_joint() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let target_guid = EntityGuid(404);

    let survivor = ecs.spawn((
        EntityGuid(403),
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D::default(),
        Joint2D {
            connected_entity: Some(target_guid),
            ..Default::default()
        },
    ));
    let target = ecs.spawn((
        target_guid,
        Position::new(3.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D::default(),
        Collider2D::default(),
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let s_bits = survivor.to_bits().get();
    let t_bits = target.to_bits().get();
    let s_rb = phys.ecs_sync.body_handle(s_bits).expect("survivor body");
    assert!(phys.ecs_sync.resolved_joints.contains_key(&s_bits));
    assert_eq!(phys.remove_despawned_entities(&[target]), 1);
    assert_eq!(phys.remove_despawned_entities(&[target]), 0);
    assert_eq!(phys.ecs_sync.body_handle(s_bits), Some(s_rb));
    assert!(phys.ecs_sync.body_handle(t_bits).is_none());
    assert!(!phys.ecs_sync.entity_to_collider.contains_key(&t_bits));
    assert!(phys.ecs_sync.entity_to_collider.contains_key(&s_bits));
    assert!(!phys.ecs_sync.joints.active_joints.contains_key(&s_bits));
    assert!(!phys.ecs_sync.resolved_joints.contains_key(&s_bits));

    // Simulate scene_scope::clear_dangling_entity_guids marking the surviving joint broken.
    let _ = ecs.despawn(target);
    if let Ok(joint) = ecs.get_mut::<Joint2D>(survivor) {
        joint.connected_entity = None;
        joint.broken = true;
    }
    phys.sync_ecs(&mut ecs, &settings);
    assert!(
        !phys.ecs_sync.joints.active_joints.contains_key(&s_bits),
        "broken joint must NOT re-attach to the (0, 0) world sentinel after target unload"
    );
    assert!(!phys.ecs_sync.resolved_joints.contains_key(&s_bits));
}

#[test]
fn test_remove_despawned_entities_clears_secondary_caches_without_affecting_survivor() {
    let mut ecs = World::new();
    let settings = Physics2DSettings::default();
    let mut phys = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    let survivor = ecs.spawn((
        Position::new(0.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            interpolation: InterpolationMode2D::Interpolate,
            ..Default::default()
        },
        Collider2D::default(),
    ));
    let target = ecs.spawn((
        Position::new(4.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        RigidBody2D {
            interpolation: InterpolationMode2D::Interpolate,
            ..Default::default()
        },
        Collider2D::default(),
    ));
    update_hierarchy_transforms(&mut ecs);
    phys.sync_ecs(&mut ecs, &settings);

    let s_bits = survivor.to_bits().get();
    let t_bits = target.to_bits().get();
    phys.ecs_sync.joints.manually_broken.insert(t_bits);
    phys.ecs_sync.joints.manually_broken.insert(s_bits);
    let sample_kin = crate::joints::PreStepBodyKinematics2D {
        linvel: Vec2::ZERO,
        angvel: 0.0,
        user_force: Vec2::ZERO,
        user_torque: 0.0,
        attached_joint_count: 1,
    };
    phys.ecs_sync
        .joints
        .pre_step_body_kinematics
        .push((t_bits, sample_kin));
    phys.ecs_sync
        .joints
        .pre_step_body_kinematics
        .push((s_bits, sample_kin));
    phys.ecs_sync
        .kcc_platform_states
        .insert(t_bits, Default::default());
    phys.ecs_sync
        .kcc_platform_states
        .insert(s_bits, Default::default());
    let sample_pose = crate::sync::pose_tracker::InterpBodyPose2D::stationary(Vec2::ZERO, 0.0);
    phys.ecs_sync
        .pose_tracker
        .interp_poses
        .insert(t_bits, sample_pose);
    phys.ecs_sync
        .pose_tracker
        .interp_poses
        .insert(s_bits, sample_pose);

    assert_eq!(phys.remove_despawned_entities(&[target]), 1);
    assert!(!phys.ecs_sync.joints.manually_broken.contains(&t_bits));
    assert!(phys.ecs_sync.joints.manually_broken.contains(&s_bits));
    assert!(
        !phys
            .ecs_sync
            .joints
            .pre_step_body_kinematics
            .iter()
            .any(|(k, _)| *k == t_bits)
    );
    assert!(
        phys.ecs_sync
            .joints
            .pre_step_body_kinematics
            .iter()
            .any(|(k, _)| *k == s_bits)
    );
    assert!(!phys.ecs_sync.kcc_platform_states.contains_key(&t_bits));
    assert!(phys.ecs_sync.kcc_platform_states.contains_key(&s_bits));
    assert!(
        !phys
            .ecs_sync
            .pose_tracker
            .interp_poses
            .contains_key(&t_bits)
    );
    assert!(
        phys.ecs_sync
            .pose_tracker
            .interp_poses
            .contains_key(&s_bits)
    );
}
