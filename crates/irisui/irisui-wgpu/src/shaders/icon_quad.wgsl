// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Iris UI Crisp UI Icon Shader (`Texture2D` shelf atlas)
// Expects `rect` already snapped to integer physical pixels and maps directly against the real
// physical framebuffer dimensions (`u_globals.physical_screen_size`) without dividing by DPI.

struct IconGlobals {
    physical_screen_size: vec2<f32>,
    padding: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_globals: IconGlobals;

@group(1) @binding(0)
var t_icon_atlas: texture_2d<f32>;
@group(1) @binding(1)
var s_icon_nearest: sampler;

struct VertexInput {
    @location(0) position: vec2<f32>, // Unit quad [0.0 .. 1.0]
};

struct InstanceInput {
    @location(1) rect: vec4<f32>,      // Physical pixels [x, y, width, height]
    @location(2) uv_rect: vec4<f32>,   // [u0, v0, u1, v1]
    @location(3) tint: vec4<f32>,      // Tint RGBA (RGB multiplied by tint.a)
    @location(4) clip_rect: vec4<f32>, // Physical clip [min_x, min_y, max_x, max_y]
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) screen_pos: vec2<f32>,
    @location(3) clip_bounds: vec4<f32>,
};

@vertex
fn vs_main(vertex: VertexInput, instance: InstanceInput) -> VertexOutput {
    var out: VertexOutput;

    let pixel_pos = instance.rect.xy + vertex.position * instance.rect.zw;
    let ndc_x = (pixel_pos.x / u_globals.physical_screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (pixel_pos.y / u_globals.physical_screen_size.y) * 2.0;

    out.clip_position = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(instance.uv_rect.xy, instance.uv_rect.zw, vertex.position);
    out.tint = instance.tint;
    out.screen_pos = pixel_pos;
    out.clip_bounds = instance.clip_rect;

    return out;
}

fn passes_clip(in: VertexOutput) -> bool {
    if (in.clip_bounds.z > in.clip_bounds.x && in.clip_bounds.w > in.clip_bounds.y) {
        if (in.screen_pos.x < in.clip_bounds.x || in.screen_pos.x > in.clip_bounds.z ||
            in.screen_pos.y < in.clip_bounds.y || in.screen_pos.y > in.clip_bounds.w) {
            return false;
        }
    }
    return true;
}

// Path B (`Rgba16Float` linear premultiplied): texel is already premultiplied in linear space.
@fragment
fn fs_main_premul(in: VertexOutput) -> @location(0) vec4<f32> {
    if (!passes_clip(in)) {
        discard;
    }
    let tex = textureSample(t_icon_atlas, s_icon_nearest, in.uv);
    return vec4<f32>(tex.rgb * in.tint.rgb * in.tint.a, tex.a * in.tint.a);
}

// Path A fallback (`Rgba8UnormSrgb` straight sRGB): premultiply after hardware sRGB decode.
@fragment
fn fs_main_straight_srgb(in: VertexOutput) -> @location(0) vec4<f32> {
    if (!passes_clip(in)) {
        discard;
    }
    let straight = textureSample(t_icon_atlas, s_icon_nearest, in.uv);
    let tex = vec4<f32>(straight.rgb * straight.a, straight.a);
    return vec4<f32>(tex.rgb * in.tint.rgb * in.tint.a, tex.a * in.tint.a);
}
