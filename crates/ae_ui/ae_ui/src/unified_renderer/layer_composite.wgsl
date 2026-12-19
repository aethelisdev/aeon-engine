// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct LayerCompositeUniforms {
    mask_inv_row0: vec4<f32>,
    mask_inv_row1: vec4<f32>,
    mask_rect_info: vec4<f32>,
    color_filter: vec4<f32>,
    shadow_color: vec4<f32>,
    uv_and_blur: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_layer: LayerCompositeUniforms;

@group(1) @binding(0)
var t_layer: texture_2d<f32>;

@group(1) @binding(1)
var s_linear: sampler;

@group(2) @binding(0)
var t_mask: texture_2d<f32>;

@group(2) @binding(1)
var s_mask: sampler;

struct FullscreenOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> FullscreenOut {
    var out: FullscreenOut;
    if (idx == 0u) {
        out.clip_pos = vec4<f32>(-1.0, -1.0, 0.0, 1.0);
        out.uv = vec2<f32>(0.0, 1.0);
    } else if (idx == 1u) {
        out.clip_pos = vec4<f32>(3.0, -1.0, 0.0, 1.0);
        out.uv = vec2<f32>(2.0, 1.0);
    } else {
        out.clip_pos = vec4<f32>(-1.0, 3.0, 0.0, 1.0);
        out.uv = vec2<f32>(0.0, -1.0);
    }
    return out;
}

@fragment
fn fs_blur_separable(in: FullscreenOut) -> @location(0) vec4<f32> {
    let step_uv = u_layer.uv_and_blur.xy;
    let weights = array<f32, 7>(
        0.13298,
        0.12579,
        0.10648,
        0.08065,
        0.05467,
        0.03316,
        0.01799
    );
    var acc = textureSample(t_layer, s_linear, in.uv) * weights[0];
    for (var k: i32 = 1; k <= 6; k = k + 1) {
        let off = step_uv * f32(k);
        let w = weights[k];
        let uv_p = clamp(in.uv + off, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
        let uv_n = clamp(in.uv - off, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
        acc = acc + (textureSample(t_layer, s_linear, uv_p) + textureSample(t_layer, s_linear, uv_n)) * w;
    }
    let weight_sum = weights[0] + 2.0 * (
        weights[1] + weights[2] + weights[3] + weights[4] + weights[5] + weights[6]
    );
    return acc / weight_sum;
}

fn sample_mask_clamped(uv: vec2<f32>) -> f32 {
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 0.0;
    }
    return textureSample(t_mask, s_mask, uv).a;
}

fn eval_soft_mask_coverage(uv: vec2<f32>) -> f32 {
    let mask_w = u_layer.mask_rect_info.x;
    let mask_h = u_layer.mask_rect_info.y;
    if (mask_w <= 0.0 || mask_h <= 0.0) {
        return 1.0;
    }
    let logical_pos = uv * u_layer.uv_and_blur.zw;
    let r0 = u_layer.mask_inv_row0;
    let r1 = u_layer.mask_inv_row1;
    let local = vec2<f32>(
        r0.x * logical_pos.x + r0.y * logical_pos.y + r0.z,
        r1.x * logical_pos.x + r1.y * logical_pos.y + r1.z,
    );
    let mask_uv = local / vec2<f32>(mask_w, mask_h) + vec2<f32>(0.5, 0.5);
    let feather_px = u_layer.mask_rect_info.z;

    var cov = 0.0;
    if (feather_px <= 0.001) {
        cov = sample_mask_clamped(mask_uv);
    } else {
        // Separable 5x5 Gaussian kernel ([1, 4, 6, 4, 1] outer product, sum = 256)
        // spanning [-feather_px, +feather_px] to prevent banding on wide soft edges.
        let step_uv = vec2<f32>(feather_px / mask_w, feather_px / mask_h) * 0.5;
        let gauss = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
        var sum = 0.0;
        for (var dy: i32 = -2; dy <= 2; dy = dy + 1) {
            let wy = gauss[dy + 2];
            for (var dx: i32 = -2; dx <= 2; dx = dx + 1) {
                let w = wy * gauss[dx + 2];
                let off = vec2<f32>(f32(dx), f32(dy)) * step_uv;
                sum = sum + sample_mask_clamped(mask_uv + off) * w;
            }
        }
        cov = sum / 256.0;
    }

    let inverted = u_layer.mask_rect_info.w > 0.5;
    return select(cov, 1.0 - cov, inverted);
}

@fragment
fn fs_composite(in: FullscreenOut) -> @location(0) vec4<f32> {
    let sample_uv = in.uv - u_layer.uv_and_blur.xy;
    if (sample_uv.x < 0.0 || sample_uv.x > 1.0 || sample_uv.y < 0.0 || sample_uv.y > 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let tex_pm = textureSample(t_layer, s_linear, sample_uv);
    let mask_cov = eval_soft_mask_coverage(in.uv);
    let composite_alpha = u_layer.color_filter.x;

    // DropShadow silhouette branch
    if (u_layer.shadow_color.a > 0.0) {
        let shadow_a = tex_pm.a * u_layer.shadow_color.a * composite_alpha * mask_cov;
        if (shadow_a <= 0.0005) {
            discard;
        }
        return vec4<f32>(u_layer.shadow_color.rgb * shadow_a, shadow_a);
    }

    let final_alpha = tex_pm.a * composite_alpha * mask_cov;
    if (final_alpha <= 0.0005) {
        discard;
    }

    var rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
    rgb = rgb * u_layer.color_filter.y;
    rgb = max((rgb - vec3<f32>(0.5)) * u_layer.color_filter.z + vec3<f32>(0.5), vec3<f32>(0.0));
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    rgb = max(mix(vec3<f32>(luma), rgb, u_layer.color_filter.w), vec3<f32>(0.0));
    return vec4<f32>(rgb * final_alpha, final_alpha);
}
