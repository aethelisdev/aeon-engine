// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Build-time determinism profile reporting, `libm`-backed scalar math helpers, and cross-ISA
//! simulation verification checksums.

pub mod digest;
pub mod scalar;

pub use ae_plugin_api::DeterminismProfile2D;
pub use digest::compute_cross_arch_physics_digest;
pub use scalar::{
    acos_f32, atan2_f32, build_determinism_profile, cos_f32, pow_f32, sin_f32, sincos_f32, sqrt_f32,
};
