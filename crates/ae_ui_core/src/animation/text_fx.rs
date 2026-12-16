// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic per-glyph text animation evaluators (`Typewriter`, `Wave`, `Shake`) keyed cleanly
//! to Rich Text character glyph indices with `ReduceMotion` safety.

use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Procedural per-glyph motion/reveal mode applied over text segments.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiPerGlyphEffectKind {
    /// Reveals glyphs sequentially from index `0` at `chars_per_sec`.
    Typewriter {
        /// Reveal rate in visible characters per second (`> 0.0`).
        chars_per_sec: f32,
    },
    /// Smooth vertical sinusoidal wave across adjacent characters.
    Wave {
        /// Vertical wave amplitude in logical pixels.
        amplitude_px: f32,
        /// Oscillation frequency in cycles per second (`Hz`).
        frequency_hz: f32,
        /// Phase offset increment per glyph index in radians.
        phase_per_glyph: f32,
    },
    /// Deterministic pseudo-random jitter shake per character.
    Shake {
        /// Maximum displacement magnitude `[x, y]` in logical pixels.
        intensity_px: f32,
        /// Hash step rate in updates per second.
        speed_hz: f32,
        /// Master deterministic seed.
        seed: u64,
    },
}

/// Per-character transform and reveal output produced by [`UiTextAnimator::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiPerGlyphSample {
    /// Zero-based visible character index.
    pub glyph_index: usize,
    /// `true` when this character should be drawn.
    pub visible: bool,
    /// Alpha multiplier `[0.0..1.0]`.
    pub alpha_mul: f32,
    /// Local screen-space glyph displacement `[dx, dy]` in logical pixels.
    pub offset: [f32; 2],
}

/// Composable stack of per-glyph text animations evaluated deterministically without heap churn
/// into a caller-supplied output buffer.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiTextAnimator {
    /// Active per-glyph effect layers summed cleanly per glyph.
    pub effects: Vec<UiPerGlyphEffectKind>,
}

impl UiTextAnimator {
    /// Creates an empty text animator (all glyphs statically visible).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            effects: Vec::new(),
        }
    }

    /// Creates a text animator pre-populated with `effects`.
    #[must_use]
    pub fn with_effects(effects: Vec<UiPerGlyphEffectKind>) -> Self {
        Self { effects }
    }

    /// Evaluates per-glyph samples for `glyph_count` characters at `elapsed_sec` into `out`.
    ///
    /// When `reduce_motion` is `true`, continuous `Wave` and `Shake` offsets are suppressed cleanly
    /// to `[0.0, 0.0]` and `Typewriter` reveals the complete string immediately so text remains calm
    /// and legible.
    pub fn evaluate(
        &self,
        elapsed_sec: f32,
        glyph_count: usize,
        reduce_motion: bool,
        out: &mut Vec<UiPerGlyphSample>,
    ) {
        out.clear();
        if glyph_count == 0 {
            return;
        }
        let t = if elapsed_sec.is_finite() && elapsed_sec > 0.0 {
            elapsed_sec
        } else {
            0.0
        };

        out.reserve(glyph_count);
        for glyph_index in 0..glyph_count {
            let mut sample = UiPerGlyphSample {
                glyph_index,
                visible: true,
                alpha_mul: 1.0,
                offset: [0.0, 0.0],
            };

            for effect in &self.effects {
                apply_effect_to_glyph(*effect, glyph_index, t, reduce_motion, &mut sample);
            }
            out.push(sample);
        }
    }
}

fn apply_effect_to_glyph(
    effect: UiPerGlyphEffectKind,
    glyph_index: usize,
    t: f32,
    reduce_motion: bool,
    sample: &mut UiPerGlyphSample,
) {
    match effect {
        UiPerGlyphEffectKind::Typewriter { chars_per_sec } => {
            if reduce_motion {
                sample.visible = true;
                sample.alpha_mul = 1.0;
                return;
            }
            let rate = if chars_per_sec.is_finite() && chars_per_sec > 0.0 {
                chars_per_sec
            } else {
                0.0
            };
            let visible_progress = t * rate - (glyph_index as f32);
            if visible_progress <= 0.0 {
                sample.visible = false;
                sample.alpha_mul = 0.0;
            } else {
                sample.alpha_mul *= visible_progress.clamp(0.0, 1.0);
            }
        }
        UiPerGlyphEffectKind::Wave {
            amplitude_px,
            frequency_hz,
            phase_per_glyph,
        } => {
            if reduce_motion
                || !amplitude_px.is_finite()
                || !frequency_hz.is_finite()
                || !phase_per_glyph.is_finite()
            {
                return;
            }
            let phase = t * frequency_hz * TAU + (glyph_index as f32) * phase_per_glyph;
            sample.offset[1] += phase.sin() * amplitude_px;
        }
        UiPerGlyphEffectKind::Shake {
            intensity_px,
            speed_hz,
            seed,
        } => {
            if reduce_motion || !intensity_px.is_finite() || intensity_px.abs() <= 0.0 {
                return;
            }
            let rate = if speed_hz.is_finite() && speed_hz > 0.0 {
                speed_hz
            } else {
                24.0
            };
            let bucket = (t * rate).floor() as u64;
            let hx = hash_shake(seed ^ bucket, glyph_index as u64, 0x9E37_79B9_7F4A_7C15);
            let hy = hash_shake(seed ^ bucket, glyph_index as u64, 0xBF58_476D_1CE4_E5B9);
            sample.offset[0] += hx * intensity_px;
            sample.offset[1] += hy * intensity_px;
        }
    }
}

fn hash_shake(a: u64, b: u64, salt: u64) -> f32 {
    let mut z = a.wrapping_add(b.wrapping_mul(salt));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let unit = ((z >> 40) as f32) / 16_777_215.0;
    unit * 2.0 - 1.0
}
