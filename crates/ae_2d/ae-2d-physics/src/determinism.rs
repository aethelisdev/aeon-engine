// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Build-time determinism profile reporting and `libm`-backed scalar math helpers.

pub use ae_plugin_api::DeterminismProfile2D;

/// Returns the active compile-time determinism profile for this build of `ae-2d-physics`.
#[must_use]
pub const fn build_determinism_profile() -> DeterminismProfile2D {
    if cfg!(feature = "parallel-solver") {
        DeterminismProfile2D::Fast
    } else {
        DeterminismProfile2D::Strict
    }
}

/// Computes `sin(radians)` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn sin_f32(radians: f32) -> f32 {
    libm::sinf(radians)
}

/// Computes `cos(radians)` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn cos_f32(radians: f32) -> f32 {
    libm::cosf(radians)
}

/// Computes `(sin(radians), cos(radians))` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn sincos_f32(radians: f32) -> (f32, f32) {
    libm::sincosf(radians)
}

/// Computes four-quadrant `atan2(y, x)` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn atan2_f32(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// Computes `sqrt(x)` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    libm::sqrtf(x)
}

/// Computes `acos(x)` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn acos_f32(x: f32) -> f32 {
    libm::acosf(x)
}

/// Computes `base^exp` using software `libm` for cross-architecture bit consistency.
#[must_use]
#[inline]
pub fn pow_f32(base: f32, exp: f32) -> f32 {
    libm::powf(base, exp)
}
