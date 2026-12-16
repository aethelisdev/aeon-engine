// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct UiPassUniforms {
    view_proj: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> u_pass: UiPassUniforms;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;

@group(1) @binding(1)
var s_diffuse: sampler;

struct VertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) rect_local: vec2<f32>,
    @location(3) rect_half_ext: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) border_color: vec4<f32>,
    @location(6) sdf_params: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rect_local: vec2<f32>,
    @location(2) rect_half_ext: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) sdf_params: vec4<f32>,
};

const EDGE_THRESHOLD: f32 = 127.0 / 255.0;

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u_pass.view_proj * vec4<f32>(v.pos, 0.0, 1.0);
    out.uv = v.uv;
    out.rect_local = v.rect_local;
    out.rect_half_ext = v.rect_half_ext;
    out.color = v.color;
    out.border_color = v.border_color;
    out.sdf_params = v.sdf_params;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let clamped_r = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(clamped_r, clamped_r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - clamped_r;
}

fn median3(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

fn compute_msdf_screen_px_range(uv: vec2<f32>, unit_range: vec2<f32>) -> f32 {
    let uv_deriv = max(fwidth(uv), vec2<f32>(1e-5, 1e-5));
    let screen_tex_size = vec2<f32>(1.0, 1.0) / uv_deriv;
    return max(0.5 * dot(unit_range, screen_tex_size), 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let tex_sample = textureSample(t_diffuse, s_diffuse, in.uv);

    // 1. Rounded SDF panel / quad mode
    if (in.rect_half_ext.x > 0.0 && in.rect_half_ext.y > 0.0) {
        let fill_rgba = in.color * tex_sample;
        let fill_pm = vec4<f32>(fill_rgba.rgb * fill_rgba.a, fill_rgba.a);
        let d = sd_rounded_box(in.rect_local, in.rect_half_ext, in.sdf_params.x);
        let aa = max(fwidth(d), 0.75);
        let outer_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d);
        let border_w = in.sdf_params.y;
        if (border_w > 0.0) {
            let inner_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d + border_w);
            let stroke_pm = vec4<f32>(in.border_color.rgb * in.border_color.a, in.border_color.a);
            return mix(stroke_pm, fill_pm, inner_cov) * outer_cov;
        }
        return fill_pm * outer_cov;
    }

    // 2. MTSDF soft drop-shadow / dilated underlay mode (reads true SDF alpha channel)
    if (in.rect_half_ext.x < -1.5) {
        let screen_px_range = compute_msdf_screen_px_range(in.uv, in.sdf_params.xy);
        let sd_true = (tex_sample.a - EDGE_THRESHOLD) + in.sdf_params.z;
        let soft = max(in.sdf_params.w, 0.5);
        let alpha = smoothstep(-soft, soft, screen_px_range * sd_true + 0.5);
        let a = in.color.a * alpha;
        return vec4<f32>(in.color.rgb * a, a);
    }

    // 3. MTSDF crisp multi-channel glyph fill + optional outline stroke mode
    if (in.rect_half_ext.x < -0.5) {
        let screen_px_range = compute_msdf_screen_px_range(in.uv, in.sdf_params.xy);
        let msd = median3(tex_sample.r, tex_sample.g, tex_sample.b);
        let sd = msd - EDGE_THRESHOLD;
        let fill_cov = clamp(screen_px_range * sd + 0.5, 0.0, 1.0);
        let fill_pm = vec4<f32>(in.color.rgb * in.color.a, in.color.a);
        let outline_norm = in.sdf_params.z;
        if (outline_norm > 0.0001) {
            let outer_cov = clamp(screen_px_range * (sd + outline_norm) + 0.5, 0.0, 1.0);
            let stroke_pm = vec4<f32>(in.border_color.rgb * in.border_color.a, in.border_color.a);
            return mix(stroke_pm, fill_pm, fill_cov) * outer_cov;
        }
        return fill_pm * fill_cov;
    }

    // 4. Standard hinted bitmap glyph / textured quad / triangle mode
    let fill_rgba = in.color * tex_sample;
    return vec4<f32>(fill_rgba.rgb * fill_rgba.a, fill_rgba.a);
}
