// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Parametric UI post-process shader effect kernels evaluated over isolated layer surfaces:
// Grayscale, Dissolve, GlowPulse, WaveDistort, ChromaticAberration, OutlinePulse, and ColorRamp.

struct ShaderEffectUniforms {
    // [kind_id (0..6), amount, speed, time]
    header: vec4<f32>,
    // [scale, target_w, target_h, composite_alpha]
    metrics: vec4<f32>,
    // [min_u, min_v, max_u, max_v] normalized bounds of the owning element inside the target.
    bounds_uv: vec4<f32>,
    color: vec4<f32>,
    params: vec4<f32>,
    gamut_row0: vec4<f32>,
    gamut_row1: vec4<f32>,
    gamut_row2: vec4<f32>,
    hdr_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_fx: ShaderEffectUniforms;

@group(1) @binding(0)
var t_layer: texture_2d<f32>;

@group(1) @binding(1)
var s_linear: sampler;

const TAU: f32 = 6.283185307179586;

fn hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i + vec2<f32>(0.0, 0.0));
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sample_clamped(uv: vec2<f32>) -> vec4<f32> {
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return textureSample(t_layer, s_linear, uv);
}

fn neighbor_max_alpha(uv: vec2<f32>, radius_px: f32) -> f32 {
    let texel = vec2<f32>(
        radius_px / max(u_fx.metrics.y, 1.0),
        radius_px / max(u_fx.metrics.z, 1.0),
    );
    var m = 0.0;
    m = max(m, sample_clamped(uv + vec2<f32>(texel.x, 0.0)).a);
    m = max(m, sample_clamped(uv - vec2<f32>(texel.x, 0.0)).a);
    m = max(m, sample_clamped(uv + vec2<f32>(0.0, texel.y)).a);
    m = max(m, sample_clamped(uv - vec2<f32>(0.0, texel.y)).a);
    m = max(m, sample_clamped(uv + vec2<f32>(texel.x, texel.y)).a);
    m = max(m, sample_clamped(uv + vec2<f32>(-texel.x, texel.y)).a);
    m = max(m, sample_clamped(uv + vec2<f32>(texel.x, -texel.y)).a);
    m = max(m, sample_clamped(uv + vec2<f32>(-texel.x, -texel.y)).a);
    return m;
}

fn eval_shader_effect(in: FullscreenOut) -> vec4<f32> {
    let kind = u32(u_fx.header.x + 0.5);
    let amount = u_fx.header.y;
    let speed = u_fx.header.z;
    let time = u_fx.header.w;
    let scale = max(u_fx.metrics.x, 0.01);
    let comp_a = u_fx.metrics.w;
    let span = max(u_fx.bounds_uv.zw - u_fx.bounds_uv.xy, vec2<f32>(1e-4, 1e-4));
    let local_uv = (in.uv - u_fx.bounds_uv.xy) / span;

    // 0: Grayscale (Rec.709 desaturation blended by amount).
    if (kind == 0u) {
        let tex_pm = sample_clamped(in.uv);
        let a = tex_pm.a * comp_a;
        if (a <= 0.0005) {
            discard;
        }
        let rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
        let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let mixed = mix(rgb, vec3<f32>(luma), clamp(amount, 0.0, 1.0));
        return vec4<f32>(mixed * a, a);
    }

    // 1: Dissolve (deterministic procedural noise threshold + edge burn glow).
    if (kind == 1u) {
        let tex_pm = sample_clamped(in.uv);
        let a = tex_pm.a * comp_a;
        if (a <= 0.0005) {
            discard;
        }
        let n = value_noise(local_uv * scale * 8.0);
        let thresh = clamp(amount, 0.0, 1.0);
        if (n < thresh) {
            discard;
        }
        let edge_w = clamp(u_fx.params.x * 0.12, 0.02, 0.25);
        let edge = 1.0 - smoothstep(thresh, thresh + edge_w, n);
        let rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
        let out_rgb = mix(rgb, u_fx.color.rgb, edge * u_fx.color.a);
        return vec4<f32>(out_rgb * a, a);
    }

    // 2: GlowPulse (sinusoidal emissive tint + soft outer alpha halo).
    if (kind == 2u) {
        let tex_pm = sample_clamped(in.uv);
        let pulse = 0.5 + 0.5 * sin(time * speed * TAU);
        let strength = clamp(amount * (0.4 + 0.6 * pulse), 0.0, 2.0);
        let halo_a = neighbor_max_alpha(in.uv, max(scale * 3.0, 1.0)) * (1.0 - tex_pm.a);
        if (tex_pm.a > 0.0005) {
            let rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
            let boosted = rgb + u_fx.color.rgb * strength * u_fx.color.a;
            let a = tex_pm.a * comp_a;
            return vec4<f32>(boosted * a, a);
        }
        let ga = halo_a * min(strength, 1.0) * u_fx.color.a * comp_a;
        if (ga <= 0.0005) {
            discard;
        }
        return vec4<f32>(u_fx.color.rgb * ga, ga);
    }

    // 3: WaveDistort (sinusoidal UV displacement scaled by amount & speed).
    if (kind == 3u) {
        let wave_x = sin(local_uv.y * scale * TAU + time * speed * TAU);
        let wave_y = cos(local_uv.x * scale * TAU + time * speed * TAU);
        let dir_w = u_fx.params.xy;
        let uv_off = vec2<f32>(wave_x * dir_w.x, wave_y * dir_w.y) * amount * 0.06;
        let tex_pm = sample_clamped(in.uv + uv_off);
        let a = tex_pm.a * comp_a;
        if (a <= 0.0005) {
            discard;
        }
        let rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
        return vec4<f32>(rgb * a, a);
    }

    // 4: ChromaticAberration (horizontal RGB split driven by amount * scale).
    if (kind == 4u) {
        let shift = vec2<f32>(amount * 0.025 * scale, 0.0);
        let cr = sample_clamped(in.uv + shift);
        let cg = sample_clamped(in.uv);
        let cb = sample_clamped(in.uv - shift);
        let max_a = max(cr.a, max(cg.a, cb.a)) * comp_a;
        if (max_a <= 0.0005) {
            discard;
        }
        let r_s = select(0.0, cr.r / cr.a, cr.a > 1e-5);
        let g_s = select(0.0, cg.g / cg.a, cg.a > 1e-5);
        let b_s = select(0.0, cb.b / cb.a, cb.a > 1e-5);
        return vec4<f32>(vec3<f32>(r_s, g_s, b_s) * max_a, max_a);
    }

    // 5: OutlinePulse (smooth anti-aliased pulsing silhouette alpha ring).
    if (kind == 5u) {
        let tex_pm = sample_clamped(in.uv);
        let pulse = 0.5 + 0.5 * sin(time * speed * TAU);
        let edge_a = neighbor_max_alpha(in.uv, max(scale * 2.0, 1.0));
        let oa = edge_a * clamp(amount * (0.35 + 0.65 * pulse), 0.0, 1.0) * u_fx.color.a * comp_a;
        let outline_pm = vec4<f32>(u_fx.color.rgb * oa, oa);
        let fg_a = tex_pm.a * comp_a;
        let fg_pm = vec4<f32>(tex_pm.rgb * comp_a, fg_a);
        let out_pm = mix(outline_pm, fg_pm, smoothstep(0.0, 0.2, tex_pm.a));
        if (out_pm.a <= 0.0005) {
            discard;
        }
        return out_pm;
    }

    // 6: ColorRamp (luminance remap from color [dark] to clamped params [bright], blended by amount).
    let tex_pm = sample_clamped(in.uv);
    let a = tex_pm.a * comp_a;
    if (a <= 0.0005) {
        discard;
    }
    let rgb = tex_pm.rgb / max(tex_pm.a, 1e-5);
    let luma = clamp(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    let bright_stop = clamp(u_fx.params.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let ramp_rgb = mix(u_fx.color.rgb, bright_stop, luma);
    let out_rgb = mix(rgb, ramp_rgb, clamp(amount, 0.0, 1.0));
    return vec4<f32>(out_rgb * a, a);
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    return apply_hdr_output(
        eval_shader_effect(in),
        u_fx.gamut_row0,
        u_fx.gamut_row1,
        u_fx.gamut_row2,
        u_fx.hdr_params,
    );
}
