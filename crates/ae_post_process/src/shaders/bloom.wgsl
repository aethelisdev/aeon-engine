// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Physically-Based HDR Mip-Chain Bloom & Tonemapping Shader

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var pos = array<vec2<f32>, 6>(
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0)
    );
    var uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0)
    );

    var out: VertexOutput;
    out.position = vec4<f32>(pos[vertex_index], 0.0, 1.0);
    out.uv = uv[vertex_index];
    return out;
}

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var s_diffuse: sampler;

struct BloomParams {
    intensity: f32,
    threshold: f32,
    knee: f32,
    filter_radius: f32,
    clamp_max: f32,
    scatter: f32,
    exposure: f32,
    _pad: f32,
};
@group(1) @binding(0) var<uniform> bloom_params: BloomParams;

@group(2) @binding(0) var t_bloom: texture_2d<f32>;
@group(2) @binding(1) var s_bloom: sampler;

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Guards prefilter inputs against NaN/Inf/negative values and extreme HDR spikes.
fn sanitize_hdr(c: vec3<f32>, clamp_max: f32) -> vec3<f32> {
    let finite_non_neg = select(vec3<f32>(0.0), max(c, vec3<f32>(0.0)), c == c);
    return min(finite_non_neg, vec3<f32>(clamp_max));
}

fn karis_weight(group_avg: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luminance(group_avg));
}

fn soft_threshold(color: vec3<f32>, threshold: f32, knee_ratio: f32) -> vec3<f32> {
    let br = max(color.r, max(color.g, color.b));
    let knee = max(threshold * knee_ratio, 1e-4);
    let soft = clamp(br - threshold + knee, 0.0, 2.0 * knee);
    let rq = (soft * soft) / (4.0 * knee);
    let contrib = max(rq, br - threshold) / max(br, 1e-4);
    return color * clamp(contrib, 0.0, 1.0);
}

fn sample_sanitized(uv: vec2<f32>, clamp_max: f32) -> vec3<f32> {
    return sanitize_hdr(textureSample(t_diffuse, s_diffuse, uv).rgb, clamp_max);
}

// Pass A: 13-tap CoD downsample with Karis averaging + sanitize + soft-knee prefilter.
@fragment
fn fs_prefilter_downsample(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(t_diffuse));
    let uv = in.uv;
    let cmax = bloom_params.clamp_max;

    let a = sample_sanitized(uv + vec2<f32>(-2.0, -2.0) * texel, cmax);
    let b = sample_sanitized(uv + vec2<f32>( 0.0, -2.0) * texel, cmax);
    let c = sample_sanitized(uv + vec2<f32>( 2.0, -2.0) * texel, cmax);

    let d = sample_sanitized(uv + vec2<f32>(-2.0,  0.0) * texel, cmax);
    let e = sample_sanitized(uv, cmax);
    let f = sample_sanitized(uv + vec2<f32>( 2.0,  0.0) * texel, cmax);

    let g = sample_sanitized(uv + vec2<f32>(-2.0,  2.0) * texel, cmax);
    let h = sample_sanitized(uv + vec2<f32>( 0.0,  2.0) * texel, cmax);
    let i = sample_sanitized(uv + vec2<f32>( 2.0,  2.0) * texel, cmax);

    let j = sample_sanitized(uv + vec2<f32>(-1.0, -1.0) * texel, cmax);
    let k = sample_sanitized(uv + vec2<f32>( 1.0, -1.0) * texel, cmax);
    let l = sample_sanitized(uv + vec2<f32>(-1.0,  1.0) * texel, cmax);
    let m = sample_sanitized(uv + vec2<f32>( 1.0,  1.0) * texel, cmax);

    let g0 = (j + k + l + m) * 0.25;
    let g1 = (a + b + d + e) * 0.25;
    let g2 = (b + c + e + f) * 0.25;
    let g3 = (d + e + g + h) * 0.25;
    let g4 = (e + f + h + i) * 0.25;

    let w0 = karis_weight(g0) * 0.5;
    let w1 = karis_weight(g1) * 0.125;
    let w2 = karis_weight(g2) * 0.125;
    let w3 = karis_weight(g3) * 0.125;
    let w4 = karis_weight(g4) * 0.125;

    let w_sum = max(w0 + w1 + w2 + w3 + w4, 1e-5);
    let avg = (g0 * w0 + g1 * w1 + g2 * w2 + g3 * w3 + g4 * w4) / w_sum;
    let extracted = soft_threshold(avg, bloom_params.threshold, bloom_params.knee);
    return vec4<f32>(extracted, 1.0);
}

// Pass B: Progressive 13-tap box downsample across intermediate mip levels.
@fragment
fn fs_downsample(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(t_diffuse));
    let uv = in.uv;

    let a = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-2.0, -2.0) * texel).rgb;
    let b = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 0.0, -2.0) * texel).rgb;
    let c = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 2.0, -2.0) * texel).rgb;

    let d = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-2.0,  0.0) * texel).rgb;
    let e = textureSample(t_diffuse, s_diffuse, uv).rgb;
    let f = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 2.0,  0.0) * texel).rgb;

    let g = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-2.0,  2.0) * texel).rgb;
    let h = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 0.0,  2.0) * texel).rgb;
    let i = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 2.0,  2.0) * texel).rgb;

    let j = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-1.0, -1.0) * texel).rgb;
    let k = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 1.0, -1.0) * texel).rgb;
    let l = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-1.0,  1.0) * texel).rgb;
    let m = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( 1.0,  1.0) * texel).rgb;

    var down = e * 0.125;
    down += (a + c + g + i) * 0.03125;
    down += (b + d + f + h) * 0.0625;
    down += (j + k + l + m) * 0.125;

    return vec4<f32>(max(down, vec3<f32>(0.0)), 1.0);
}

// Pass C: 3x3 tent-filter upsample blended additively (One + One) into the finer mip.
@fragment
fn fs_upsample(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = (1.0 / vec2<f32>(textureDimensions(t_diffuse))) * bloom_params.filter_radius;
    let uv = in.uv;

    let a = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-texel.x,  texel.y)).rgb;
    let b = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(     0.0,  texel.y)).rgb;
    let c = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( texel.x,  texel.y)).rgb;

    let d = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-texel.x,      0.0)).rgb;
    let e = textureSample(t_diffuse, s_diffuse, uv).rgb;
    let f = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( texel.x,      0.0)).rgb;

    let g = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(-texel.x, -texel.y)).rgb;
    let h = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>(     0.0, -texel.y)).rgb;
    let i = textureSample(t_diffuse, s_diffuse, uv + vec2<f32>( texel.x, -texel.y)).rgb;

    let tent = (e * 4.0 + (b + d + f + h) * 2.0 + (a + c + g + i)) * (1.0 / 16.0);
    return vec4<f32>(tent * bloom_params.scatter, 1.0);
}

// Pass D: Final composite (Scene + Mip0 Bloom -> tonemapping -> surface).
@fragment
fn fs_composite(in: VertexOutput) -> @location(0) vec4<f32> {
    let scene_color = textureSample(t_diffuse, s_diffuse, in.uv).rgb;
    let bloom_color = textureSample(t_bloom, s_bloom, in.uv).rgb;

    let combined = scene_color + bloom_color * (bloom_params.intensity * 0.25);
    let result = 1.0 - exp(-max(combined, vec3<f32>(0.0)) * bloom_params.exposure);

    return vec4<f32>(result, 1.0);
}
