// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU uniform descriptor and sanitization logic for physically-based HDR mip-chain bloom.

use crate::targets::sanitize_bloom_intensity;
use bytemuck::{Pod, Zeroable};

/// Default soft-knee luminance threshold above which highlights enter the bloom pyramid.
pub const DEFAULT_BLOOM_THRESHOLD: f32 = 0.90;

/// Default normalized soft-knee smoothness factor (`[0.0, 1.0]`).
pub const DEFAULT_BLOOM_KNEE: f32 = 0.50;

/// Default upsample tent filter sample offset radius in source mip texels.
pub const DEFAULT_BLOOM_FILTER_RADIUS: f32 = 1.0;

/// Default upper HDR luminance clamp in the prefilter pass protecting against fireflies and overflow.
pub const DEFAULT_BLOOM_CLAMP_MAX: f32 = 64.0;

/// Default per-mip energy scatter factor (`[0.0, 1.0]`) during progressive upsampling.
pub const DEFAULT_BLOOM_SCATTER: f32 = 0.65;

/// GPU-aligned uniform payload consumed by bloom prefilter, upsample, and composite shaders.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct BloomParams {
    /// Final additive bloom contribution multiplier (`>= 0.0`).
    pub intensity: f32,
    /// Minimum HDR luminance before soft-knee extraction begins (`>= 0.0`).
    pub threshold: f32,
    /// Soft-knee transition width normalized around `threshold` (`[0.0, 1.0]`).
    pub knee: f32,
    /// Tent filter sampling offset radius in texels (`>= 0.0`).
    pub filter_radius: f32,
    /// Maximum sanitized HDR luminance clamped prior to Karis averaging (`>= 1.0`).
    pub clamp_max: f32,
    /// Per-level progressive upsample scatter multiplier (`[0.0, 1.0]`).
    pub scatter: f32,
    /// Scene exposure multiplier applied prior to tonemapping (`>= 0.0`).
    pub exposure: f32,
    /// Reserved alignment padding to satisfy 16-byte WebGPU uniform block rules.
    pub _pad: f32,
}

impl Default for BloomParams {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl BloomParams {
    /// Constructs default physically calibrated bloom parameters scaled by `intensity`.
    #[must_use]
    pub const fn new(intensity: f32) -> Self {
        Self {
            intensity: sanitize_bloom_intensity(intensity),
            threshold: DEFAULT_BLOOM_THRESHOLD,
            knee: DEFAULT_BLOOM_KNEE,
            filter_radius: DEFAULT_BLOOM_FILTER_RADIUS,
            clamp_max: DEFAULT_BLOOM_CLAMP_MAX,
            scatter: DEFAULT_BLOOM_SCATTER,
            exposure: 1.0,
            _pad: 0.0,
        }
    }

    /// Sanitizes all scalar fields against non-finite (`NaN`/`Inf`) and out-of-range inputs.
    #[must_use]
    pub const fn sanitized(self) -> Self {
        Self {
            intensity: sanitize_bloom_intensity(self.intensity),
            threshold: sanitize_non_negative(self.threshold, DEFAULT_BLOOM_THRESHOLD),
            knee: sanitize_unit(self.knee, DEFAULT_BLOOM_KNEE),
            filter_radius: sanitize_non_negative(self.filter_radius, DEFAULT_BLOOM_FILTER_RADIUS),
            clamp_max: sanitize_min(self.clamp_max, 1.0, DEFAULT_BLOOM_CLAMP_MAX),
            scatter: sanitize_unit(self.scatter, DEFAULT_BLOOM_SCATTER),
            exposure: sanitize_non_negative(self.exposure, 1.0),
            _pad: 0.0,
        }
    }
}

const fn sanitize_non_negative(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        if value > 0.0 { value } else { 0.0 }
    } else {
        fallback
    }
}

const fn sanitize_unit(value: f32, fallback: f32) -> f32 {
    if !value.is_finite() {
        fallback
    } else if value < 0.0 {
        0.0
    } else if value > 1.0 {
        1.0
    } else {
        value
    }
}

const fn sanitize_min(value: f32, min_val: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        if value < min_val { min_val } else { value }
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::{BloomParams, DEFAULT_BLOOM_CLAMP_MAX, DEFAULT_BLOOM_THRESHOLD};

    #[test]
    fn test_bloom_params_layout_and_sanitization() {
        assert_eq!(std::mem::size_of::<BloomParams>(), 32);
        let malformed = BloomParams {
            intensity: -2.0,
            threshold: f32::NAN,
            knee: 4.5,
            filter_radius: -1.0,
            clamp_max: 0.25,
            scatter: f32::NEG_INFINITY,
            exposure: -0.5,
            _pad: 99.0,
        };
        let clean = malformed.sanitized();
        assert_eq!(clean.intensity, 0.0);
        assert_eq!(clean.threshold, DEFAULT_BLOOM_THRESHOLD);
        assert_eq!(clean.knee, 1.0);
        assert_eq!(clean.filter_radius, 0.0);
        assert_eq!(clean.clamp_max, 1.0);
        assert_eq!(clean.scatter, super::DEFAULT_BLOOM_SCATTER);
        assert_eq!(clean.exposure, 0.0);
        assert_eq!(clean._pad, 0.0);

        let valid = BloomParams::new(1.5).sanitized();
        assert_eq!(valid.intensity, 1.5);
        assert_eq!(valid.clamp_max, DEFAULT_BLOOM_CLAMP_MAX);
    }
}