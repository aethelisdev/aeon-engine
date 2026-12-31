// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct CameraUniform {
    view_proj: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;

@group(1) @binding(1)
var s_diffuse: sampler;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
};

struct InstanceInput {
    @location(2) model_matrix_0: vec4<f32>,
    @location(3) model_matrix_1: vec4<f32>,
    @location(4) model_matrix_2: vec4<f32>,
    @location(5) model_matrix_3: vec4<f32>,
    @location(6) uv_rect: vec4<f32>,
    @location(7) tint: vec4<f32>,
    @location(8) tile_repeat: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) tile_uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) @interpolate(flat) uv_rect: vec4<f32>,
    @location(3) @interpolate(flat) tile_repeat: vec2<f32>,
};

@vertex
fn vs_main(
    vertex: VertexInput,
    instance: InstanceInput,
) -> VertexOutput {
    let model_matrix = mat4x4<f32>(
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
    );

    let world_pos = model_matrix * vec4<f32>(vertex.position, 0.0, 1.0);

    var out: VertexOutput;
    out.clip_position = camera.view_proj * world_pos;
    out.tile_uv = vertex.uv * instance.tile_repeat;
    out.tint = instance.tint;
    out.uv_rect = instance.uv_rect;
    out.tile_repeat = instance.tile_repeat;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv_min = in.uv_rect.xy;
    let uv_max = in.uv_rect.zw;
    let uv_size = uv_max - uv_min;

    // Sample continuous screen-space derivatives before `fract` wrapping so mipmap
    // selection remains artifact-free along repeating atlas tile seams.
    let uv_ddx = dpdx(in.tile_uv) * uv_size;
    let uv_ddy = dpdy(in.tile_uv) * uv_size;
    let wrap_mask = vec2<bool>(in.tile_repeat.x != 1.0, in.tile_repeat.y != 1.0);
    let local_uv = select(in.tile_uv, fract(in.tile_uv), wrap_mask);
    let raw_uv = uv_min + local_uv * uv_size;

    // Clamp non-tiled sprites and atlas sub-rects by half a texel so linear/mip filtering
    // never bleeds opposite-border or neighboring-frame pixels along tile seams.
    let tex_dims = max(vec2<f32>(textureDimensions(t_diffuse, 0)), vec2<f32>(1.0));
    let half_texel = 0.5 / tex_dims;
    let inset_min = min(uv_min + half_texel, (uv_min + uv_max) * 0.5);
    let inset_max = max(uv_max - half_texel, (uv_min + uv_max) * 0.5);
    let clamped_uv = clamp(raw_uv, inset_min, inset_max);
    let final_uv = select(clamped_uv, raw_uv, wrap_mask);

    let tex_color = textureSampleGrad(t_diffuse, s_diffuse, final_uv, uv_ddx, uv_ddy);
    let final_color = tex_color * in.tint;

    // Discard completely transparent fragments for optimal rasterizer efficiency
    if (final_color.a <= 0.001) {
        discard;
    }

    return final_color;
}
