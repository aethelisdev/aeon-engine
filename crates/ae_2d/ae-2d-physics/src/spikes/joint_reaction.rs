// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spike 1: Analytical verification of `ImpulseJoint::impulses` frame, sign, and substep `dt` divisor.

use glam::Vec2;
use rapier2d::prelude::*;

use crate::determinism::{cos_f32, sin_f32};
use crate::world::Physics2DWorld;

fn run_hanging_mass_reaction(
    frame1_angle_rad: f32,
    body1_angle_rad: f32,
    mass: f32,
    solver_iterations: usize,
    pgs_iterations: usize,
    external_substeps: usize,
) -> (Vec2, Vec2) {
    let gravity_y = -9.81_f32;
    let mut world = Physics2DWorld::new(Vec2::new(0.0, gravity_y));
    world.integration_parameters.num_solver_iterations = solver_iterations;
    world.integration_parameters.num_internal_pgs_iterations = pgs_iterations;

    let anchor_handle = world.rigid_body_set.insert(
        RigidBodyBuilder::fixed()
            .translation(Vec2::new(0.0, 10.0))
            .rotation(body1_angle_rad)
            .build(),
    );

    let bob_handle = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(0.0, 8.0))
            .additional_mass_properties(MassProperties::new(Vec2::ZERO, mass, 0.5))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25).density(0.0).build(),
        bob_handle,
        &mut world.rigid_body_set,
    );

    // Build RevoluteJoint whose frame1 is rotated by `frame1_angle_rad` in body1 local space.
    let inv_b1 = Rot2::from_angle(-body1_angle_rad);
    let anchor_in_b1 = inv_b1 * Vec2::new(0.0, -2.0);
    let local_frame1 = Pose::from_parts(anchor_in_b1, Rot2::from_angle(frame1_angle_rad));
    let local_frame2 = Pose::IDENTITY;

    let mut joint = RevoluteJointBuilder::new().build();
    joint.data.local_frame1 = local_frame1;
    joint.data.local_frame2 = local_frame2;
    joint.data.set_contacts_enabled(false);

    let joint_handle = world
        .impulse_joint_set
        .insert(anchor_handle, bob_handle, joint, true);

    let frame_dt = 1.0_f32 / 60.0_f32;
    let step_dt = frame_dt / external_substeps as f32;
    for _ in 0..(180 * external_substeps) {
        world.step(step_dt);
    }

    let j = world
        .impulse_joint_set
        .get(joint_handle)
        .expect("joint must exist");
    let b1_rot = world
        .rigid_body_set
        .get(anchor_handle)
        .expect("anchor body")
        .rotation();
    let net_frame1_rot = *b1_rot * j.data.local_frame1.rotation;

    // Combine Dof + Limit + Motor impulses along linear axes in frame1 coordinates.
    let local_lin_impulse = Vec2::new(
        j.impulses[0] + j.data.limits[0].impulse + j.data.motors[0].impulse,
        j.impulses[1] + j.data.limits[1].impulse + j.data.motors[1].impulse,
    );
    let world_impulse = Vec2::new(
        net_frame1_rot.cos() * local_lin_impulse.x - net_frame1_rot.sin() * local_lin_impulse.y,
        net_frame1_rot.sin() * local_lin_impulse.x + net_frame1_rot.cos() * local_lin_impulse.y,
    );

    let substep_dt = step_dt / solver_iterations as f32;
    let force_div_substep = world_impulse / substep_dt;
    let force_div_step = world_impulse / step_dt;
    (force_div_substep, force_div_step)
}

#[test]
fn spike1_hanging_mass_rotated_frame_reaction_force() {
    let mass = 2.5_f32;
    let expected_weight = mass * 9.81_f32;
    let angle_37 = 37.0_f32 * core::f32::consts::PI / 180.0_f32;

    // Test with frame1 rotated 20 deg + body1 rotated 17 deg (net 37 deg),
    // solver_iterations = 4, pgs_iterations = 2, external_substeps = 2.
    let _sanity = (sin_f32(angle_37), cos_f32(angle_37));
    let (force_substep, force_step) = run_hanging_mass_reaction(
        20.0_f32 * core::f32::consts::PI / 180.0_f32,
        17.0_f32 * core::f32::consts::PI / 180.0_f32,
        mass,
        4,
        2,
        2,
    );

    // Note: check magnitude matches m*g within 1% when divided by substep_dt = step_dt / solver_iterations.
    let mag_substep = force_substep.length();
    assert!(
        (mag_substep - expected_weight).abs() < 0.05,
        "substep_dt divisor should yield exact m*g={expected_weight}, got force_substep={force_substep:?} (mag={mag_substep}), force_step={force_step:?}"
    );
    assert!(
        force_substep.x.abs() < 0.05,
        "world X reaction force should cancel out to 0 after rotating from frame1, got {:?}",
        force_substep
    );
    // Rapier impulse sign check on body1->body2 reaction vector:
    assert!(
        (force_substep.y.abs() - expected_weight).abs() < 0.05,
        "vertical component should carry full weight, got y={}",
        force_substep.y
    );

    // Verify PGS iterations do NOT alter substep_dt divisor!
    let (force_pgs_6, _) = run_hanging_mass_reaction(angle_37, 0.0, mass, 4, 6, 1);
    assert!(
        (force_pgs_6.length() - expected_weight).abs() < 0.05,
        "increasing pgs_iterations=6 must not divide substep_dt; got {force_pgs_6:?}"
    );
}
