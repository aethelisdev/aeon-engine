// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Physically-Based HDR Mip-Chain Bloom & Filmic Tonemapping Shader (ACES Fitted / AgX / Neutral)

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
    energy_norm: f32,
    tint_r: f32,
    tint_g: f32,
    tint_b: f32,
    tonemap_mode: u32,
    blend_mode: u32,
    surface_is_srgb: u32,
    _pad0: f32,
    _pad1: f32,
};
struct ExposureState {
    adapted_luminance: f32,
    multiplier: f32,
    target_luminance: f32,
    current_ev: f32,
};

@group(1) @binding(0) var<uniform> bloom_params: BloomParams;
@group(1) @binding(1) var<uniform> exposure_state: ExposureState;

@group(2) @binding(0) var t_bloom: texture_2d<f32>;
@group(2) @binding(1) var s_bloom: sampler;

fn effective_exposure() -> f32 {
    let ae = select(
        1.0,
        clamp(exposure_state.multiplier, 0.01, 64.0),
        exposure_state.multiplier == exposure_state.multiplier
    );
    return max(bloom_params.exposure, 0.0) * ae;
}

fn safe_pow_rgb(v: vec3<f32>, exponent: f32) -> vec3<f32> {
    let positive = max(v, vec3<f32>(1e-6));
    return select(vec3<f32>(0.0), pow(positive, vec3<f32>(exponent)), v > vec3<f32>(0.0));
}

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

// Stephen Hill Fitted ACES: sRGB -> XYZ -> D65_2_D60 -> AP1 -> RRT_SAT
const ACES_INPUT_MAT = mat3x3<f32>(
    vec3<f32>(0.59719, 0.07600, 0.02840),
    vec3<f32>(0.35458, 0.90834, 0.13383),
    vec3<f32>(0.04823, 0.01566, 0.83777)
);

// Stephen Hill Fitted ACES: ODT_SAT -> XYZ -> D60_2_D65 -> sRGB
const ACES_OUTPUT_MAT = mat3x3<f32>(
    vec3<f32>( 1.60475, -0.10208, -0.00327),
    vec3<f32>(-0.53108,  1.10813, -0.07276),
    vec3<f32>(-0.07367, -0.00605,  1.07602)
);

fn rrt_and_odt_fit(v: vec3<f32>) -> vec3<f32> {
    let a = v * (v + vec3<f32>(0.0245786)) - vec3<f32>(0.000090537);
    let b = v * (0.983729 * v + vec3<f32>(0.4329510)) + vec3<f32>(0.238081);
    return a / b;
}

fn aces_fitted(color: vec3<f32>) -> vec3<f32> {
    let ap1 = ACES_INPUT_MAT * max(color, vec3<f32>(0.0));
    let curved = rrt_and_odt_fit(ap1);
    let srgb_linear = ACES_OUTPUT_MAT * curved;
    return clamp(srgb_linear, vec3<f32>(0.0), vec3<f32>(1.0));
}

// AgX Inset & Outset matrices (column-major WGSL layout for linear sRGB working primaries).
const AGX_INSET_MAT = mat3x3<f32>(
    vec3<f32>(0.84247906, 0.04232824, 0.04237565),
    vec3<f32>(0.07843360, 0.87846864, 0.07843360),
    vec3<f32>(0.07922375, 0.07916613, 0.87914297)
);

const AGX_OUTSET_MAT = mat3x3<f32>(
    vec3<f32>( 1.19687901, -0.05289685, -0.05297164),
    vec3<f32>(-0.09802088,  1.15190313, -0.09804345),
    vec3<f32>(-0.09902974, -0.09896118,  1.15107367)
);

const AGX_MIN_EV: f32 = -12.473931;
const AGX_MAX_EV: f32 = 4.026069;

fn agx_default_contrast_approx(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5     * x4 * x2
         - 40.14    * x4 * x
         + 31.96    * x4
         - 6.868    * x2 * x
         + 0.4298   * x2
         + 0.1191   * x
         - 0.00232;
}

fn agx_look_punchy(val: vec3<f32>) -> vec3<f32> {
    let luma = dot(val, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shaped = safe_pow_rgb(val, 1.35);
    return vec3<f32>(luma) + 1.4 * (shaped - vec3<f32>(luma));
}

fn agx_fitted(color: vec3<f32>) -> vec3<f32> {
    var val = AGX_INSET_MAT * max(color, vec3<f32>(0.0));
    val = max(val, vec3<f32>(1e-10));
    val = clamp((log2(val) - AGX_MIN_EV) / (AGX_MAX_EV - AGX_MIN_EV), vec3<f32>(0.0), vec3<f32>(1.0));
    val = agx_default_contrast_approx(val);
    val = agx_look_punchy(val);
    val = AGX_OUTSET_MAT * val;
    val = clamp(val, vec3<f32>(0.0), vec3<f32>(1.0));
    return safe_pow_rgb(val, 2.2);
}

fn apply_tonemap(hdr_color: vec3<f32>, mode: u32) -> vec3<f32> {
    let safe_hdr = max(hdr_color, vec3<f32>(0.0));
    if mode == 1u {
        return clamp(vec3<f32>(1.0) - exp(-safe_hdr), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if mode == 2u {
        return clamp(safe_hdr, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if mode == 3u {
        return agx_fitted(safe_hdr);
    }
    return aces_fitted(safe_hdr);
}

// Pass A: 13-tap downsample with Karis averaging + sanitize + soft-knee prefilter.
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

    let exposure = effective_exposure();
    let e0 = g0 * exposure;
    let e1 = g1 * exposure;
    let e2 = g2 * exposure;
    let e3 = g3 * exposure;
    let e4 = g4 * exposure;

    let w0 = karis_weight(e0) * 0.5;
    let w1 = karis_weight(e1) * 0.125;
    let w2 = karis_weight(e2) * 0.125;
    let w3 = karis_weight(e3) * 0.125;
    let w4 = karis_weight(e4) * 0.125;

    let w_sum = max(w0 + w1 + w2 + w3 + w4, 1e-5);
    let avg = (e0 * w0 + e1 * w1 + e2 * w2 + e3 * w3 + e4 * w4) / w_sum;
    let extracted = min(soft_threshold(avg, bloom_params.threshold, bloom_params.knee), vec3<f32>(60000.0));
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

// Pass D: Configurable composite (Additive / EnergyConserving) + Filmic (ACES Fitted / AgX / Neutral).
@fragment
fn fs_composite(in: VertexOutput) -> @location(0) vec4<f32> {
    let scene_raw = textureSample(t_diffuse, s_diffuse, in.uv).rgb;
    let scene_hdr = select(vec3<f32>(0.0), max(scene_raw, vec3<f32>(0.0)), scene_raw == scene_raw);
    let exposed_scene = scene_hdr * effective_exposure();

    let tint = vec3<f32>(bloom_params.tint_r, bloom_params.tint_g, bloom_params.tint_b);
    let bloom_raw = max(textureSample(t_bloom, s_bloom, in.uv).rgb, vec3<f32>(0.0));
    let bloom_hdr = bloom_raw * bloom_params.energy_norm * tint;

    var combined: vec3<f32>;
    if bloom_params.blend_mode == 1u {
        let scatter_mix = clamp(bloom_params.intensity * bloom_params.scatter, 0.0, 1.0);
        combined = mix(exposed_scene, bloom_hdr, scatter_mix);
    } else {
        combined = exposed_scene + bloom_hdr * bloom_params.intensity;
    }

    var mapped = apply_tonemap(combined, bloom_params.tonemap_mode);
    if bloom_params.surface_is_srgb == 0u {
        mapped = safe_pow_rgb(mapped, 1.0 / 2.2);
    }

    return vec4<f32>(mapped, 1.0);
}
