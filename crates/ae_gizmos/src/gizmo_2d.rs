// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure planar `Vec2` 2D viewport transform gizmo types and state machine.
//!
//! Strictly decoupled from 3D ray/torus/billboard logic and GPU pipelines so 2D editors and
//! runtimes carry zero 3D gizmo overhead.

pub mod core;
pub mod drag;
pub mod geometry;
pub mod picking;
pub mod types;

pub use core::Gizmo2D;
pub use types::{ActiveAxis2D, Gizmo2DDelta, Gizmo2DScreenMetrics};
