// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Behavioral and mathematical verification suite for Phase 7 `RigAvatar` retargeting, staircase
//! `Pelvis Offset` + `TwoBoneIK`, `FABRIK`/`CCD` chains, runtime constraints, `SpringBone`
//! sphere collision, `Twist` distribution, and active-ragdoll `PhysicsPoseBlend`.

use crate::clip::{Interpolation, Keyframe, RotationTrack, VectorTrack};
use crate::clip_asset::{AnimationClipAsset, JointTransformTracks, RootMotionTrack};
use crate::ik::{
    AimConstraint, BipedPelvisIkParams, CcdSolver, DampedTransformConstraint, FabrikSolver,
    IkSolveScratch, apply_multi_parent_constraint, solve_biped_pelvis_and_feet_ik,
};
use crate::pose::{JointMask, PoseBuffer};
use crate::retarget::{
    HumanoidBoneRole, RetargetScratch, RigAvatar, RigBoneMapping, retarget_clip_asset,
    retarget_pose_into, retarget_root_translation,
};
use crate::sampler::SampledJointPose;
use crate::secondary_physics::{
    SpringBoneChain, SpringBoneSolver, SpringColliderSphere, TwistBoneSpec,
    apply_twist_distribution, blend_physics_pose_into, decompose_swing_twist,
};
use crate::skeleton::{Joint, Skeleton};
use glam::{Mat4, Quat, Vec3};

fn make_standing_biped(scale: f32) -> Skeleton {
    // 0: Hips(y=1.0*s), 1: Spine(+0.3*s), 2: UpperArm(+0.2, 0.25, 0)
    // 3: L_UpLeg(-0.1, 0, 0), 4: L_LowLeg(0, -0.5*s, 0.02), 5: L_Foot(0, -0.5*s, -0.02)
    // 6: R_UpLeg(+0.1, 0, 0), 7: R_LowLeg(0, -0.5*s, 0.02), 8: R_Foot(0, -0.5*s, -0.02)
    Skeleton::from_joints(vec![
        Joint::new(
            "Hips",
            None,
            Mat4::from_translation(Vec3::new(0.0, 1.0 * scale, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "Spine",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 0.3 * scale, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "UpperArm",
            Some(1),
            Mat4::from_translation(Vec3::new(0.2 * scale, 0.25 * scale, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_UpperLeg",
            Some(0),
            Mat4::from_translation(Vec3::new(-0.1 * scale, 0.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_LowerLeg",
            Some(3),
            Mat4::from_translation(Vec3::new(0.0, -0.5 * scale, 0.02 * scale)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "L_Foot",
            Some(4),
            Mat4::from_translation(Vec3::new(0.0, -0.5 * scale, -0.02 * scale)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_UpperLeg",
            Some(0),
            Mat4::from_translation(Vec3::new(0.1 * scale, 0.0, 0.0)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_LowerLeg",
            Some(6),
            Mat4::from_translation(Vec3::new(0.0, -0.5 * scale, 0.02 * scale)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "R_Foot",
            Some(7),
            Mat4::from_translation(Vec3::new(0.0, -0.5 * scale, -0.02 * scale)),
            Mat4::IDENTITY,
        ),
    ])
}

#[test]
fn rig_avatar_retargeting_handles_rest_pose_roll_and_root_scale() {
    let src_skel = make_standing_biped(1.0);
    // Target is 1.5x taller AND has a 45-degree bone roll baked into UpperArm rest pose!
    let mut dst_skel = make_standing_biped(1.5);
    dst_skel.joints[2].local_bind_pose =
        Mat4::from_rotation_translation(Quat::from_rotation_z(0.75), Vec3::new(0.3, 0.375, 0.0));

    let src_mappings = vec![
        RigBoneMapping::new(HumanoidBoneRole::Hips, 0),
        RigBoneMapping::new(HumanoidBoneRole::Spine, 1),
        RigBoneMapping::new(HumanoidBoneRole::RightUpperArm, 2),
    ];
    let dst_mappings = src_mappings.clone();
    let src_avatar = RigAvatar::from_mappings(&src_skel, src_mappings);
    let dst_avatar = RigAvatar::from_mappings(&dst_skel, dst_mappings);

    assert!((dst_avatar.root_scale_from(&src_avatar) - 1.5).abs() < 1e-4);

    // Animate source: Hips lifts +0.10 m and UpperArm raises +90 degrees around global X.
    let mut src_pose = PoseBuffer::default();
    src_pose.reset_to_bind_pose(&src_skel, 0);
    src_pose.joints[0].translation.y += 0.10;
    src_pose.joints[2].rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);

    let mut dst_pose = PoseBuffer::default();
    let mut scratch = RetargetScratch::default();
    retarget_pose_into(
        &src_avatar,
        &src_skel,
        &src_pose,
        &dst_avatar,
        &dst_skel,
        &mut dst_pose,
        &mut scratch,
    );

    // Hips offset scales by root_scale = 1.5 (`1.50 + 0.10 * 1.50 = 1.65 m`).
    assert!((dst_pose.joints[0].translation.y - 1.65).abs() < 1e-4);
    // Unscaled Spine keeps its target bind segment length (`0.45 m`), NOT source's `0.30 m`!
    assert!((dst_pose.joints[1].translation.y - 0.45).abs() < 1e-4);

    // Verify world-space rest delta of UpperArm transferred identically despite target rest roll!
    let src_globals = src_skel.evaluate_global_transforms(
        &src_pose
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    let dst_globals = dst_skel.evaluate_global_transforms(
        &dst_pose
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    let (_, src_anim_g, _) = src_globals[2].to_scale_rotation_translation();
    let (_, dst_anim_g, _) = dst_globals[2].to_scale_rotation_translation();
    let src_delta = src_anim_g * src_avatar.rest_global_rotations[2].conjugate();
    let dst_delta = dst_anim_g * dst_avatar.rest_global_rotations[2].conjugate();
    assert!(src_delta.angle_between(dst_delta) < 1e-3);

    // Also test offline clip retargeting scales RootMotionTrack by `1.5`.
    let mut src_clip = AnimationClipAsset::new(ae_animator::StableClipId(88), "Step", 1.0);
    src_clip.root_motion_track = Some(RootMotionTrack {
        translation: VectorTrack {
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: 1.0,
                    value: Vec3::new(0.0, 0.0, 2.0),
                },
            ],
            interpolation: Interpolation::Linear,
        },
        rotation: RotationTrack::default(),
    });
    src_clip.joint_tracks.push(JointTransformTracks {
        joint_index: 2,
        joint_name: "UpperArm".to_owned(),
        translation: None,
        rotation: Some(RotationTrack {
            keyframes: vec![Keyframe {
                time: 0.5,
                value: Quat::from_rotation_x(0.8),
            }],
            interpolation: Interpolation::Step,
        }),
        scale: None,
    });
    let baked_dst = retarget_clip_asset(
        &src_clip,
        &src_avatar,
        &src_skel,
        &dst_avatar,
        &dst_skel,
        30.0,
    );
    let rm_end = baked_dst.root_motion_track.unwrap().translation.sample(1.0);
    assert!((rm_end.z - 3.0).abs() < 1e-4);
    assert!((retarget_root_translation(&src_avatar, &dst_avatar, Vec3::Z).z - 1.5).abs() < 1e-4);
}

#[test]
fn biped_pelvis_offset_and_feet_two_bone_ik_staircase_test3() {
    let skel = make_standing_biped(1.0);
    let mut pose = PoseBuffer::default();
    pose.reset_to_bind_pose(&skel, 0);
    let mut scratch = IkSolveScratch::default();

    // Staircase step scenario: Left foot drops down to y = -0.25m, Right foot climbs step +0.20m!
    // Wait: both feet originally at y = 0.0m -> hips must drop >= 0.25m so Left leg reaches -0.25m
    // while Right leg bends up to +0.20m via TwoBoneIkSolver!
    let left_step_y = -0.25f32;
    let right_step_y = 0.20f32;
    let pelvis_drop = solve_biped_pelvis_and_feet_ik(
        &skel,
        Mat4::IDENTITY,
        &BipedPelvisIkParams {
            hips_joint: 0,
            left_upper_leg: 3,
            left_lower_leg: 4,
            left_foot: 5,
            right_upper_leg: 6,
            right_lower_leg: 7,
            right_foot: 8,
            left_ground_y: Some(left_step_y),
            right_ground_y: Some(right_step_y),
            ankle_height: 0.0,
            max_pelvis_drop: 0.6,
            max_pelvis_lift: 0.2,
            knee_pole_dir: Vec3::Z,
            weight: 1.0,
        },
        &mut pose,
        &mut scratch,
    );
    assert!(pelvis_drop < -0.24);

    let globals = skel
        .evaluate_global_transforms(&pose.joints.iter().map(|j| j.to_mat4()).collect::<Vec<_>>());
    let l_foot_y = globals[5].w_axis.y;
    let r_foot_y = globals[8].w_axis.y;
    assert!(
        (l_foot_y - left_step_y).abs() < 0.005,
        "left foot y={l_foot_y} missed step {left_step_y} by >= 5mm"
    );
    assert!(
        (r_foot_y - right_step_y).abs() < 0.005,
        "right foot y={r_foot_y} missed step {right_step_y} by >= 5mm"
    );
}

#[test]
fn fabrik_ccd_aim_multiparent_and_damped_constraints() {
    // 4-joint vertical chain (0 -> 1 -> 2 -> 3, length = 3.0m along +Y).
    let skel = Skeleton::from_joints(vec![
        Joint::new("J0", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "J1",
            Some(0),
            Mat4::from_translation(Vec3::Y),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "J2",
            Some(1),
            Mat4::from_translation(Vec3::Y),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "J3",
            Some(2),
            Mat4::from_translation(Vec3::Y),
            Mat4::IDENTITY,
        ),
    ]);
    let mut pose_fabrik = PoseBuffer::default();
    pose_fabrik.reset_to_bind_pose(&skel, 0);
    let mut pose_ccd = pose_fabrik.clone();
    let mut scratch = IkSolveScratch::default();

    let target = Vec3::new(1.5, 1.8, 0.4);
    FabrikSolver::solve_into(
        &skel,
        &[0, 1, 2, 3],
        target,
        24,
        1e-4,
        &mut pose_fabrik,
        &mut scratch,
    );
    let g_fab = skel.evaluate_global_transforms(
        &pose_fabrik
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    assert!((g_fab[3].w_axis.truncate() - target).length() < 0.005);

    CcdSolver::solve_into(
        &skel,
        &[0, 1, 2, 3],
        target,
        24,
        1e-4,
        &mut pose_ccd,
        &mut scratch,
    );
    let g_ccd = skel.evaluate_global_transforms(
        &pose_ccd
            .joints
            .iter()
            .map(|j| j.to_mat4())
            .collect::<Vec<_>>(),
    );
    assert!((g_ccd[3].w_axis.truncate() - target).length() < 0.01);

    // AimConstraint: rotate joint 0 (`+Z` forward) toward `(1.0, 0.0, 1.0)`.
    let mut pose_aim = PoseBuffer::default();
    pose_aim.reset_to_bind_pose(&skel, 0);
    AimConstraint {
        joint_index: 0,
        local_aim_axis: Vec3::Z,
        target_model_pos: Vec3::new(2.0, 0.0, 2.0),
        weight: 1.0,
    }
    .apply_into(&skel, &mut pose_aim, &mut scratch);
    let forward = pose_aim.joints[0].rotation * Vec3::Z;
    assert!((forward - Vec3::new(1.0, 0.0, 1.0).normalize()).length() < 1e-4);

    // MultiParentConstraint + DampedTransformConstraint
    let mut pose_mp = PoseBuffer::default();
    pose_mp.reset_to_bind_pose(&skel, 0);
    apply_multi_parent_constraint(
        &skel,
        0,
        &[
            (Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0)), 0.5),
            (Mat4::from_translation(Vec3::new(4.0, 0.0, 0.0)), 0.5),
        ],
        1.0,
        &mut pose_mp,
        &mut scratch,
    );
    assert!((pose_mp.joints[0].translation.x - 2.0).abs() < 1e-4);

    let mut damped = DampedTransformConstraint::default();
    pose_mp.joints[0].translation = Vec3::ZERO;
    damped.update_into(0, 0.2, 0.05, &mut pose_mp);
    pose_mp.joints[0].translation = Vec3::new(10.0, 0.0, 0.0);
    damped.update_into(0, 0.2, 0.05, &mut pose_mp);
    assert!(pose_mp.joints[0].translation.x > 0.5 && pose_mp.joints[0].translation.x < 9.5);

    // Negative / NaN edge protection.
    pose_mp.joints[0].translation = Vec3::new(10.0, 0.0, 0.0);
    damped.update_into(0, f32::NAN, f32::NAN, &mut pose_mp);
    assert!(pose_mp.joints[0].translation.is_finite());
}

#[test]
fn spring_bone_collider_twist_distribution_and_physics_pose_blend() {
    // Chain: Spine(0) -> HairRoot(1) -> HairMid(2) -> HairTip(3) extending along +Z
    let skel = Skeleton::from_joints(vec![
        Joint::new("HeadCenter", None, Mat4::IDENTITY, Mat4::IDENTITY),
        Joint::new(
            "HairRoot",
            Some(0),
            Mat4::from_translation(Vec3::new(0.0, 0.2, 0.15)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "HairMid",
            Some(1),
            Mat4::from_translation(Vec3::new(0.0, 0.0, 0.3)),
            Mat4::IDENTITY,
        ),
        Joint::new(
            "HairTip",
            Some(2),
            Mat4::from_translation(Vec3::new(0.0, 0.0, 0.3)),
            Mat4::IDENTITY,
        ),
    ]);
    let mut pose = PoseBuffer::default();
    pose.reset_to_bind_pose(&skel, 0);

    let mut solver = SpringBoneSolver::new();
    let chains = [SpringBoneChain {
        joints: vec![1, 2, 3],
        stiffness: 0.05,
        damping: 0.2,
        gravity: Vec3::new(0.0, -9.81, 0.0),
        bone_radius: 0.02,
    }];
    // Shoulder/back sphere positioned beneath hair chain path (`y=-0.05, z=0.40`).
    let collider_center = Vec3::new(0.0, -0.05, 0.40);
    let colliders = [SpringColliderSphere {
        parent_joint: Some(0),
        local_offset: collider_center,
        radius: 0.16,
    }];
    let mut scratch = IkSolveScratch::default();

    for _ in 0..35 {
        solver.step_into(
            &skel,
            &chains,
            &colliders,
            1.0 / 60.0,
            &mut pose,
            &mut scratch,
        );
    }
    let globals = skel
        .evaluate_global_transforms(&pose.joints.iter().map(|j| j.to_mat4()).collect::<Vec<_>>());
    let mid_pos = globals[2].w_axis.truncate();
    assert!(
        mid_pos.y < 0.18,
        "gravity should pull spring chain downward: {mid_pos:?}"
    );
    let dist_to_collider = (mid_pos - collider_center).length();
    assert!(
        dist_to_collider >= 0.175,
        "sphere collider failed to deflect spring joint outside radius: dist={dist_to_collider}"
    );

    // Twist distribution: rotate source joint 2 around +Z by 1.2 rad; target joint 1 takes 50%.
    pose.reset_to_bind_pose(&skel, 0);
    let wrist_twist = Quat::from_rotation_z(1.2);
    let (_, extracted_twist) =
        decompose_swing_twist(wrist_twist * Quat::from_rotation_x(0.4), Vec3::Z);
    assert!(extracted_twist.angle_between(wrist_twist) < 0.5);

    pose.joints[2].rotation = wrist_twist;
    apply_twist_distribution(
        &skel,
        &[TwistBoneSpec {
            source_joint: 2,
            target_joint: 1,
            twist_axis: Vec3::Z,
            weight: 0.5,
        }],
        &mut pose,
    );
    assert!(
        (pose.joints[1]
            .rotation
            .angle_between(Quat::from_rotation_z(0.6)))
        .abs()
            < 1e-4
    );

    // Active ragdoll PhysicsPoseBlend masked cleanly to upper hair segment (joint 3 only).
    let mut phys_pose = pose.clone();
    phys_pose.joints[0].translation = Vec3::new(99.0, 0.0, 0.0);
    phys_pose.joints[3].translation = Vec3::new(1.0, 2.0, 3.0);
    let mask = JointMask::from_weights(vec![0.0, 0.0, 0.0, 1.0]);
    blend_physics_pose_into(&mut pose, &phys_pose, 0.5, Some(&mask));
    assert_eq!(pose.joints[0].translation, Vec3::ZERO);
    assert!((pose.joints[3].translation - Vec3::new(0.5, 1.0, 1.65)).length() < 1e-4);

    // Fault injection: NaN weight leaves pose unmodified cleanly.
    let snapshot = SampledJointPose { ..pose.joints[3] };
    blend_physics_pose_into(&mut pose, &phys_pose, f32::NAN, Some(&mask));
    assert_eq!(pose.joints[3], snapshot);
}
