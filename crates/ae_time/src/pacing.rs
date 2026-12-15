// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Frame rate budget computation and event-loop pacing tracker shared across host shells.

use std::time::{Duration, Instant};

/// Tracks frame-to-frame wall-clock elapsed time and computes remaining FPS cap sleep budgets.
///
/// Used by windowed host event loops (`ae_editor_app` and `ae_runtime`) so capped 60 Hz / 120 Hz
/// modes do not unlock and busy-spin under continuous polling.
pub struct FramePacer {
    last_frame_time: Instant,
    next_deadline: Option<Instant>,
}

impl Default for FramePacer {
    fn default() -> Self {
        Self::new()
    }
}

impl FramePacer {
    /// Creates a new frame pacer anchored to `Instant::now()`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            last_frame_time: Instant::now(),
            next_deadline: None,
        }
    }

    /// Resets the frame boundary timestamp to `Instant::now()` and clears any locked phase deadline.
    pub fn reset(&mut self) {
        self.last_frame_time = Instant::now();
        self.next_deadline = None;
    }

    /// Evaluates the next phase-locked sleep interval for `target_fps`, advancing the internal
    /// deadline grid without cumulative wakeup drift.
    ///
    /// Returns `None` for uncapped mode, non-finite/non-positive FPS values, or overruns.
    #[must_use]
    pub fn next_phase_locked_sleep(&mut self, target_fps: Option<f32>) -> Option<Duration> {
        let Some(fps) = target_fps.filter(|v| v.is_finite() && *v > 0.0) else {
            self.next_deadline = None;
            self.last_frame_time = Instant::now();
            return None;
        };
        let target_duration = Duration::from_secs_f32(1.0 / fps);
        let now = Instant::now();
        let current_deadline = self
            .next_deadline
            .unwrap_or(self.last_frame_time + target_duration);
        let (sleep_duration, next_grid) =
            compute_phase_locked_step(now, current_deadline, target_duration);
        self.next_deadline = Some(next_grid);
        self.last_frame_time = now;
        sleep_duration
    }

    /// Returns wall-clock duration elapsed since the previous frame boundary.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.last_frame_time.elapsed()
    }

    /// Computes remaining sleep budget for `target_fps` relative to `self.elapsed()`.
    ///
    /// Returns `None` for uncapped mode (`None`), non-finite/non-positive FPS values,
    /// or when the frame budget has already been exceeded.
    #[must_use]
    pub fn remaining_sleep_for_fps(&self, target_fps: Option<f32>) -> Option<Duration> {
        Self::remaining_sleep_from_elapsed(self.last_frame_time.elapsed(), target_fps)
    }

    /// Pure deterministic calculation of remaining sleep duration given `elapsed` and `target_fps`.
    #[must_use]
    pub fn remaining_sleep_from_elapsed(
        elapsed: Duration,
        target_fps: Option<f32>,
    ) -> Option<Duration> {
        let fps = target_fps?;
        if !fps.is_finite() || fps <= 0.0 {
            return None;
        }
        let target_duration = Duration::from_secs_f32(1.0 / fps);
        compute_frame_pacing_sleep(elapsed, target_duration)
    }
}

/// Computes remaining frame pacing sleep duration for a target frame budget.
///
/// Returns `Some(target_duration - elapsed)` whenever `target_duration` is positive and
/// `elapsed < target_duration`.
#[must_use]
pub fn compute_frame_pacing_sleep(
    elapsed: Duration,
    target_duration: Duration,
) -> Option<Duration> {
    if !target_duration.is_zero() && elapsed < target_duration {
        Some(target_duration - elapsed)
    } else {
        None
    }
}

/// Computes the sleep duration for `current_deadline` and the subsequent deadline grid instant.
///
/// Minor overruns (`<= target_duration`) preserve the fixed cadence grid so wakeup jitter does not
/// accumulate monotonically across frames; stalls exceeding one full frame interval re-anchor to
/// `now + target_duration` to avoid burst catch-up frames.
#[must_use]
pub fn compute_phase_locked_step(
    now: Instant,
    current_deadline: Instant,
    target_duration: Duration,
) -> (Option<Duration>, Instant) {
    if target_duration.is_zero() {
        return (None, now);
    }
    if now < current_deadline {
        let sleep_dur = current_deadline.duration_since(now);
        (Some(sleep_dur), current_deadline + target_duration)
    } else if now.duration_since(current_deadline) <= target_duration {
        (None, current_deadline + target_duration)
    } else {
        (None, now + target_duration)
    }
}

#[cfg(test)]
mod tests {
    use super::{FramePacer, compute_frame_pacing_sleep, compute_phase_locked_step};
    use std::time::{Duration, Instant};

    #[test]
    fn test_compute_frame_pacing_sleep_returns_remaining_budget_for_120_fps() {
        let target_120 = Duration::from_secs_f32(1.0 / 120.0);
        let elapsed = Duration::from_millis(2);
        let remaining = compute_frame_pacing_sleep(elapsed, target_120)
            .expect("120 FPS budget with 2ms elapsed must sleep for remaining frame budget");
        assert_eq!(remaining, target_120 - elapsed);
    }

    #[test]
    fn test_compute_frame_pacing_sleep_rejects_expired_and_zero_budgets() {
        let target_120 = Duration::from_secs_f32(1.0 / 120.0);
        assert_eq!(compute_frame_pacing_sleep(target_120, target_120), None);
        assert_eq!(
            compute_frame_pacing_sleep(Duration::from_millis(16), target_120),
            None
        );
        assert_eq!(
            compute_frame_pacing_sleep(Duration::from_millis(1), Duration::ZERO),
            None
        );
    }

    #[test]
    fn test_remaining_sleep_from_elapsed_handles_capped_and_invalid_fps() {
        let elapsed = Duration::from_millis(4);
        let target_60 = Duration::from_secs_f32(1.0 / 60.0);

        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, Some(60.0)),
            Some(target_60 - elapsed)
        );
        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, None),
            None
        );
        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, Some(0.0)),
            None
        );
        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, Some(-120.0)),
            None
        );
        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, Some(f32::NAN)),
            None
        );
        assert_eq!(
            FramePacer::remaining_sleep_from_elapsed(elapsed, Some(f32::INFINITY)),
            None
        );
    }

    #[test]
    fn test_compute_phase_locked_step_keeps_grid_and_resyncs_large_stalls() {
        let step = Duration::from_micros(8333);
        let base = Instant::now();
        let deadline = base + step;

        // Early arrival sleeps remainder and advances deadline strictly by 1 step.
        let early = base + Duration::from_millis(2);
        let (sleep_opt, next_grid) = compute_phase_locked_step(early, deadline, step);
        assert_eq!(sleep_opt, Some(deadline.duration_since(early)));
        assert_eq!(next_grid, deadline + step);

        // Minor 1ms jitter overrun preserves phase grid rather than drifting later.
        let minor_late = deadline + Duration::from_millis(1);
        let (late_sleep, recovered_grid) = compute_phase_locked_step(minor_late, deadline, step);
        assert_eq!(late_sleep, None);
        assert_eq!(recovered_grid, deadline + step);

        // Multi-frame stall re-anchors cleanly from `now` so it never bursts catch-up frames.
        let stalled = deadline + step + Duration::from_millis(5);
        let (stall_sleep, reanchored) = compute_phase_locked_step(stalled, deadline, step);
        assert_eq!(stall_sleep, None);
        assert_eq!(reanchored, stalled + step);

        // Zero duration degenerates safely without sleeping.
        assert_eq!(
            compute_phase_locked_step(base, deadline, Duration::ZERO),
            (None, base)
        );
    }
}
