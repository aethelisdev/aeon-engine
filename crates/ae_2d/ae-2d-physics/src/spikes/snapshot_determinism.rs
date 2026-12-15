// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spike 4: Bit-exact `postcard` snapshot and restore across joints, sleeping bodies, contacts, and KCC.

use glam::Vec2;
use rapier2d::control::KinematicCharacterController;
use rapier2d::prelude::*;

use crate::determinism::DeterminismProfile2D;
use crate::snapshot::{
    RapierWorldSnapshot2D, Snapshot2DError, capture_rapier_snapshot, restore_rapier_snapshot,
};
use crate::world::Physics2DWorld;

fn fnv1a_step_digest(world: &Physics2DWorld) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: [u8; 4]| {
        for b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };

    let mut body_bits: Vec<(u32, u32, [u32; 6], u8)> = world
        .rigid_body_set
        .iter()
        .map(|(h, rb)| {
            let (idx, gen_id) = h.into_raw_parts();
            let pos = rb.translation();
            let rot = rb.rotation().angle();
            let lv = rb.linvel();
            let av = rb.angvel();
            (
                idx,
                gen_id,
                [
                    pos.x.to_bits(),
                    pos.y.to_bits(),
                    rot.to_bits(),
                    lv.x.to_bits(),
                    lv.y.to_bits(),
                    av.to_bits(),
                ],
                u8::from(rb.is_sleeping()),
            )
        })
        .collect();
    body_bits.sort_by_key(|item| (item.0, item.1));

    for (_, _, vals, sleeping) in body_bits {
        for v in vals {
            mix(v.to_le_bytes());
        }
        mix([sleeping, 0, 0, 0]);
    }

    let mut joint_bits: Vec<([u32; 2], [u32; 3])> = world
        .impulse_joint_set
        .iter()
        .map(|(h, j)| {
            let (idx, gen_id) = h.into_raw_parts();
            (
                [idx, gen_id],
                [
                    j.impulses[0].to_bits(),
                    j.impulses[1].to_bits(),
                    j.impulses[2].to_bits(),
                ],
            )
        })
        .collect();
    joint_bits.sort_by_key(|item| item.0);
    for (_, vals) in joint_bits {
        for v in vals {
            mix(v.to_le_bytes());
        }
    }

    hash
}

fn step_scene_with_kcc(
    world: &mut Physics2DWorld,
    kcc_rb: RigidBodyHandle,
    kcc_col: ColliderHandle,
) {
    let kcc = KinematicCharacterController::default();
    let dt = 1.0_f32 / 60.0_f32;
    let filter = QueryFilter::default().exclude_collider(kcc_col);
    let qp = world.broad_phase.as_query_pipeline(
        world.narrow_phase.query_dispatcher(),
        &world.rigid_body_set,
        &world.collider_set,
        filter,
    );
    let cur_pos = world
        .rigid_body_set
        .get(kcc_rb)
        .expect("kcc body")
        .position();
    let shape = world.collider_set.get(kcc_col).expect("kcc col").shape();
    let desired = Vec2::new(0.05, -0.02);
    let movement = kcc.move_shape(dt, &qp, shape, cur_pos, desired, |_| {});
    let next_trans = cur_pos.translation + movement.translation;
    if let Some(rb) = world.rigid_body_set.get_mut(kcc_rb) {
        rb.set_next_kinematic_translation(next_trans);
    }
    world.step(dt);
}

#[test]
fn spike4_postcard_snapshot_bit_exact_restore() {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    // Floor + ongoing resting contact stack.
    let floor_rb = world
        .rigid_body_set
        .insert(RigidBodyBuilder::fixed().translation(Vec2::ZERO).build());
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(20.0, 0.5).build(),
        floor_rb,
        &mut world.rigid_body_set,
    );

    let box_rb = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(-2.0, 2.5))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(0.5, 0.5).build(),
        box_rb,
        &mut world.rigid_body_set,
    );

    // 2-link pendulum chain with active joint impulses.
    let pivot = world.rigid_body_set.insert(
        RigidBodyBuilder::fixed()
            .translation(Vec2::new(3.0, 6.0))
            .build(),
    );
    let arm = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(4.5, 6.0))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.4).build(),
        arm,
        &mut world.rigid_body_set,
    );
    let rev = RevoluteJointBuilder::new()
        .local_anchor1(Vec2::ZERO)
        .local_anchor2(Vec2::new(-1.5, 0.0))
        .build();
    world.impulse_joint_set.insert(pivot, arm, rev, true);

    // Sleeping body intentionally kept asleep until disturbed.
    let sleeper = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(-6.0, 5.0))
            .sleeping(true)
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.4).build(),
        sleeper,
        &mut world.rigid_body_set,
    );

    // KCC kinematic character body walking onto floor.
    let kcc_rb = world.rigid_body_set.insert(
        RigidBodyBuilder::kinematic_position_based()
            .translation(Vec2::new(-1.0, 1.25))
            .build(),
    );
    let kcc_col = world.collider_set.insert_with_parent(
        ColliderBuilder::capsule_y(0.4, 0.3).build(),
        kcc_rb,
        &mut world.rigid_body_set,
    );

    // Advance 60 frames to build warmstart impulses, contacts, and islands.
    for _ in 0..60 {
        step_scene_with_kcc(&mut world, kcc_rb, kcc_col);
    }

    let snap_bytes = capture_rapier_snapshot(&world).expect("snapshot encode must succeed");
    let mut restored = restore_rapier_snapshot(&snap_bytes).expect("snapshot decode must succeed");

    for _ in 0..60 {
        step_scene_with_kcc(&mut world, kcc_rb, kcc_col);
        step_scene_with_kcc(&mut restored, kcc_rb, kcc_col);
    }

    let orig_hash = fnv1a_step_digest(&world);
    let rest_hash = fnv1a_step_digest(&restored);
    assert_eq!(
        orig_hash, rest_hash,
        "full Rapier snapshot restore must match post-60-step bitwise digest (0x{orig_hash:016x} != 0x{rest_hash:016x})"
    );

    // Negative check: omitting IslandManager breaks sleeping/active island tracking on restore!
    let mut broken_restore = restore_rapier_snapshot(&snap_bytes).expect("decode snapshot");
    broken_restore.island_manager = IslandManager::new();
    for _ in 0..60 {
        step_scene_with_kcc(&mut broken_restore, kcc_rb, kcc_col);
    }
    assert_ne!(
        fnv1a_step_digest(&broken_restore),
        orig_hash,
        "omitting IslandManager from snapshot must diverge from exact simulation state"
    );

    // Verify profile mismatch guard rejects cross-profile snapshot restore.
    let mut bad_payload: RapierWorldSnapshot2D =
        postcard::from_bytes(&snap_bytes).expect("decode snapshot");
    bad_payload.profile = DeterminismProfile2D::Fast;
    let bad_bytes = postcard::to_allocvec(&bad_payload).expect("re-encode");
    let err = restore_rapier_snapshot(&bad_bytes)
        .err()
        .expect("must fail");
    assert!(
        matches!(err, Snapshot2DError::ProfileMismatch { .. }),
        "cross-profile snapshot must be rejected cleanly"
    );
}
