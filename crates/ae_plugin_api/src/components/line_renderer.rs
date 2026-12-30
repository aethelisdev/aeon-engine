// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared 2D/3D `LineRenderer` ECS component, curves, gradients, and rendering mode descriptors.

pub mod component;
pub mod curves;
pub mod migration;
pub mod types;

#[cfg(test)]
mod tests;

pub use component::{LINE_RENDERER_SCHEMA_VERSION, LineRenderer};
pub use curves::{ColorStop, LineColorGradient, LineTwistCurve, LineWidthCurve, WidthKey};
pub use migration::LineRendererV1;
pub use types::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineCrossSection, LineLightingMode,
    LineMaskInteraction, LinePointAttributes, LineReflectionProbeMode, LineRenderMode,
    LineShadowMode, LineSpace, LineSubdivision, LineTextureMode, LineUvChannel, LineWidthMode,
};
