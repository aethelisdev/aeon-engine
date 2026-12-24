// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Shared analytical SDF and MTSDF math helpers prepended to unified UI WGSL shaders.

const EDGE_THRESHOLD: f32 = 127.0 / 255.0;

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let clamped_b = max(b, vec2<f32>(0.0, 0.0));
    let clamped_r = min(max(r, 0.0), min(clamped_b.x, clamped_b.y));
    let q = abs(p) - clamped_b + vec2<f32>(clamped_r, clamped_r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - clamped_r;
}

fn sd_mask_shape_from_params(
    logical_pos: vec2<f32>,
    r0: vec4<f32>,
    r1: vec4<f32>,
    shape: vec4<f32>,
) -> f32 {
    let p = vec2<f32>(
        r0.x * logical_pos.x + r0.y * logical_pos.y + r0.z,
        r1.x * logical_pos.x + r1.y * logical_pos.y + r1.z,
    );
    let half_ext = shape.xy;
    if (shape.w > 1.5) {
        return length(p) - min(half_ext.x, half_ext.y);
    }
    let corner_radius = select(0.0, shape.z, shape.w > 0.5);
    return sd_rounded_box(p, half_ext, corner_radius);
}

fn median3(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

fn compute_msdf_screen_px_range(uv: vec2<f32>, unit_range: vec2<f32>) -> f32 {
    let uv_deriv = max(fwidth(uv), vec2<f32>(1e-5, 1e-5));
    let screen_tex_size = vec2<f32>(1.0, 1.0) / uv_deriv;
    return max(0.5 * dot(unit_range, screen_tex_size), 1.0);
}

fn linear_to_pq_channel(normalized_nits: f32) -> f32 {
    let y = clamp(normalized_nits, 0.0, 1.0);
    let m1: f32 = 2610.0 / 16384.0;
    let m2: f32 = (2523.0 / 4096.0) * 128.0;
    let c1: f32 = 3424.0 / 4096.0;
    let c2: f32 = (2413.0 / 4096.0) * 32.0;
    let c3: f32 = (2392.0 / 4096.0) * 32.0;
    let ym1 = pow(y, m1);
    return pow((c1 + c2 * ym1) / (1.0 + c3 * ym1), m2);
}

// Applies wide-gamut primary conversion and HDR paper-white transfer to premultiplied RGBA.
// Mode 0 = SDR passthrough (exact legacy output), 1 = Linear / scRGB, 2 = ST 2084 PQ.
fn apply_hdr_output(
    pm_rgba: vec4<f32>,
    row0: vec4<f32>,
    row1: vec4<f32>,
    row2: vec4<f32>,
    hdr_params: vec4<f32>,
) -> vec4<f32> {
    let mode = hdr_params.y;
    if (mode < 0.5) {
        return pm_rgba;
    }
    let scale = max(hdr_params.x, 0.0);
    let rgb = max(pm_rgba.rgb, vec3<f32>(0.0));
    let gamut_rgb = vec3<f32>(
        dot(row0.xyz, rgb),
        dot(row1.xyz, rgb),
        dot(row2.xyz, rgb),
    );
    if (mode < 1.5) {
        return vec4<f32>(max(gamut_rgb, vec3<f32>(0.0)) * scale, pm_rgba.a);
    }
    let a = max(pm_rgba.a, 1e-5);
    let straight_nits = max(gamut_rgb / a, vec3<f32>(0.0)) * (scale / 10000.0);
    let pq = vec3<f32>(
        linear_to_pq_channel(straight_nits.r),
        linear_to_pq_channel(straight_nits.g),
        linear_to_pq_channel(straight_nits.b),
    );
    return vec4<f32>(pq * pm_rgba.a, pm_rgba.a);
}
