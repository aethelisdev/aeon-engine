// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated `Mode2D` Rapier2D runtime state, zero-clone script spatial query adapter,
//! FIFO command drain, and fixed-step simulation orchestration for [`crate::SimulationHost`].

pub mod command_map;
pub mod host;
pub mod player_movement;
pub mod queries;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_scripting_parity;

pub use host::Physics2DRuntimeState;
