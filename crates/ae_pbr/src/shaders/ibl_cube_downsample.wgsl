// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bilinearly downsamples one cubemap mip level into the next finer-to-coarser mip level.

struct CubeDownsampleUniform {
    face_index: u32,
    texel_delta: f32,
    _pad0: f32,
    _pad1: f32,
}

@group(0) @binding(0) var src_cube: texture_cube<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(1) @binding(0) var<uniform> params: CubeDownsampleUniform;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32((vid & 1u) << 2u);
    let y = f32((vid & 2u) << 1u);
    out.clip_position = vec4<f32>(x - 1.0, 1.0 - y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5, y * 0.5);
    return out;
}

fn cubemap_face_dir(face_idx: u32, a: f32, b: f32) -> vec3<f32> {
    switch face_idx {
        case 0u: { return normalize(vec3<f32>( 1.0,  b,   -a)); }
        case 1u: { return normalize(vec3<f32>(-1.0,  b,    a)); }
        case 2u: { return normalize(vec3<f32>( a,    1.0, -b)); }
        case 3u: { return normalize(vec3<f32>( a,   -1.0,  b)); }
        case 4u: { return normalize(vec3<f32>( a,    b,    1.0)); }
        default: { return normalize(vec3<f32>(-a,    b,   -1.0)); }
    }
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let a = in.uv.x * 2.0 - 1.0;
    let b = 1.0 - in.uv.y * 2.0;
    let d = params.texel_delta;

    let c0 = textureSampleLevel(src_cube, src_sampler, cubemap_face_dir(params.face_index, a - d, b - d), 0.0).rgb;
    let c1 = textureSampleLevel(src_cube, src_sampler, cubemap_face_dir(params.face_index, a + d, b - d), 0.0).rgb;
    let c2 = textureSampleLevel(src_cube, src_sampler, cubemap_face_dir(params.face_index, a - d, b + d), 0.0).rgb;
    let c3 = textureSampleLevel(src_cube, src_sampler, cubemap_face_dir(params.face_index, a + d, b + d), 0.0).rgb;
    let center = textureSampleLevel(src_cube, src_sampler, cubemap_face_dir(params.face_index, a, b), 0.0).rgb;

    let filtered = (center * 0.28 + (c0 + c1 + c2 + c3) * 0.18);
    return vec4<f32>(max(filtered, vec3<f32>(0.0)), 1.0);
}
