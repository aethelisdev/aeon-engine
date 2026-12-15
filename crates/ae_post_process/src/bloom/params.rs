// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU uniform descriptor, selectable tonemapping/blend modes, and sanitization logic
//! for physically-based HDR mip-chain bloom.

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

/// Tonemapping transfer curve applied when resolving linear HDR into display color.
#[repr(u32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TonemapMode {
    /// Stephen Hill Fitted ACES filmic transform preserving highlight saturation without hue skew.
    #[default]
    AcesFitted = 0,
    /// Smooth exponential rolloff (`1 - exp(-x)`) with minimal contrast/hue shaping.
    NeutralExposure = 1,
    /// Linear pass-through clamped to `[0.0, 1.0]` for stylized, pixel-accurate, or pre-graded output.
    None = 2,
    /// Filmic AgX inset-matrix + 6th-order polynomial contrast + punchy chroma rolloff preserving highlight hues.
    AgX = 3,
}

impl TonemapMode {
    /// Converts a raw GPU enum discriminant into [`TonemapMode`], defaulting out-of-range ids to `AcesFitted`.
    #[must_use]
    pub const fn from_u32(raw: u32) -> Self {
        match raw {
            1 => Self::NeutralExposure,
            2 => Self::None,
            3 => Self::AgX,
            _ => Self::AcesFitted,
        }
    }
}

/// Strategy combining upsampled multi-scale HDR bloom energy with the base scene buffer.
#[repr(u32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BloomBlendMode {
    /// Energy-normalized additive halo (`scene + bloom * intensity`).
    #[default]
    Additive = 0,
    /// Physically energy-conserving scatter interpolation (`mix(scene, bloom, intensity * scatter)`).
    EnergyConserving = 1,
}

impl BloomBlendMode {
    /// Converts a raw GPU enum discriminant into [`BloomBlendMode`], defaulting out-of-range ids to `Additive`.
    #[must_use]
    pub const fn from_u32(raw: u32) -> Self {
        match raw {
            1 => Self::EnergyConserving,
            _ => Self::Additive,
        }
    }
}

/// Computes the reciprocal cumulative gain (`1 / sum_{k=0..N-1} scatter^k`) for an N-level bloom pyramid.
///
/// Ensures uniform bloom brightness invariance when viewport resolution alters active mip depth.
#[must_use]
pub fn compute_mip_energy_norm(mip_count: usize, scatter: f32) -> f32 {
    let levels = mip_count.max(1);
    let safe_scatter = sanitize_unit(scatter, DEFAULT_BLOOM_SCATTER);
    let mut sum = 0.0_f32;
    let mut weight = 1.0_f32;
    for _ in 0..levels {
        sum += weight;
        weight *= safe_scatter;
    }
    1.0 / sum.max(1.0)
}

/// GPU-aligned uniform payload (`64` bytes / 4×vec4) controlling bloom and tonemapping.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct BloomParams {
    /// Final bloom contribution multiplier (`>= 0.0`).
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
    /// Reciprocal pyramid gain computed via [`compute_mip_energy_norm`] for mip-count invariance.
    pub energy_norm: f32,
    /// Red channel tint multiplier applied to extracted bloom energy (`[0.0, 16.0]`).
    pub tint_r: f32,
    /// Green channel tint multiplier applied to extracted bloom energy (`[0.0, 16.0]`).
    pub tint_g: f32,
    /// Blue channel tint multiplier applied to extracted bloom energy (`[0.0, 16.0]`).
    pub tint_b: f32,
    /// Active [`TonemapMode`] discriminant (`0 = AcesFitted`, `1 = NeutralExposure`, `2 = None`, `3 = AgX`).
    pub tonemap_mode: u32,
    /// Active [`BloomBlendMode`] discriminant (`0 = Additive`, `1 = EnergyConserving`).
    pub blend_mode: u32,
    /// Non-zero when the final render target performs hardware linear->sRGB conversion.
    pub surface_is_srgb: u32,
    /// Reserved alignment padding satisfying 16-byte WebGPU uniform layout rules.
    pub _pad0: f32,
    /// Reserved alignment padding satisfying 16-byte WebGPU uniform layout rules.
    pub _pad1: f32,
}

impl Default for BloomParams {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl BloomParams {
    /// Constructs default physically calibrated parameters scaled by `intensity`.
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
            energy_norm: 1.0,
            tint_r: 1.0,
            tint_g: 1.0,
            tint_b: 1.0,
            tonemap_mode: TonemapMode::AcesFitted as u32,
            blend_mode: BloomBlendMode::Additive as u32,
            surface_is_srgb: 1,
            _pad0: 0.0,
            _pad1: 0.0,
        }
    }

    /// Sets the RGB bloom tint color without touching shading code.
    #[must_use]
    pub const fn with_tint(mut self, tint: [f32; 3]) -> Self {
        self.tint_r = tint[0];
        self.tint_g = tint[1];
        self.tint_b = tint[2];
        self
    }

    /// Returns a copy calibrated for an active pyramid depth `mip_count` and target sRGB hardware flag.
    #[must_use]
    pub fn calibrated(self, mip_count: usize, surface_is_srgb: bool) -> Self {
        let mut clean = self.sanitized();
        clean.energy_norm = compute_mip_energy_norm(mip_count, clean.scatter);
        clean.surface_is_srgb = u32::from(surface_is_srgb);
        clean
    }

    /// Sanitizes all scalar and enum fields against non-finite (`NaN`/`Inf`) and out-of-range inputs.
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
            energy_norm: sanitize_unit(self.energy_norm, 1.0),
            tint_r: sanitize_clamped(self.tint_r, 0.0, 16.0, 1.0),
            tint_g: sanitize_clamped(self.tint_g, 0.0, 16.0, 1.0),
            tint_b: sanitize_clamped(self.tint_b, 0.0, 16.0, 1.0),
            tonemap_mode: TonemapMode::from_u32(self.tonemap_mode) as u32,
            blend_mode: BloomBlendMode::from_u32(self.blend_mode) as u32,
            surface_is_srgb: if self.surface_is_srgb != 0 { 1 } else { 0 },
            _pad0: 0.0,
            _pad1: 0.0,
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

const fn sanitize_clamped(value: f32, min_val: f32, max_val: f32, fallback: f32) -> f32 {
    if !value.is_finite() {
        fallback
    } else if value < min_val {
        min_val
    } else if value > max_val {
        max_val
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BloomBlendMode, BloomParams, DEFAULT_BLOOM_CLAMP_MAX, DEFAULT_BLOOM_THRESHOLD, TonemapMode,
        compute_mip_energy_norm,
    };

    #[test]
    fn test_bloom_params_layout_and_sanitization() {
        assert_eq!(std::mem::size_of::<BloomParams>(), 64);
        assert_eq!(std::mem::size_of::<BloomParams>() % 16, 0);

        let malformed = BloomParams {
            intensity: -2.0,
            threshold: f32::NAN,
            knee: 4.5,
            filter_radius: -1.0,
            clamp_max: 0.25,
            scatter: f32::NEG_INFINITY,
            exposure: -0.5,
            energy_norm: f32::NAN,
            tint_r: -1.0,
            tint_g: 99.0,
            tint_b: f32::INFINITY,
            tonemap_mode: 999,
            blend_mode: 42,
            surface_is_srgb: 7,
            _pad0: 1.0,
            _pad1: 2.0,
        };
        let clean = malformed.sanitized();
        assert_eq!(clean.intensity, 0.0);
        assert_eq!(clean.threshold, DEFAULT_BLOOM_THRESHOLD);
        assert_eq!(clean.knee, 1.0);
        assert_eq!(clean.filter_radius, 0.0);
        assert_eq!(clean.clamp_max, 1.0);
        assert_eq!(clean.scatter, super::DEFAULT_BLOOM_SCATTER);
        assert_eq!(clean.exposure, 0.0);
        assert_eq!(clean.energy_norm, 1.0);
        assert_eq!([clean.tint_r, clean.tint_g, clean.tint_b], [0.0, 16.0, 1.0]);
        assert_eq!(clean.tonemap_mode, TonemapMode::AcesFitted as u32);
        assert_eq!(clean.blend_mode, BloomBlendMode::Additive as u32);
        assert_eq!(clean.surface_is_srgb, 1);
        assert_eq!([clean._pad0, clean._pad1], [0.0, 0.0]);

        let valid = BloomParams::new(1.5).with_tint([1.1, 0.9, 0.8]).sanitized();
        assert_eq!(valid.intensity, 1.5);
        assert_eq!(valid.clamp_max, DEFAULT_BLOOM_CLAMP_MAX);
        assert_eq!([valid.tint_r, valid.tint_g, valid.tint_b], [1.1, 0.9, 0.8]);
    }

    #[test]
    fn test_compute_mip_energy_norm_invariants_and_modes() {
        assert!((compute_mip_energy_norm(0, 0.65) - 1.0).abs() < 1e-6);
        assert!((compute_mip_energy_norm(1, 0.65) - 1.0).abs() < 1e-6);

        // 6 mips with scatter 0.5 -> gain = 1 + 0.5 + 0.25 + 0.125 + 0.0625 + 0.03125 = 1.96875
        let norm_half = compute_mip_energy_norm(6, 0.5);
        assert!((norm_half - (1.0 / 1.96875)).abs() < 1e-6);

        // Non-finite scatter safely falls back to DEFAULT_BLOOM_SCATTER rather than propagating NaN
        assert!(compute_mip_energy_norm(6, f32::NAN).is_finite());

        let calibrated = BloomParams::new(1.0).calibrated(6, false);
        assert_eq!(calibrated.surface_is_srgb, 0);
        assert!(calibrated.energy_norm > 0.3 && calibrated.energy_norm < 0.4);

        assert_eq!(TonemapMode::from_u32(0), TonemapMode::AcesFitted);
        assert_eq!(TonemapMode::from_u32(1), TonemapMode::NeutralExposure);
        assert_eq!(TonemapMode::from_u32(2), TonemapMode::None);
        assert_eq!(TonemapMode::from_u32(3), TonemapMode::AgX);
        assert_eq!(TonemapMode::from_u32(4), TonemapMode::AcesFitted);
        assert_eq!(TonemapMode::from_u32(u32::MAX), TonemapMode::AcesFitted);
    }
}
