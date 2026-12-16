// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon Gizmos Render Crate
//!
//! WGPU pipeline and [`ae_renderer::render::OverlayRenderer`] implementations
//! for 3D transform gizmos, collider debug wireframes, and 3D entity billboards.

pub mod billboard_renderer;
pub mod debug_renderer;
pub mod gizmo_2d_renderer;
pub mod gizmo_renderer;
pub mod physics_2d_debug;

pub use billboard_renderer::{BillboardPipeline, BillboardPrepareParams, BillboardSystem};
pub use debug_renderer::{DebugCollectParams, DebugRenderer};
pub use gizmo_2d_renderer::Gizmo2DRenderer;
pub use gizmo_renderer::{GizmoOverlayPrepareParams, GizmoRenderer};
pub use physics_2d_debug::emit_physics_2d_debug_lines;
