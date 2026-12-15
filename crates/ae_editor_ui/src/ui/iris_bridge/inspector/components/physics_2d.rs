// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Physics Component Inspector Cards
//!
//! Declarative inspector cards for all 2D physics ECS components (`RigidBody2D`,
//! `Velocity2D`, `ConstantForce2D`, `Collider2D`, `Joint2D`, `Effector2D`, and
//! `CharacterController2D`).

pub mod collider_2d;
pub mod common;
pub mod constant_force_2d;
pub mod effector_2d;
pub mod joint_2d;
pub mod kcc_2d;
pub mod rigidbody_2d;
pub mod velocity_2d;

pub use collider_2d::{draw_collider_2d_card, draw_collider_2d_card_with_settings};
pub use constant_force_2d::draw_constant_force_2d_card;
pub use effector_2d::draw_effector_2d_card;
pub use joint_2d::draw_joint_2d_card;
pub use kcc_2d::draw_character_controller_2d_card;
pub use rigidbody_2d::draw_rigidbody_2d_card;
pub use velocity_2d::draw_velocity_2d_card;
