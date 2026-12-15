// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU synchronization stage timings and render pass command recording telemetry.

/// Sub-stage CPU breakdown of the `Render Preparation` budget (in milliseconds).
///
/// Tracks `Transforms`, `SpatialGrid`, `SceneExtract`, `GpuUpload`, and `CmdRecord` so scene
/// extraction and upload bottlenecks are directly distinguishable from driver/present waits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RenderPrepTimings {
    /// Hierarchy and dirty transform matrix updates (`ae_transform`).
    pub transforms_ms: f32,
    /// Incremental spatial partitioning and always-visible synchronization (`SpatialGrid::sync`).
    pub spatial_grid_ms: f32,
    /// Frustum culling, light collection, and instance bucket sorting (`RenderScene::extract`).
    pub scene_extract_ms: f32,
    /// Staging buffer assembly, `queue.write_buffer` uploads, material, and probe prep.
    pub gpu_upload_ms: f32,
    /// Non-UI pass command buffer recording (`Shadow` + `Prepass/Forward` + `PostProcess`).
    pub cmd_record_ms: f32,
}

impl RenderPrepTimings {
    /// Clamps negative, `NaN`, and infinite stage timings safely to `0.0`.
    #[must_use]
    pub fn sanitize(self) -> Self {
        let clean = |v: f32| if v.is_finite() && v >= 0.0 { v } else { 0.0 };
        Self {
            transforms_ms: clean(self.transforms_ms),
            spatial_grid_ms: clean(self.spatial_grid_ms),
            scene_extract_ms: clean(self.scene_extract_ms),
            gpu_upload_ms: clean(self.gpu_upload_ms),
            cmd_record_ms: clean(self.cmd_record_ms),
        }
    }

    /// Returns the sanitized sum of all five `Render Preparation` sub-stages in milliseconds.
    #[must_use]
    pub fn sanitized_total(self) -> f32 {
        let s = self.sanitize();
        s.transforms_ms + s.spatial_grid_ms + s.scene_extract_ms + s.gpu_upload_ms + s.cmd_record_ms
    }
}

/// High-resolution CPU thread execution and synchronization stage timings (in milliseconds).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CpuSyncTimings {
    /// ECS system updates, entity hierarchy transformations, and gameplay logic.
    pub main_logic_ms: f32,
    /// Physics simulation stepping, kinematic velocities, and spatial broadphase queries.
    pub physics_ms: f32,
    /// Render preparation, instance buffer staging, and command encoder recording.
    pub render_prep_ms: f32,
    /// Granular sub-stage timings breaking down [`Self::render_prep_ms`].
    pub render_prep_breakdown: RenderPrepTimings,
    /// Wall-clock time spent waiting on GPU presentation.
    pub wait_for_gpu_ms: f32,
    /// Editor UI layout calculation, widget tessellation, and event handling.
    pub ui_editor_ms: f32,
    /// Total combined CPU frame execution duration.
    pub total_cpu_ms: f32,
}

impl CpuSyncTimings {
    /// Determines whether the frame bottleneck is currently CPU-bound or GPU-bound.
    #[must_use]
    pub fn is_cpu_bound(&self, total_record_ms: f32) -> bool {
        if !total_record_ms.is_finite() {
            return false;
        }
        let active_cpu = self.main_logic_ms + self.physics_ms + self.render_prep_ms;
        active_cpu > total_record_ms && self.wait_for_gpu_ms < 2.0
    }
}

/// Render pass command recording and dispatch durations on the CPU (in milliseconds).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RenderPassRecordingTimings {
    /// Cascaded directional shadow map pass CPU command recording duration in milliseconds.
    pub shadow_pass_record_ms: f32,
    /// Main forward opaque, transparent, and overlay scene geometry CPU recording duration.
    pub main_opaque_pass_record_ms: f32,
    /// Post-processing bloom and selection outline pass CPU recording duration.
    pub post_process_pass_record_ms: f32,
    /// Iris UI composite and draw command recording duration in milliseconds.
    pub ui_pass_record_ms: f32,
    /// Total aggregated CPU command buffer recording and pass orchestration duration.
    pub total_record_ms: f32,
}

/// Bitflag for shadow pass timestamp pair `0..=1`.
pub const GPU_SPAN_SHADOW: u8 = 1 << 0;
/// Bitflag for depth prepass and screen-space compute pass timestamp pair `2..=3`.
pub const GPU_SPAN_PREPASS_SS: u8 = 1 << 1;
/// Bitflag for main forward and volumetric composite timestamp pair `4..=5`.
pub const GPU_SPAN_FORWARD: u8 = 1 << 2;
/// Bitflag for post-processing, outline, and overlay timestamp pair `6..=7`.
pub const GPU_SPAN_POST: u8 = 1 << 3;
/// Bitflag for Iris UI render pass timestamp pair `8..=9`.
pub const GPU_SPAN_UI: u8 = 1 << 4;

/// Hardware GPU pass execution durations decoded from non-blocking `TimestampQuery` readbacks (ms).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GpuPassExecutionTimings {
    /// `true` when the active GPU adapter supports encoder/pass timestamp queries.
    pub supported: bool,
    /// Actual hardware GPU execution duration for CSM shadow passes in milliseconds.
    pub shadow_gpu_ms: f32,
    /// Actual hardware GPU execution duration for 1x Z-Prepass, Hi-Z MIN, GTAO, and SSR compute passes.
    pub prepass_ss_gpu_ms: f32,
    /// Actual hardware GPU execution duration for Main Forward PBR and Volumetric Fog passes.
    pub main_forward_gpu_ms: f32,
    /// Actual hardware GPU execution duration for Post-Processing, Outlines, and Overlays.
    pub post_process_gpu_ms: f32,
    /// Actual hardware GPU execution duration for Iris UI composite passes.
    pub ui_gpu_ms: f32,
    /// Combined hardware GPU execution duration across active render/compute stages.
    pub total_gpu_ms: f32,
}

/// Converts raw start/end hardware GPU timestamp pairs `[s0, e0, ..., s4, e4]` into milliseconds.
///
/// Guards against zero/non-finite `ns_per_tick`, inactive pass bits, and counter wrap-around.
#[must_use]
pub fn decode_timestamp_deltas_ms(
    raw_ticks: &[u64; 10],
    active_mask: u8,
    ns_per_tick: f32,
) -> GpuPassExecutionTimings {
    if !ns_per_tick.is_finite() || ns_per_tick <= 0.0 {
        return GpuPassExecutionTimings::default();
    }
    let scale_ms = f64::from(ns_per_tick) * 1e-6;
    let span_ms = |idx: usize| -> f32 {
        if (active_mask & (1u8 << idx)) == 0 {
            return 0.0;
        }
        let ticks = raw_ticks[idx * 2 + 1].saturating_sub(raw_ticks[idx * 2]);
        ((ticks as f64) * scale_ms) as f32
    };
    let shadow_gpu_ms = span_ms(0);
    let prepass_ss_gpu_ms = span_ms(1);
    let main_forward_gpu_ms = span_ms(2);
    let post_process_gpu_ms = span_ms(3);
    let ui_gpu_ms = span_ms(4);
    let total_gpu_ms =
        shadow_gpu_ms + prepass_ss_gpu_ms + main_forward_gpu_ms + post_process_gpu_ms + ui_gpu_ms;
    GpuPassExecutionTimings {
        supported: true,
        shadow_gpu_ms,
        prepass_ss_gpu_ms,
        main_forward_gpu_ms,
        post_process_gpu_ms,
        ui_gpu_ms,
        total_gpu_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_cpu_bound_detection_and_nan_guard() {
        let cpu_heavy = CpuSyncTimings {
            main_logic_ms: 4.0,
            physics_ms: 3.0,
            render_prep_ms: 2.0,
            wait_for_gpu_ms: 0.5,
            ..Default::default()
        };
        assert!(cpu_heavy.is_cpu_bound(5.0));
        assert!(!cpu_heavy.is_cpu_bound(f32::NAN));

        let gpu_stalled = CpuSyncTimings {
            wait_for_gpu_ms: 6.0,
            ..cpu_heavy
        };
        assert!(!gpu_stalled.is_cpu_bound(5.0));
    }

    #[test]
    fn test_decode_timestamp_deltas_ms_handles_wrapped_and_invalid_periods() {
        // 1 tick = 10 ns -> 100_000 ticks = 1.0 ms
        let raw = [100, 100_100, 500, 200, 1000, 201_000, 0, 50_000, 0, 0];
        let mask = GPU_SPAN_SHADOW | GPU_SPAN_PREPASS_SS | GPU_SPAN_FORWARD;
        let out = decode_timestamp_deltas_ms(&raw, mask, 10.0);
        assert!(out.supported);
        assert!((out.shadow_gpu_ms - 1.0).abs() < 1e-5);
        // Wrapped end < start saturates cleanly to 0.0 instead of underflowing u64.
        assert_eq!(out.prepass_ss_gpu_ms, 0.0);
        assert!((out.main_forward_gpu_ms - 2.0).abs() < 1e-5);
        // Inactive span bit (POST even though raw buffer held garbage ticks) stays 0.0.
        assert_eq!(out.post_process_gpu_ms, 0.0);
        assert!((out.total_gpu_ms - 3.0).abs() < 1e-5);

        assert!(!decode_timestamp_deltas_ms(&raw, mask, f32::NAN).supported);
        assert!(!decode_timestamp_deltas_ms(&raw, mask, 0.0).supported);
    }

    #[test]
    fn test_render_prep_timings_sanitize_rejects_negative_and_non_finite() {
        let dirty = RenderPrepTimings {
            transforms_ms: f32::NAN,
            spatial_grid_ms: -2.5,
            scene_extract_ms: 3.5,
            gpu_upload_ms: f32::INFINITY,
            cmd_record_ms: 1.5,
        };
        let cleaned = dirty.sanitize();
        assert_eq!(cleaned.transforms_ms, 0.0);
        assert_eq!(cleaned.spatial_grid_ms, 0.0);
        assert_eq!(cleaned.scene_extract_ms, 3.5);
        assert_eq!(cleaned.gpu_upload_ms, 0.0);
        assert_eq!(cleaned.cmd_record_ms, 1.5);
        assert!((dirty.sanitized_total() - 5.0).abs() < 1e-5);
    }
}
