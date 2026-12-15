// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rapier2D `ImpulseJointSet` constraint builders (`builders`) and live ECS lifecycle,
//! sentinel anchor, reaction force/torque telemetry, and break event handling (`system`).

pub mod builders;
pub mod system;

pub use builders::{build_rapier_joint, compute_connected_anchor_b, spring_coefficients};
pub use system::{
    JointSystem2D, LiveJointRecord2D, sync_materialized_joints,
    update_joint_reactions_and_breakages,
};
