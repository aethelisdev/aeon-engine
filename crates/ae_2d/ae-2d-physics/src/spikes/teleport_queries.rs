// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spike 3: Same-frame query consistency after external teleport (`auto_sync_transforms`).

use glam::Vec2;
use rapier2d::prelude::*;

use crate::world::Physics2DWorld;

fn sync_moved_colliders_for_queries(
    world: &mut Physics2DWorld,
    moved_colliders: &[ColliderHandle],
) {
    // Propagate rigid-body transforms onto attached colliders without clearing `modified_bodies`
    // (so the next `PhysicsPipeline::step` still registers island / wake-up transitions!).
    world
        .rigid_body_set
        .propagate_modified_body_positions_to_colliders(&mut world.collider_set);

    for &col_handle in moved_colliders {
        if let Some(col) = world.collider_set.get(col_handle) {
            let aabb = col.compute_aabb();
            world
                .broad_phase
                .set_aabb(&world.integration_parameters, col_handle, aabb);
        }
    }
}

#[test]
fn spike3_teleport_same_frame_query_sync() {
    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));

    let moving_rb = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(10.0, 0.0))
            .linvel(Vec2::new(0.0, -5.0))
            .build(),
    );
    let col_handle = world.collider_set.insert_with_parent(
        ColliderBuilder::cuboid(1.0, 1.0).build(),
        moving_rb,
        &mut world.rigid_body_set,
    );

    // Populate BVH on initial step.
    world.step(1.0 / 60.0);
    assert!(
        world
            .cast_ray(Vec2::new(10.0, 5.0), Vec2::new(0.0, -1.0), 10.0, true)
            .is_some(),
        "initial raycast should hit box near x=10"
    );

    let pre_vel = world
        .rigid_body_set
        .get(moving_rb)
        .expect("body must exist")
        .linvel();
    let teleport_pos = Vec2::new(25.0, 0.0);

    // Teleport rigid body externally.
    if let Some(rb) = world.rigid_body_set.get_mut(moving_rb) {
        rb.set_translation(teleport_pos, true);
    }

    // Before sync, BVH still holds old AABB.
    assert!(
        world
            .cast_ray(Vec2::new(25.0, 5.0), Vec2::new(0.0, -1.0), 10.0, true)
            .is_none(),
        "without broadphase/sync update, query pipeline must not yet see teleported target"
    );

    // Note: Empirically verified on rapier2d 0.36.1 that `PhysicsPipeline::step(dt = 0.0)`
    // returns before `join_deferred_bvh_optimize`, leaving `broad_phase.tree` empty on
    // subsequent same-frame queries when `deferred_optimize_pending` triggered!
    // Instead, `propagate_modified_body_positions_to_colliders` + `BroadPhaseBvh::set_aabb`
    // updates queries immediately in O(log n) without advancing physics or clearing islands.
    sync_moved_colliders_for_queries(&mut world, &[col_handle]);

    let hit_old = world.cast_ray(Vec2::new(10.0, 5.0), Vec2::new(0.0, -1.0), 10.0, true);
    let hit_new = world.cast_ray(Vec2::new(25.0, 5.0), Vec2::new(0.0, -1.0), 10.0, true);
    assert!(
        hit_old.is_none(),
        "after set_aabb sync, old location x=10 must no longer hit: {hit_old:?}"
    );
    assert!(
        hit_new.is_some(),
        "after set_aabb sync, same-frame raycast must hit teleported box at x=25"
    );

    let post_rb = world.rigid_body_set.get(moving_rb).expect("body");
    assert_eq!(post_rb.translation().to_array(), teleport_pos.to_array());
    assert_eq!(post_rb.linvel().to_array(), pre_vel.to_array());

    // Confirm subsequent physics step still integrates cleanly from teleported position.
    world.step(1.0 / 60.0);
    assert!(
        world
            .cast_ray(Vec2::new(25.0, 5.0), Vec2::new(0.0, -1.0), 10.0, true)
            .is_some(),
        "next step must remain synchronized at teleported location"
    );
}
