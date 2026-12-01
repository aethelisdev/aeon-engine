// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Stage 7 Percentile-Trimmed Log2 Histogram Reduction & Temporal Eye Adaptation Compute Pass

struct AutoExposureUniform {
    min_log_lum: f32,
    inv_log_lum_range: f32,
    log_lum_range: f32,
    delta_time: f32,
    speed_up: f32,
    speed_down: f32,
    low_percent: f32,
    high_percent: f32,
    key_value: f32,
    min_luminance: f32,
    max_luminance: f32,
    enabled: u32,
};

struct ExposureState {
    adapted_luminance: f32,
    multiplier: f32,
    target_luminance: f32,
    current_ev: f32,
};

@group(0) @binding(0) var<uniform> params: AutoExposureUniform;
@group(0) @binding(1) var<storage, read_write> histogram_bins: array<u32, 64>;
@group(0) @binding(2) var<storage, read_write> exposure_state: ExposureState;

var<workgroup> shared_counts: array<u32, 64>;

@compute @workgroup_size(64, 1, 1)
fn cs_adapt(@builtin(local_invocation_index) idx: u32) {
    // Load histogram counts into workgroup scratch and clear global bins for the next frame.
    shared_counts[idx] = histogram_bins[idx];
    histogram_bins[idx] = 0u;
    workgroupBarrier();

    if idx != 0u {
        return;
    }

    if params.enabled == 0u {
        exposure_state.adapted_luminance = params.key_value;
        exposure_state.multiplier = 1.0;
        exposure_state.target_luminance = params.key_value;
        exposure_state.current_ev = log2(max(params.key_value, 1e-5) / 0.125);
        return;
    }

    var total_pixels: u32 = 0u;
    for (var b = 0u; b < 64u; b = b + 1u) {
        total_pixels = total_pixels + shared_counts[b];
    }

    if total_pixels == 0u {
        return;
    }

    let low_cut = f32(total_pixels) * params.low_percent;
    let high_cut = f32(total_pixels) * params.high_percent;
    var accum = 0.0;
    var weighted_sum = 0.0;
    var weight_total = 0.0;
    for (var b = 0u; b < 64u; b = b + 1u) {
        let count = f32(shared_counts[b]);
        let next_accum = accum + count;
        let overlap = max(0.0, min(next_accum, high_cut) - max(accum, low_cut));
        weighted_sum = weighted_sum + overlap * f32(b);
        weight_total = weight_total + overlap;
        accum = next_accum;
    }

    let avg_bin = select(0.5 * 63.0, weighted_sum / max(weight_total, 1e-6), weight_total > 1e-6);
    let avg_norm = avg_bin / 63.0;
    let target_log_lum = params.min_log_lum + avg_norm * params.log_lum_range;
    let target_lum = clamp(exp2(target_log_lum), params.min_luminance, params.max_luminance);

    let raw_prev = exposure_state.adapted_luminance;
    let valid_prev = (raw_prev == raw_prev) && raw_prev > 0.0;
    let prev_lum = clamp(
        select(target_lum, raw_prev, valid_prev),
        params.min_luminance,
        params.max_luminance,
    );

    // Log2/EV-space asymmetric temporal eye adaptation (faster toward bright light, slower toward darkness).
    let rate = select(params.speed_down, params.speed_up, target_lum > prev_lum);
    let dt = max(params.delta_time, 0.0);
    let alpha = 1.0 - exp(-dt * rate);
    let new_log_lum = mix(log2(prev_lum), log2(target_lum), alpha);
    let adapted_lum = clamp(exp2(new_log_lum), params.min_luminance, params.max_luminance);

    let raw_mul = params.key_value / max(adapted_lum, 1e-4);
    let safe_mul = clamp(select(1.0, raw_mul, raw_mul == raw_mul), 0.01, 64.0);

    exposure_state.adapted_luminance = adapted_lum;
    exposure_state.multiplier = safe_mul;
    exposure_state.target_luminance = target_lum;
    exposure_state.current_ev = log2(max(target_lum, 1e-5) / 0.125);
}
