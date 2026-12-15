// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wireframe collider shape generators and debug line vertex POD types.

pub mod convex_hull;
pub mod planar;
pub mod root_motion;
pub mod shapes;
pub mod vertex;

pub use convex_hull::{ConvexHullWireframe, build_convex_hull_wireframe};
pub use planar::DebugShapes2D;
pub use root_motion::{RootMotionTrailPoint, RootMotionWarpGizmoMarker};
pub use shapes::{DebugArcParams, DebugCircleParams, DebugShapes};
pub use vertex::DebugLineVertex;
