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

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let tex_sample = textureSample(t_diffuse, s_diffuse, in.uv);
    let fill_rgba = in.color * tex_sample;
    let fill_pm = vec4<f32>(fill_rgba.rgb * fill_rgba.a, fill_rgba.a);

    if (in.rect_half_ext.x > 0.0 && in.rect_half_ext.y > 0.0) {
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

    return fill_pm;
}
