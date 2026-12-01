// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Stage 7 64-Bin Log2-Luminance Histogram Compute Pass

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

@group(0) @binding(0) var t_hdr_scene: texture_2d<f32>;

@group(1) @binding(0) var<uniform> params: AutoExposureUniform;
@group(1) @binding(1) var<storage, read_write> histogram_bins: array<atomic<u32>, 64>;

var<workgroup> histogram_shared: array<atomic<u32>, 64>;

fn luminance_to_bin(lum: f32, min_log_lum: f32, inv_log_lum_range: f32) -> u32 {
    if lum < 1e-5 {
        return 0u;
    }
    let log_norm = clamp((log2(lum) - min_log_lum) * inv_log_lum_range, 0.0, 1.0);
    return min(u32(log_norm * 63.0 + 0.5), 63u);
}

@compute @workgroup_size(16, 16, 1)
fn cs_histogram(
    @builtin(global_invocation_id) global_id: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32,
) {
    if local_index < 64u {
        atomicStore(&histogram_shared[local_index], 0u);
    }
    workgroupBarrier();

    // 2x2 strided decimation samples evenly across the viewport at 1/4 atomic traffic.
    let dims = textureDimensions(t_hdr_scene);
    let coord = vec2<u32>(global_id.x * 2u, global_id.y * 2u);
    if coord.x < dims.x && coord.y < dims.y {
        let color = textureLoad(t_hdr_scene, vec2<i32>(coord), 0).rgb;
        let finite_rgb = select(vec3<f32>(0.0), max(color, vec3<f32>(0.0)), color == color);
        let lum = dot(finite_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let bin = luminance_to_bin(lum, params.min_log_lum, params.inv_log_lum_range);
        atomicAdd(&histogram_shared[bin], 1u);
    }
    workgroupBarrier();

    if local_index < 64u {
        let count = atomicLoad(&histogram_shared[local_index]);
        if count > 0u {
            atomicAdd(&histogram_bins[local_index], count);
        }
    }
}
