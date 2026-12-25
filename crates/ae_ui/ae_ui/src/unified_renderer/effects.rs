// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen layer compositing, Kawase backdrop blur, SDF/stencil mask stacks, retained layers,
//! vector paint effects, and custom shader effect passes.

pub mod backdrop_blur;
pub mod layer_composite;
pub(crate) mod layer_composite_gpu;
pub(crate) mod layer_plan_ops;
pub(crate) mod mask_layer_planner;
pub mod mask_stack;
pub mod paint_effects;
pub(crate) mod paint_plan_ops;
pub mod retained_layer;
mod retained_layer_hash;
pub mod shader_effect;
