// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Auto-exposure configuration, 16-byte GPU uniform layout, and EV calibration helpers.

use bytemuck::{Pod, Zeroable};

/// Fixed bucket count for the Stage 7 log2-luminance compute histogram pass.
pub const HISTOGRAM_BIN_COUNT: usize = 64;

/// Standard middle-gray calibration key (`18%` reflectance) mapping adapted luminance to linear exposure.
pub const MIDDLE_GRAY_KEY: f32 = 0.18;

/// Default minimum log2 luminance (`EV`) clamped into histogram bin `0`.
pub const DEFAULT_AUTO_EXPOSURE_MIN_EV: f32 = -6.0;

/// Default maximum log2 luminance (`EV`) clamped into histogram bin `63`.
pub const DEFAULT_AUTO_EXPOSURE_MAX_EV: f32 = 12.0;

/// Default lower percentile trimming darkest pixels out of average luminance (`[0.0, 0.95]`).
pub const DEFAULT_AUTO_EXPOSURE_LOW_PERCENT: f32 = 0.40;

/// Default upper percentile trimming extreme sun/specular fireflies (`[0.05, 1.0]`).
pub const DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT: f32 = 0.92;

/// Default dark-to-bright adaptation rate (`EV/sec` exponential rate constant).
pub const DEFAULT_ADAPTATION_SPEED_UP: f32 = 3.0;

/// Default bright-to-dark adaptation rate (`EV/sec` exponential rate constant).
pub const DEFAULT_ADAPTATION_SPEED_DOWN: f32 = 1.0;

const DELTA_TIME_MAX_SECS: f32 = 0.25;

/// Per-frame compute auto-exposure configuration consumed by [`crate::exposure::AutoExposurePass`].
///
/// When `enabled` is `false`, histogram and adaptation compute passes are skipped cleanly (`0.0 ms` GPU cost)
/// and exposure stays at fixed camera calibration (`multiplier = 1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoExposureConfig {
    /// Enables GPU 64-bin log-luminance histogram analysis and temporal adaptation.
    pub enabled: bool,
    /// Minimum scene log2 luminance clamped before binning (`[-12.0, 16.0]`).
    pub min_ev: f32,
    /// Maximum scene log2 luminance clamped before binning (`[min_ev + 0.5, 20.0]`).
    pub max_ev: f32,
    /// Lower cumulative percentile cutoff excluding shadows from eye adaptation (`[0.0, 0.95]`).
    pub low_percent: f32,
    /// Upper cumulative percentile cutoff excluding specular spikes (`[low_percent + 0.02, 1.0]`).
    pub high_percent: f32,
    /// Adaptation rate when transitioning from dark to bright environments (`[0.05, 20.0]`).
    pub speed_up: f32,
    /// Adaptation rate when transitioning from bright to dark environments (`[0.05, 20.0]`).
    pub speed_down: f32,
    /// Artistic EV exposure compensation applied on top of calibrated middle gray (`[-6.0, 6.0]`).
    pub compensation_ev: f32,
}

impl Default for AutoExposureConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            min_ev: DEFAULT_AUTO_EXPOSURE_MIN_EV,
            max_ev: DEFAULT_AUTO_EXPOSURE_MAX_EV,
            low_percent: DEFAULT_AUTO_EXPOSURE_LOW_PERCENT,
            high_percent: DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT,
            speed_up: DEFAULT_ADAPTATION_SPEED_UP,
            speed_down: DEFAULT_ADAPTATION_SPEED_DOWN,
            compensation_ev: 0.0,
        }
    }
}

impl AutoExposureConfig {
    /// Returns a disabled configuration bypassing GPU histogram/adapt compute passes.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            min_ev: DEFAULT_AUTO_EXPOSURE_MIN_EV,
            max_ev: DEFAULT_AUTO_EXPOSURE_MAX_EV,
            low_percent: DEFAULT_AUTO_EXPOSURE_LOW_PERCENT,
            high_percent: DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT,
            speed_up: DEFAULT_ADAPTATION_SPEED_UP,
            speed_down: DEFAULT_ADAPTATION_SPEED_DOWN,
            compensation_ev: 0.0,
        }
    }

    /// Returns a copy with all continuous scalars sanitized against `NaN`/`Inf` and ordering inversions.
    #[must_use]
    pub const fn sanitized(self) -> Self {
        let min_ev = sanitize_clamped(self.min_ev, -12.0, 16.0, DEFAULT_AUTO_EXPOSURE_MIN_EV);
        let raw_max = if self.max_ev.is_finite() {
            self.max_ev
        } else {
            DEFAULT_AUTO_EXPOSURE_MAX_EV
        };
        let max_ev = raw_max.clamp(min_ev + 0.5, 20.0);

        let low_percent = sanitize_clamped(
            self.low_percent,
            0.0,
            0.95,
            DEFAULT_AUTO_EXPOSURE_LOW_PERCENT,
        );
        let raw_high = if self.high_percent.is_finite() {
            self.high_percent
        } else {
            DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT
        };
        let high_percent = raw_high.clamp(low_percent + 0.02, 1.0);

        let speed_up = sanitize_clamped(self.speed_up, 0.05, 20.0, DEFAULT_ADAPTATION_SPEED_UP);
        let speed_down =
            sanitize_clamped(self.speed_down, 0.05, 20.0, DEFAULT_ADAPTATION_SPEED_DOWN);
        let compensation_ev = sanitize_clamped(self.compensation_ev, -6.0, 6.0, 0.0);

        Self {
            enabled: self.enabled,
            min_ev,
            max_ev,
            low_percent,
            high_percent,
            speed_up,
            speed_down,
            compensation_ev,
        }
    }

    /// Compiles this configuration and clamped `delta_time` into a WGSL-aligned [`AutoExposureUniform`].
    #[must_use]
    pub fn to_uniform(self, delta_time: f32) -> AutoExposureUniform {
        let clean = self.sanitized();
        let safe_dt = if delta_time.is_finite() && delta_time > 0.0 {
            delta_time.min(DELTA_TIME_MAX_SECS)
        } else {
            0.0
        };
        let log_lum_range = (clean.max_ev - clean.min_ev).max(0.5);
        AutoExposureUniform {
            min_log_lum: clean.min_ev,
            inv_log_lum_range: 1.0 / log_lum_range,
            log_lum_range,
            delta_time: safe_dt,
            speed_up: clean.speed_up,
            speed_down: clean.speed_down,
            low_percent: clean.low_percent,
            high_percent: clean.high_percent,
            key_value: MIDDLE_GRAY_KEY * clean.compensation_ev.exp2(),
            min_luminance: clean.min_ev.exp2(),
            max_luminance: clean.max_ev.exp2(),
            enabled: u32::from(clean.enabled),
        }
    }
}

/// GPU-aligned uniform payload (`48` bytes / 3×vec4) driving auto-exposure histogram and adaptation passes.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct AutoExposureUniform {
    /// Minimum log2 luminance (`min_ev`) mapped to bin `0`.
    pub min_log_lum: f32,
    /// Reciprocal log2 luminance span `1.0 / (max_ev - min_ev)`.
    pub inv_log_lum_range: f32,
    /// Log2 luminance span `(max_ev - min_ev)` for bin center reconstruction.
    pub log_lum_range: f32,
    /// Frame time step clamped to `[0.0, 0.25]` seconds.
    pub delta_time: f32,
    /// Adaptation rate constant when luminance rises.
    pub speed_up: f32,
    /// Adaptation rate constant when luminance drops.
    pub speed_down: f32,
    /// Lower cumulative pixel percentile cutoff `[0.0, 0.95]`.
    pub low_percent: f32,
    /// Upper cumulative pixel percentile cutoff `[low_percent + 0.02, 1.0]`.
    pub high_percent: f32,
    /// Target middle-gray calibration key scaled by `2^compensation_ev`.
    pub key_value: f32,
    /// Minimum clamped luminance floor `2^min_ev`.
    pub min_luminance: f32,
    /// Maximum clamped luminance ceiling `2^max_ev`.
    pub max_luminance: f32,
    /// Non-zero when live GPU adaptation is enabled; `0` maintains unity exposure (`1.0`).
    pub enabled: u32,
}

/// GPU-resident auto-exposure state buffer (`16` bytes / 1×vec4) written by compute adaptation
/// and consumed directly as a `@uniform` inside bloom prefilter and composite shaders.
///
/// Eliminates CPU readbacks and pipeline stalls across all hardware tiers.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuExposureState {
    /// Temporally smoothed scene luminance in linear HDR units.
    pub adapted_luminance: f32,
    /// Final linear multiplier (`key_value / adapted_luminance`) applied prior to tonemapping.
    pub multiplier: f32,
    /// Instantaneous unsmoothed trimmed-histogram luminance target.
    pub target_luminance: f32,
    /// Instantaneous frame EV100 estimate (`log2(target_luminance / 0.125)`).
    pub current_ev: f32,
}

impl GpuExposureState {
    /// Neutral initial GPU state yielding exact `1.0` linear exposure modulation.
    #[must_use]
    pub const fn unity() -> Self {
        Self {
            adapted_luminance: MIDDLE_GRAY_KEY,
            multiplier: 1.0,
            target_luminance: MIDDLE_GRAY_KEY,
            current_ev: 0.526_068_8,
        }
    }
}

/// Estimates static GPU buffer VRAM footprint (bytes) for auto-exposure buffers.
#[must_use]
pub const fn estimate_auto_exposure_vram_bytes() -> usize {
    HISTOGRAM_BIN_COUNT * std::mem::size_of::<u32>()
        + std::mem::size_of::<AutoExposureUniform>()
        + std::mem::size_of::<GpuExposureState>()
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
        AutoExposureConfig, AutoExposureUniform, DEFAULT_ADAPTATION_SPEED_DOWN,
        DEFAULT_ADAPTATION_SPEED_UP, DEFAULT_AUTO_EXPOSURE_MAX_EV, DEFAULT_AUTO_EXPOSURE_MIN_EV,
        GpuExposureState, MIDDLE_GRAY_KEY, estimate_auto_exposure_vram_bytes,
    };

    #[test]
    fn test_auto_exposure_gpu_abi_alignment_and_unity_state() {
        assert_eq!(std::mem::size_of::<AutoExposureUniform>(), 48);
        assert_eq!(std::mem::size_of::<AutoExposureUniform>() % 16, 0);
        assert_eq!(std::mem::size_of::<GpuExposureState>(), 16);
        assert_eq!(std::mem::size_of::<GpuExposureState>() % 16, 0);
        assert_eq!(estimate_auto_exposure_vram_bytes(), 64 * 4 + 48 + 16);

        let unity = GpuExposureState::unity();
        assert_eq!(unity.multiplier, 1.0);
        assert_eq!(unity.adapted_luminance, MIDDLE_GRAY_KEY);
    }

    #[test]
    fn test_auto_exposure_sanitizes_malformed_and_inverted_bounds() {
        let broken = AutoExposureConfig {
            enabled: true,
            min_ev: 10.0,
            max_ev: 2.0, // Inverted below min_ev!
            low_percent: 0.90,
            high_percent: 0.20, // Inverted below low_percent!
            speed_up: f32::NAN,
            speed_down: -5.0,
            compensation_ev: f32::INFINITY,
        };
        let clean = broken.sanitized();
        assert!(clean.enabled);
        assert_eq!(clean.min_ev, 10.0);
        assert_eq!(clean.max_ev, 10.5);
        assert_eq!(clean.low_percent, 0.90);
        assert!((clean.high_percent - 0.92).abs() < 1e-6);
        assert_eq!(clean.speed_up, DEFAULT_ADAPTATION_SPEED_UP);
        assert_eq!(clean.speed_down, 0.05);
        assert_eq!(clean.compensation_ev, 0.0);

        let non_finite = AutoExposureConfig {
            enabled: false,
            min_ev: f32::NEG_INFINITY,
            max_ev: f32::NAN,
            low_percent: f32::NAN,
            high_percent: f32::INFINITY,
            speed_up: 999.0,
            speed_down: f32::NAN,
            compensation_ev: -99.0,
        };
        let clean_nf = non_finite.sanitized();
        assert_eq!(clean_nf.min_ev, DEFAULT_AUTO_EXPOSURE_MIN_EV);
        assert_eq!(clean_nf.max_ev, DEFAULT_AUTO_EXPOSURE_MAX_EV);
        assert_eq!(clean_nf.speed_up, 20.0);
        assert_eq!(clean_nf.speed_down, DEFAULT_ADAPTATION_SPEED_DOWN);
        assert_eq!(clean_nf.compensation_ev, -6.0);
    }

    #[test]
    fn test_auto_exposure_to_uniform_golden_ev_and_delta_time_guard() {
        let cfg = AutoExposureConfig {
            enabled: true,
            min_ev: -2.0,
            max_ev: 6.0,
            compensation_ev: 1.0,
            ..Default::default()
        };

        // Golden hand calculation:
        // min_luminance = 2^(-2) = 0.25, max_luminance = 2^6 = 64.0
        // key_value = 0.18 * 2^1 = 0.36
        // log_lum_range = 8.0, inv = 0.125
        // delta_time = 2.5s clamped safely to 0.25s cap
        let u = cfg.to_uniform(2.5);
        assert_eq!(u.enabled, 1);
        assert!((u.min_luminance - 0.25).abs() < 1e-6);
        assert!((u.max_luminance - 64.0).abs() < 1e-6);
        assert!((u.key_value - 0.36).abs() < 1e-6);
        assert!((u.log_lum_range - 8.0).abs() < 1e-6);
        assert!((u.inv_log_lum_range - 0.125).abs() < 1e-6);
        assert_eq!(u.delta_time, 0.25);

        // Negative or NaN delta_time collapses safely to 0.0 (zero adaptation jump)
        assert_eq!(cfg.to_uniform(-1.0).delta_time, 0.0);
        assert_eq!(cfg.to_uniform(f32::NAN).delta_time, 0.0);
        assert_eq!(AutoExposureConfig::disabled().to_uniform(0.016).enabled, 0);
    }
}
