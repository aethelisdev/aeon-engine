// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Uniform spatial grid partitioning and axis-aligned bounding boxes driven by ECS transforms.

mod grid;
mod sync;
#[cfg(test)]
mod tests;

pub use grid::{AABB, SpatialGrid};
