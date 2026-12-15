// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end headless gameplay parity integration suite spanning Sprite2D, Animator,
//! Physics2D, scripting VMs (`RhaiBackend` and `WasmiBackend`), and `SimulationHost`.

#![cfg(all(
    feature = "gameplay",
    feature = "2d",
    feature = "script-wasmi",
    feature = "script-rhai"
))]

#[path = "gameplay_parity/determinism_parity_gate.rs"]
mod determinism_parity_gate;
#[path = "gameplay_parity/dynamic_joints.rs"]
mod dynamic_joints;
#[path = "gameplay_parity/harness.rs"]
mod harness;
#[path = "gameplay_parity/physics_overlap_despawn.rs"]
mod physics_overlap_despawn;
#[path = "gameplay_parity/sprite_animator.rs"]
mod sprite_animator;
