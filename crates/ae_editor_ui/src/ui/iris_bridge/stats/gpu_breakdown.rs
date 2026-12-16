// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # GPU Render Passes Breakdown Builder
//!
//! Renders the GPU multi-segmented pass execution bar, hardware adapter name,
//! and pass durations purely using [`UiScope`] without intermediate `let`s or heap `format!`.

use super::cpu_breakdown::{build_timing_row_tagged, write_ms_fixed2};
use super::types::{
    STATS_TAG_GPU_EXEC_FORWARD, STATS_TAG_GPU_EXEC_POST, STATS_TAG_GPU_EXEC_PREPASS,
    STATS_TAG_GPU_EXEC_SHADOW, STATS_TAG_GPU_EXEC_TOTAL, STATS_TAG_GPU_EXEC_UI,
    STATS_TAG_GPU_FORWARD, STATS_TAG_GPU_POST, STATS_TAG_GPU_SHADOW, STATS_TAG_GPU_TOTAL,
    STATS_TAG_GPU_UI,
};
use ae_diagnostic::{GpuPassExecutionTimings, RenderPassRecordingTimings};
use irisui::prelude::*;

#[inline]
fn total_record_ms(rec: &RenderPassRecordingTimings) -> f32 {
    (rec.shadow_pass_record_ms
        + rec.main_opaque_pass_record_ms
        + rec.post_process_pass_record_ms
        + rec.ui_pass_record_ms)
        .max(0.0001)
}

/// Builds the Render Pass Command Recording and hardware GPU Timestamp breakdown inside the stats card.
pub fn build_gpu_breakdown_content(
    scope: &mut UiScope<'_>,
    pass_recording_timings: &RenderPassRecordingTimings,
    gpu_timings: &GpuPassExecutionTimings,
    gpu_adapter_name: &str,
    gpu_backend: &str,
) {
    build_gpu_breakdown_content_for_mode(
        scope,
        pass_recording_timings,
        gpu_timings,
        gpu_adapter_name,
        gpu_backend,
        false,
    );
}

/// Builds the Render Pass breakdown filtered for 2D mode (omitting 3D Shadow/Post-Process/Pre-Pass rows)
/// while keeping 3D mode complete.
pub fn build_gpu_breakdown_content_for_mode(
    scope: &mut UiScope<'_>,
    pass_recording_timings: &RenderPassRecordingTimings,
    gpu_timings: &GpuPassExecutionTimings,
    gpu_adapter_name: &str,
    gpu_backend: &str,
    is_2d_mode: bool,
) {
    build_gpu_breakdown_with_total(
        scope,
        pass_recording_timings,
        gpu_timings,
        total_record_ms(pass_recording_timings),
        gpu_adapter_name,
        gpu_backend,
        is_2d_mode,
    );
}

fn build_gpu_breakdown_with_total(
    scope: &mut UiScope<'_>,
    rec: &RenderPassRecordingTimings,
    gpu: &GpuPassExecutionTimings,
    total_ms: f32,
    adapter: &str,
    backend: &str,
    is_2d_mode: bool,
) {
    scope.container(Style::new().flex_col().gap(4.0), |s| {
        build_gpu_device_row(s, adapter, backend);

        if is_2d_mode {
            s.segmented_bar(&[
                (
                    rec.main_opaque_pass_record_ms / total_ms,
                    Color::rgba(0.35, 0.51, 0.94, 1.0),
                ),
                (
                    rec.ui_pass_record_ms / total_ms,
                    Color::rgba(0.86, 0.71, 0.20, 1.0),
                ),
            ]);
            [
                (
                    "2D Viewport Record",
                    rec.main_opaque_pass_record_ms,
                    Color::rgba(0.35, 0.51, 0.94, 1.0),
                    STATS_TAG_GPU_FORWARD,
                ),
                (
                    "UI Composite Record",
                    rec.ui_pass_record_ms,
                    Color::rgba(0.86, 0.71, 0.20, 1.0),
                    STATS_TAG_GPU_UI,
                ),
            ]
            .iter()
            .for_each(|&(name, val, col, tag)| build_timing_row_tagged(s, name, val, col, tag));
        } else {
            s.segmented_bar(&[
                (
                    rec.shadow_pass_record_ms / total_ms,
                    Color::rgba(0.96, 0.57, 0.12, 1.0),
                ),
                (
                    rec.main_opaque_pass_record_ms / total_ms,
                    Color::rgba(0.35, 0.51, 0.94, 1.0),
                ),
                (
                    rec.post_process_pass_record_ms / total_ms,
                    Color::rgba(0.86, 0.35, 0.67, 1.0),
                ),
                (
                    rec.ui_pass_record_ms / total_ms,
                    Color::rgba(0.86, 0.71, 0.20, 1.0),
                ),
            ]);
            [
                (
                    "Shadow Pass Record",
                    rec.shadow_pass_record_ms,
                    Color::rgba(0.96, 0.57, 0.12, 1.0),
                    STATS_TAG_GPU_SHADOW,
                ),
                (
                    "Main Forward Record",
                    rec.main_opaque_pass_record_ms,
                    Color::rgba(0.35, 0.51, 0.94, 1.0),
                    STATS_TAG_GPU_FORWARD,
                ),
                (
                    "Post-Process Record",
                    rec.post_process_pass_record_ms,
                    Color::rgba(0.86, 0.35, 0.67, 1.0),
                    STATS_TAG_GPU_POST,
                ),
                (
                    "UI Composite Record",
                    rec.ui_pass_record_ms,
                    Color::rgba(0.86, 0.71, 0.20, 1.0),
                    STATS_TAG_GPU_UI,
                ),
            ]
            .iter()
            .for_each(|&(name, val, col, tag)| build_timing_row_tagged(s, name, val, col, tag));
        }

        build_gpu_total_row(s, "Total Command Recording:", total_ms, STATS_TAG_GPU_TOTAL);

        s.when(gpu.supported && !is_2d_mode, |hw| {
            hw.divider(Color::rgba(0.18, 0.20, 0.24, 0.9));
            [
                (
                    "GPU Exec (Shadow)",
                    gpu.shadow_gpu_ms,
                    Color::rgba(0.96, 0.57, 0.12, 1.0),
                    STATS_TAG_GPU_EXEC_SHADOW,
                ),
                (
                    "GPU Exec (Prepass+SS)",
                    gpu.prepass_ss_gpu_ms,
                    Color::rgba(0.28, 0.80, 0.75, 1.0),
                    STATS_TAG_GPU_EXEC_PREPASS,
                ),
                (
                    "GPU Exec (Forward+Vol)",
                    gpu.main_forward_gpu_ms,
                    Color::rgba(0.35, 0.51, 0.94, 1.0),
                    STATS_TAG_GPU_EXEC_FORWARD,
                ),
                (
                    "GPU Exec (Post+Overlay)",
                    gpu.post_process_gpu_ms,
                    Color::rgba(0.86, 0.35, 0.67, 1.0),
                    STATS_TAG_GPU_EXEC_POST,
                ),
                (
                    "GPU Exec (UI)",
                    gpu.ui_gpu_ms,
                    Color::rgba(0.86, 0.71, 0.20, 1.0),
                    STATS_TAG_GPU_EXEC_UI,
                ),
            ]
            .iter()
            .for_each(|&(name, val, col, tag)| build_timing_row_tagged(hw, name, val, col, tag));
            build_gpu_total_row(
                hw,
                "Total Hardware GPU:",
                gpu.total_gpu_ms,
                STATS_TAG_GPU_EXEC_TOTAL,
            );
        });
    });
}

/// Updates GPU pass recording and hardware timestamp labels in-place without tree reconstruction.
pub fn update_gpu_breakdown_texts(
    scope: &mut UiScope<'_>,
    rec: &RenderPassRecordingTimings,
    gpu: &GpuPassExecutionTimings,
) -> bool {
    scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_SHADOW, |b| {
        write_ms_fixed2(b, rec.shadow_pass_record_ms);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_FORWARD, |b| {
        write_ms_fixed2(b, rec.main_opaque_pass_record_ms);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_POST, |b| {
        write_ms_fixed2(b, rec.post_process_pass_record_ms);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_UI, |b| {
        write_ms_fixed2(b, rec.ui_pass_record_ms);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_TOTAL, |b| {
        write_ms_fixed2(b, total_record_ms(rec));
    }) | (gpu.supported
        && (scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_SHADOW, |b| {
            write_ms_fixed2(b, gpu.shadow_gpu_ms);
        }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_PREPASS, |b| {
            write_ms_fixed2(b, gpu.prepass_ss_gpu_ms);
        }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_FORWARD, |b| {
            write_ms_fixed2(b, gpu.main_forward_gpu_ms);
        }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_POST, |b| {
            write_ms_fixed2(b, gpu.post_process_gpu_ms);
        }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_UI, |b| {
            write_ms_fixed2(b, gpu.ui_gpu_ms);
        }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GPU_EXEC_TOTAL, |b| {
            write_ms_fixed2(b, gpu.total_gpu_ms);
        })))
}

fn build_gpu_device_row(scope: &mut UiScope<'_>, adapter: &str, backend: &str) {
    scope.container(
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .height(16.0),
        |r| {
            r.text_colored(
                if adapter.is_empty() {
                    "Default Graphics Adapter"
                } else {
                    adapter
                },
                Color::rgba(0.78, 0.82, 0.88, 1.0),
            );
            r.spacer();
            r.text_colored(backend, Color::rgba(0.0, 0.82, 0.63, 1.0));
        },
    );
}

fn build_gpu_total_row(scope: &mut UiScope<'_>, label: &str, total_ms: f32, tag: u64) {
    scope.container(
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .height(18.0)
            .margin_insets(Insets::new(2.0, 0.0, 0.0, 0.0)),
        |r| {
            r.text_colored(label, Color::rgba(0.86, 0.88, 0.92, 1.0));
            r.spacer();
            r.text_colored_tagged_fmt::<24, _>(Color::rgba(0.78, 0.90, 1.0, 1.0), tag, |buf| {
                write_ms_fixed2(buf, total_ms);
            });
        },
    );
}
