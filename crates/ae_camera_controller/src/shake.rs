// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic zero-allocation micro camera shake state driven by unscaled frame deltas
//! for combat impacts, parries, and heavy landings without cumulative camera drift.

/// Decaying directional harmonic camera shake controller ticked with unscaled frame delta time.
///
/// Uses deterministic multi-frequency sine/cosine oscillation instead of RNG so replays and tests
/// reproduce identical screen offsets across runs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CameraShakeState {
    intensity: f32,
    duration_secs: f32,
    elapsed_secs: f32,
    dir: [f32; 2],
    last_offset: [f32; 2],
}

impl CameraShakeState {
    /// Creates an idle camera shake state emitting `[0.0, 0.0]` offsets.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            intensity: 0.0,
            duration_secs: 0.0,
            elapsed_secs: 0.0,
            dir: [0.0, 0.0],
            last_offset: [0.0, 0.0],
        }
    }

    /// Triggers a camera shake impulse with magnitude `intensity` over `duration_secs`.
    ///
    /// Overlapping stronger requests supersede weaker remaining shakes cleanly. Non-finite or
    /// non-positive arguments are ignored without changing state.
    pub fn trigger(&mut self, intensity: f32, duration_secs: f32, dir_x: f32, dir_y: f32) -> bool {
        if !intensity.is_finite()
            || intensity <= 0.0
            || !duration_secs.is_finite()
            || duration_secs <= 0.0
            || !dir_x.is_finite()
            || !dir_y.is_finite()
        {
            return false;
        }
        let clamped_intensity = intensity.min(50.0);
        let clamped_dur = duration_secs.min(5.0);
        let remaining_amp = self.current_amplitude();
        if clamped_intensity >= remaining_amp {
            self.intensity = clamped_intensity;
            self.duration_secs = clamped_dur;
            self.elapsed_secs = 0.0;
            let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
            self.dir = if len > 1e-4 {
                [dir_x / len, dir_y / len]
            } else {
                [0.0, 0.0]
            };
        }
        true
    }

    /// Returns the most recently applied `[dx, dy]` offset so callers can cancel it prior to
    /// running camera rigs that do not recompute their own base transform each frame.
    #[must_use]
    pub const fn last_offset(&self) -> [f32; 2] {
        self.last_offset
    }

    /// Advances shake time by unscaled `raw_dt` seconds and returns the new `[dx, dy]` offset.
    pub fn step_and_offset(&mut self, raw_dt: f32) -> [f32; 2] {
        if self.duration_secs <= 0.0 || self.elapsed_secs >= self.duration_secs {
            self.intensity = 0.0;
            self.duration_secs = 0.0;
            self.elapsed_secs = 0.0;
            self.last_offset = [0.0, 0.0];
            return [0.0, 0.0];
        }
        if raw_dt.is_finite() && raw_dt > 0.0 {
            self.elapsed_secs = (self.elapsed_secs + raw_dt).min(self.duration_secs);
        }
        let t = (self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.intensity = 0.0;
            self.duration_secs = 0.0;
            self.elapsed_secs = 0.0;
            self.last_offset = [0.0, 0.0];
            return [0.0, 0.0];
        }

        let decay = (1.0 - t) * (1.0 - t);
        let amp = self.intensity * decay;
        let phase = t * 22.0 * std::f32::consts::PI;
        let hx = (phase * 1.13).sin() * 0.72 + self.dir[0] * (1.0 - t) * 0.55;
        let hy = (phase * 1.71).cos() * 0.56 + self.dir[1] * (1.0 - t) * 0.55;
        self.last_offset = [hx * amp, hy * amp];
        self.last_offset
    }

    /// Clears any active shake state and returns `[0.0, 0.0]` on subsequent frames.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn current_amplitude(&self) -> f32 {
        if self.duration_secs <= 0.0 || self.elapsed_secs >= self.duration_secs {
            return 0.0;
        }
        let t = (self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0);
        self.intensity * (1.0 - t) * (1.0 - t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shake_decays_to_zero_and_rejects_malformed_inputs() {
        let mut shake = CameraShakeState::new();
        assert_eq!(shake.step_and_offset(0.016), [0.0, 0.0]);
        assert!(!shake.trigger(0.0, 0.2, 1.0, 0.0));
        assert!(!shake.trigger(-2.0, 0.2, 1.0, 0.0));
        assert!(!shake.trigger(f32::NAN, 0.2, 0.0, 0.0));
        assert!(!shake.trigger(1.0, 0.0, 0.0, 0.0));
        assert!(!shake.trigger(1.0, 0.2, f32::INFINITY, 0.0));

        assert!(shake.trigger(2.0, 0.20, 1.0, 0.0));
        let first = shake.step_and_offset(0.02);
        assert!(first[0].abs() > 0.01 || first[1].abs() > 0.01);
        assert_eq!(shake.last_offset(), first);

        // Weaker overlapping shake must not replace the active stronger shake.
        assert!(shake.trigger(0.2, 0.05, 0.0, 1.0));
        assert!(shake.current_amplitude() > 0.5);

        // Advance past duration -> exact zero settle.
        assert_eq!(shake.step_and_offset(0.25), [0.0, 0.0]);
        assert_eq!(shake.last_offset(), [0.0, 0.0]);
    }
}
