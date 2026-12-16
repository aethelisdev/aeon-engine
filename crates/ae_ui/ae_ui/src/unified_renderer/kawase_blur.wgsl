// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct KawaseUniforms {
    texel_size: vec2<f32>,
    offset: f32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> u_blur: KawaseUniforms;

@group(1) @binding(0)
var t_src: texture_2d<f32>;

@group(1) @binding(1)
var s_linear: sampler;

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
fn fs_downsample(in: FullscreenOut) -> @location(0) vec4<f32> {
    let half_px = u_blur.texel_size * (0.5 + u_blur.offset);
    var sum = textureSample(t_src, s_linear, in.uv) * 4.0;
    sum += textureSample(t_src, s_linear, in.uv - half_px);
    sum += textureSample(t_src, s_linear, in.uv + half_px);
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(half_px.x, -half_px.y));
    sum += textureSample(t_src, s_linear, in.uv - vec2<f32>(half_px.x, -half_px.y));
    return sum / 8.0;
}

@fragment
fn fs_upsample(in: FullscreenOut) -> @location(0) vec4<f32> {
    let d = u_blur.texel_size * (0.5 + u_blur.offset);
    var sum = textureSample(t_src, s_linear, in.uv + vec2<f32>(-d.x * 2.0, 0.0));
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(-d.x, d.y)) * 2.0;
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(0.0, d.y * 2.0));
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(d.x, d.y)) * 2.0;
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(d.x * 2.0, 0.0));
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(d.x, -d.y)) * 2.0;
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(0.0, -d.y * 2.0));
    sum += textureSample(t_src, s_linear, in.uv + vec2<f32>(-d.x, -d.y)) * 2.0;
    return sum / 12.0;
}
