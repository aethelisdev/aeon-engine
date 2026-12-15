// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame CPU performance profiler and stage duration accumulator.

use crate::frame_pacing::{FramePacingStats, FrameRingBuffer};
use crate::timings::{CpuSyncTimings, RenderPrepTimings};
use std::time::Instant;

/// Per-frame CPU-side performance profiler and frame pacing analyzer.
#[derive(Default)]
pub struct Profiler {
    /// ECS system execution and entity transformation time in milliseconds.
    pub ecs_time: f32,
    /// Physics simulation stepping and collision synchronization time in milliseconds.
    pub physics_time: f32,
    /// Render preparation and command recording time in milliseconds.
    pub render_time: f32,
    /// Sub-stage breakdown for the most recent `Render Preparation` pass (`Transforms`,
    /// `SpatialGrid`, `SceneExtract`, `GpuUpload`, `CmdRecord`).
    pub render_prep: RenderPrepTimings,
    /// Editor UI layout calculation and drawing time in milliseconds.
    pub ui_time: f32,
    /// Total wall-clock time elapsed for the last complete frame in milliseconds.
    pub total_frame_time: f32,
    /// Zero-allocation ring buffer storing the last 240 frame durations.
    pub frame_pacing: FrameRingBuffer<240>,

    ecs_start: Option<Instant>,
    physics_start: Option<Instant>,
    render_start: Option<Instant>,
    ui_start: Option<Instant>,
    frame_start: Option<Instant>,
    warmup_frames_remaining: u32,
    skip_next_pacing_sample: bool,
}

impl Profiler {
    /// Creates a new `Profiler` instance with all timers zeroed and an empty ring buffer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new `Profiler` configured to exclude the initial `warmup_frames` startup frames
    /// from [`Self::frame_pacing`] statistics while still recording `total_frame_time`.
    #[must_use]
    pub fn with_warmup_frames(warmup_frames: u32) -> Self {
        Self {
            warmup_frames_remaining: warmup_frames,
            ..Self::default()
        }
    }

    /// Excludes the next [`Self::end_frame`] duration from [`Self::frame_pacing`] (for example
    /// following a synchronous OS maximize swapchain reallocation or world reload).
    pub fn skip_next_pacing_sample(&mut self) {
        self.skip_next_pacing_sample = true;
    }

    /// Marks the beginning of a new frame measurement.
    pub fn begin_frame(&mut self) {
        self.frame_start = Some(Instant::now());
    }

    /// Finalizes the frame measurement and records elapsed milliseconds into `frame_pacing`.
    pub fn end_frame(&mut self) {
        if let Some(start) = self.frame_start {
            self.total_frame_time = start.elapsed().as_secs_f32() * 1000.0;
            if self.warmup_frames_remaining > 0 {
                self.warmup_frames_remaining -= 1;
                self.skip_next_pacing_sample = false;
                return;
            }
            if std::mem::take(&mut self.skip_next_pacing_sample) {
                return;
            }
            self.frame_pacing.push(self.total_frame_time);
        }
    }

    /// Marks the beginning of the ECS update phase.
    pub fn begin_ecs(&mut self) {
        self.ecs_start = Some(Instant::now());
    }

    /// Finalizes the ECS phase measurement and stores elapsed time in `ecs_time` (ms).
    pub fn end_ecs(&mut self) {
        self.end_ecs_with_fixed_ms(0.0);
    }

    /// Finalizes the ECS phase measurement adding `fixed_logic_ms` (e.g. `FixedUpdate` script
    /// and state execution separated from physics solver timings) into `ecs_time`.
    pub fn end_ecs_with_fixed_ms(&mut self, fixed_logic_ms: f32) {
        let base = if fixed_logic_ms.is_finite() && fixed_logic_ms >= 0.0 {
            fixed_logic_ms
        } else {
            0.0
        };
        if let Some(start) = self.ecs_start {
            self.ecs_time = base + start.elapsed().as_secs_f32() * 1000.0;
        } else {
            self.ecs_time = base;
        }
    }

    /// Marks the beginning of the Physics simulation and sync phase.
    pub fn begin_physics(&mut self) {
        self.physics_start = Some(Instant::now());
    }

    /// Finalizes the Physics phase measurement and stores elapsed time in `physics_time` (ms).
    pub fn end_physics(&mut self) {
        if let Some(start) = self.physics_start {
            self.physics_time = start.elapsed().as_secs_f32() * 1000.0;
        }
    }

    /// Records externally isolated fixed-step physics solver time in milliseconds.
    pub fn record_physics_time_ms(&mut self, physics_ms: f32) {
        self.physics_time = if physics_ms.is_finite() && physics_ms >= 0.0 {
            physics_ms
        } else {
            0.0
        };
    }

    /// Marks the beginning of the GPU render pass phase.
    pub fn begin_render(&mut self) {
        self.render_start = Some(Instant::now());
    }

    /// Finalizes the render phase measurement and stores elapsed time in `render_time` (ms).
    pub fn end_render(&mut self) {
        if let Some(start) = self.render_start {
            self.render_time = start.elapsed().as_secs_f32() * 1000.0;
        }
    }

    /// Marks the beginning of the UI pass phase.
    pub fn begin_ui(&mut self) {
        self.ui_start = Some(Instant::now());
    }

    /// Finalizes the UI phase measurement and stores elapsed time in `ui_time` (ms).
    pub fn end_ui(&mut self) {
        if let Some(start) = self.ui_start {
            self.ui_time = start.elapsed().as_secs_f32() * 1000.0;
        }
    }

    /// Computes and returns current frame pacing statistical metrics from the ring buffer.
    #[must_use]
    pub fn calculate_pacing_stats(&self) -> FramePacingStats {
        self.frame_pacing.calculate_stats()
    }

    /// Extracts structured CPU execution and synchronization stage timings.
    ///
    /// Clamps non-finite or negative `present_wait_ms` inputs safely to `0.0`.
    #[must_use]
    pub fn get_cpu_sync_timings(&self, present_wait_ms: f32) -> CpuSyncTimings {
        let safe_wait = if present_wait_ms.is_finite() && present_wait_ms >= 0.0 {
            present_wait_ms
        } else {
            0.0
        };
        let render_prep_ms = (self.render_time - safe_wait - self.ui_time).max(0.0);
        let total_cpu_ms =
            self.ecs_time + self.physics_time + render_prep_ms + safe_wait + self.ui_time;
        CpuSyncTimings {
            main_logic_ms: self.ecs_time,
            physics_ms: self.physics_time,
            render_prep_ms,
            render_prep_breakdown: self.render_prep.sanitize(),
            wait_for_gpu_ms: safe_wait,
            ui_editor_ms: self.ui_time,
            total_cpu_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_profiler_clamps_wait_and_ignores_unstarted_end_calls() {
        let mut profiler = Profiler::new();
        profiler.end_frame();
        profiler.end_ecs();
        profiler.end_physics();
        profiler.end_render();
        profiler.end_ui();
        assert_eq!(profiler.total_frame_time, 0.0);
        assert!(profiler.frame_pacing.is_empty());

        profiler.ecs_time = 2.0;
        profiler.physics_time = 1.5;
        profiler.render_time = 5.0;
        profiler.ui_time = 1.0;
        profiler.render_prep.transforms_ms = -0.5;
        profiler.render_prep.scene_extract_ms = 2.5;
        profiler.render_prep.gpu_upload_ms = f32::NAN;

        let clamped = profiler.get_cpu_sync_timings(10.0);
        assert_eq!(clamped.render_prep_ms, 0.0);
        assert_eq!(clamped.render_prep_breakdown.transforms_ms, 0.0);
        assert_eq!(clamped.render_prep_breakdown.scene_extract_ms, 2.5);
        assert_eq!(clamped.render_prep_breakdown.gpu_upload_ms, 0.0);
        assert_eq!(clamped.wait_for_gpu_ms, 10.0);
        assert!((clamped.total_cpu_ms - 14.5).abs() < 1e-4);

        let nan_safe = profiler.get_cpu_sync_timings(f32::NAN);
        assert_eq!(nan_safe.wait_for_gpu_ms, 0.0);
        assert!((nan_safe.render_prep_ms - 4.0).abs() < 1e-4);
    }

    #[test]
    fn test_profiler_warmup_and_discontinuous_skip_keep_ring_buffer_clean() {
        let mut profiler = Profiler::with_warmup_frames(2);
        for _ in 0..2 {
            profiler.begin_frame();
            profiler.end_frame();
        }
        assert!(profiler.frame_pacing.is_empty());

        profiler.skip_next_pacing_sample();
        profiler.begin_frame();
        profiler.end_frame();
        assert!(profiler.frame_pacing.is_empty());

        profiler.begin_frame();
        profiler.end_frame();
        assert_eq!(profiler.frame_pacing.count(), 1);

        profiler.record_physics_time_ms(f32::NAN);
        assert_eq!(profiler.physics_time, 0.0);
        profiler.record_physics_time_ms(3.25);
        assert_eq!(profiler.physics_time, 3.25);

        profiler.ecs_start = None;
        profiler.end_ecs_with_fixed_ms(f32::INFINITY);
        assert_eq!(profiler.ecs_time, 0.0);
        profiler.begin_ecs();
        profiler.end_ecs_with_fixed_ms(4.5);
        assert!(profiler.ecs_time >= 4.5);
    }
}
