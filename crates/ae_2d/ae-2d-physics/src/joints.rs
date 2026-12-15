// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rapier2D `ImpulseJointSet` constraint builders (`builders`) and live ECS lifecycle,
//! sentinel anchor, reaction force/torque telemetry, and break event handling (`system`).

pub mod anchor_config;
pub mod builders;
pub mod dynamic;
pub mod shock_reaction;
pub mod system;

pub use anchor_config::{
    auto_configure_joint_connected_anchor_ecs, joint_world_anchors,
    update_joint_anchor_a_from_world, update_joint_anchor_b_from_world,
};
pub use builders::{build_rapier_joint, compute_connected_anchor_b, spring_coefficients};
pub use dynamic::{
    DynamicJointAttachSpec2D, DynamicJointKind2D, DynamicJointRecord2D, MAX_DYNAMIC_JOINT_EPOCH,
    MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ, attach_dynamic_joint, detach_dynamic_joint,
    next_dynamic_joint_epoch, pack_dynamic_joint_token, set_joint_motor_params,
    set_target_joint_anchor,
};
pub use shock_reaction::{PreStepBodyKinematics2D, snapshot_pre_step_joint_kinematics};
pub use system::{
    JointSystem2D, LiveJointRecord2D, sync_materialized_joints,
    update_joint_reactions_and_breakages,
};
