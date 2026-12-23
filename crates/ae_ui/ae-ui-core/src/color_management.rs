// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Linear color-space conversions, wide-gamut matrices (`sRGB`, `Display P3`, `Rec.2020`), and
//! HDR paper-white nits transfer math shared by headless `ae-ui-core` and GPU `ae_ui` (`U4.2c`).

use serde::{Deserialize, Serialize};

/// Reference white luminance for scRGB linear floating-point framebuffers (`1.0` = `80` nits).
pub const SCRGB_REF_WHITE_NITS: f32 = 80.0;

/// ITU-R BT.2408 default SDR graphics paper-white luminance in HDR mastering environments.
pub const DEFAULT_HDR_PAPER_WHITE_NITS: f32 = 203.0;

/// ST 2084 (PQ) peak encoding luminance ceiling in nits.
pub const PQ_MAX_NITS: f32 = 10_000.0;

/// Color gamut primaries targeting the active UI render target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiColorGamut {
    /// Standard Rec.709 / sRGB primaries (`[1,1,1]` identity conversion).
    #[default]
    Srgb,
    /// Wide-gamut Display P3 primaries (D65 white point).
    DisplayP3,
    /// Ultra-wide ITU-R BT.2020 primaries (D65 white point).
    Rec2020,
}

/// Output transfer mode controlling linear blending and HDR encoding in unified UI shaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiColorSpace {
    /// Legacy/SDR passthrough preserving exact input/golden values (`scale = 1.0`).
    #[default]
    SdrPassthrough,
    /// Linear working-space output with gamut conversion and optional `paper_white_nits` scale.
    Linear,
    /// Extended linear scRGB (`Rgba16Float`), where `1.0` = `80 nits` and paper white scales linearly.
    HdrScrgb,
    /// Perceptual Quantizer (SMPTE ST 2084 / PQ) absolute luminance output encoded to `[0, 1]`.
    HdrPq,
}

/// Per-submission HDR paper-white and wide-gamut configuration consumed by `UnifiedUiRenderer`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiHdrConfig {
    /// Active target transfer function.
    pub color_space: UiColorSpace,
    /// Active target primary gamut.
    pub gamut: UiColorGamut,
    /// Graphics paper-white reference luminance in nits (`80.0..=1000.0`).
    pub paper_white_nits: f32,
    /// Peak display luminance ceiling in nits (`paper_white_nits..=10000.0`).
    pub peak_luminance_nits: f32,
}

impl Default for UiHdrConfig {
    fn default() -> Self {
        Self::SDR_IDENTITY
    }
}

impl UiHdrConfig {
    /// Default SDR passthrough preserving existing golden snapshot byte values unchanged.
    pub const SDR_IDENTITY: Self = Self {
        color_space: UiColorSpace::SdrPassthrough,
        gamut: UiColorGamut::Srgb,
        paper_white_nits: DEFAULT_HDR_PAPER_WHITE_NITS,
        peak_luminance_nits: 1000.0,
    };

    /// Constructs an extended linear scRGB HDR configuration targeting `paper_white_nits`.
    #[must_use]
    pub const fn hdr_scrgb(paper_white_nits: f32, gamut: UiColorGamut) -> Self {
        Self {
            color_space: UiColorSpace::HdrScrgb,
            gamut,
            paper_white_nits,
            peak_luminance_nits: 1000.0,
        }
    }

    /// Constructs a ST 2084 PQ HDR configuration targeting `paper_white_nits` and `peak_nits`.
    #[must_use]
    pub const fn hdr_pq(paper_white_nits: f32, peak_nits: f32, gamut: UiColorGamut) -> Self {
        Self {
            color_space: UiColorSpace::HdrPq,
            gamut,
            paper_white_nits,
            peak_luminance_nits: peak_nits,
        }
    }

    /// Returns a sanitized copy with finite, clamped luminance bounds.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let paper = if self.paper_white_nits.is_finite() {
            self.paper_white_nits.clamp(SCRGB_REF_WHITE_NITS, 1000.0)
        } else {
            DEFAULT_HDR_PAPER_WHITE_NITS
        };
        let peak = if self.peak_luminance_nits.is_finite() {
            self.peak_luminance_nits.clamp(paper, PQ_MAX_NITS)
        } else {
            paper.max(1000.0)
        };
        Self {
            color_space: self.color_space,
            gamut: self.gamut,
            paper_white_nits: paper,
            peak_luminance_nits: peak,
        }
    }

    /// Returns the linear RGB multiplier representing graphics paper white in target space.
    ///
    /// - `SdrPassthrough` / `Linear`: `1.0`
    /// - `HdrScrgb`: `paper_white_nits / 80.0` (e.g. `203.0 / 80.0 = 2.5375`)
    /// - `HdrPq`: `paper_white_nits` (consumed directly before dividing by `10_000.0`)
    #[must_use]
    pub fn paper_white_scale(&self) -> f32 {
        let cfg = self.sanitized();
        match cfg.color_space {
            UiColorSpace::SdrPassthrough | UiColorSpace::Linear => 1.0,
            UiColorSpace::HdrScrgb => cfg.paper_white_nits / SCRGB_REF_WHITE_NITS,
            UiColorSpace::HdrPq => cfg.paper_white_nits,
        }
    }

    /// Returns the row-major 3x3 linear matrix mapping sRGB primaries into `self.gamut`.
    #[must_use]
    pub const fn srgb_to_target_gamut_rows(&self) -> [[f32; 3]; 3] {
        match self.color_space {
            UiColorSpace::SdrPassthrough => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            _ => srgb_to_gamut_rows(self.gamut),
        }
    }

    /// Returns the GPU uniform shader mode flag (`0.0` SDR, `1.0` Linear/scRGB, `2.0` PQ).
    #[must_use]
    pub const fn shader_mode_flag(&self) -> f32 {
        match self.color_space {
            UiColorSpace::SdrPassthrough => 0.0,
            UiColorSpace::Linear | UiColorSpace::HdrScrgb => 1.0,
            UiColorSpace::HdrPq => 2.0,
        }
    }
}

/// Converts a single sRGB channel in `[0, 1]` to linear light (IEC 61966-2-1).
#[must_use]
pub fn srgb_to_linear_channel(c: f32) -> f32 {
    if !c.is_finite() || c <= 0.0 {
        return 0.0;
    }
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a single linear channel (`>= 0`) to sRGB encoding (IEC 61966-2-1).
#[must_use]
pub fn linear_to_srgb_channel(c: f32) -> f32 {
    if !c.is_finite() || c <= 0.0 {
        return 0.0;
    }
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Returns the row-major 3x3 linear matrix mapping sRGB primaries into `gamut` (D65).
#[must_use]
pub const fn srgb_to_gamut_rows(gamut: UiColorGamut) -> [[f32; 3]; 3] {
    match gamut {
        UiColorGamut::Srgb => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        UiColorGamut::DisplayP3 => [
            [0.822_462_1, 0.177_538, 0.0],
            [0.033_194_1, 0.966_805_8, 0.0],
            [0.017_082_7, 0.072_397_4, 0.910_519_9],
        ],
        UiColorGamut::Rec2020 => [
            [0.627_403_9, 0.329_283, 0.043_313_1],
            [0.069_097_3, 0.919_540_4, 0.011_362_3],
            [0.016_391_4, 0.088_013_3, 0.895_595_3],
        ],
    }
}

/// Multiplies a 3-component linear RGB vector by a row-major 3x3 matrix.
#[must_use]
pub const fn mul_mat3_rows(m: [[f32; 3]; 3], rgb: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * rgb[0] + m[0][1] * rgb[1] + m[0][2] * rgb[2],
        m[1][0] * rgb[0] + m[1][1] * rgb[1] + m[1][2] * rgb[2],
        m[2][0] * rgb[0] + m[2][1] * rgb[1] + m[2][2] * rgb[2],
    ]
}

/// Encodes absolute linear luminance normalized to `[0, 1]` (`nits / 10000`) via SMPTE ST 2084 PQ.
#[must_use]
pub fn linear_to_pq_channel(normalized_nits: f32) -> f32 {
    if !normalized_nits.is_finite() || normalized_nits <= 0.0 {
        return 0.0;
    }
    let y = normalized_nits.clamp(0.0, 1.0);
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = (2523.0 / 4096.0) * 128.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = (2413.0 / 4096.0) * 32.0;
    const C3: f32 = (2392.0 / 4096.0) * 32.0;
    let ym1 = y.powf(M1);
    ((C1 + C2 * ym1) / (1.0 + C3 * ym1)).powf(M2)
}

/// Applies gamut mapping and HDR paper-white transfer to a linear sRGB triplet.
#[must_use]
pub fn apply_hdr_transfer(linear_rgb: [f32; 3], config: UiHdrConfig) -> [f32; 3] {
    let cfg = config.sanitized();
    let clamped = [
        linear_rgb[0].max(0.0),
        linear_rgb[1].max(0.0),
        linear_rgb[2].max(0.0),
    ];
    match cfg.color_space {
        UiColorSpace::SdrPassthrough => clamped,
        UiColorSpace::Linear => mul_mat3_rows(srgb_to_gamut_rows(cfg.gamut), clamped),
        UiColorSpace::HdrScrgb => {
            let g = mul_mat3_rows(srgb_to_gamut_rows(cfg.gamut), clamped);
            let s = cfg.paper_white_nits / SCRGB_REF_WHITE_NITS;
            [g[0] * s, g[1] * s, g[2] * s]
        }
        UiColorSpace::HdrPq => {
            let g = mul_mat3_rows(srgb_to_gamut_rows(cfg.gamut), clamped);
            [
                linear_to_pq_channel(g[0] * cfg.paper_white_nits / PQ_MAX_NITS),
                linear_to_pq_channel(g[1] * cfg.paper_white_nits / PQ_MAX_NITS),
                linear_to_pq_channel(g[2] * cfg.paper_white_nits / PQ_MAX_NITS),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_linear_round_trip_and_white_point_invariance() {
        for sample in [0.0f32, 0.02, 0.18, 0.5, 0.85, 1.0] {
            let lin = srgb_to_linear_channel(sample);
            let back = linear_to_srgb_channel(lin);
            assert!((back - sample).abs() < 1e-5, "sample={sample}, back={back}");
        }
        for gamut in [
            UiColorGamut::Srgb,
            UiColorGamut::DisplayP3,
            UiColorGamut::Rec2020,
        ] {
            let white = mul_mat3_rows(srgb_to_gamut_rows(gamut), [1.0, 1.0, 1.0]);
            assert!((white[0] - 1.0).abs() < 1e-5);
            assert!((white[1] - 1.0).abs() < 1e-5);
            assert!((white[2] - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn hdr_scrgb_and_pq_scale_paper_white_and_sanitize_bad_values() {
        let scrgb = apply_hdr_transfer(
            [1.0, 0.5, 0.0],
            UiHdrConfig::hdr_scrgb(203.0, UiColorGamut::Srgb),
        );
        // 203.0 / 80.0 = 2.5375
        assert!((scrgb[0] - 2.5375).abs() < 1e-4);
        assert!((scrgb[1] - 1.26875).abs() < 1e-4);
        assert_eq!(scrgb[2], 0.0);

        // ITU-R BT.2408 203 nits PQ reference is ~0.5807.
        let pq = apply_hdr_transfer(
            [1.0, 1.0, 1.0],
            UiHdrConfig::hdr_pq(203.0, 1000.0, UiColorGamut::Rec2020),
        );
        assert!((pq[0] - 0.5807).abs() < 0.005);

        let bad = UiHdrConfig {
            color_space: UiColorSpace::HdrScrgb,
            gamut: UiColorGamut::Srgb,
            paper_white_nits: f32::NAN,
            peak_luminance_nits: -5.0,
        }
        .sanitized();
        assert_eq!(bad.paper_white_nits, DEFAULT_HDR_PAPER_WHITE_NITS);
        assert!(bad.peak_luminance_nits >= bad.paper_white_nits);
    }
}
