// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Convolves an environment cubemap into a cosine-weighted diffuse irradiance cubemap (`32x32`).

const PI: f32 = 3.14159265359;

struct CubeFaceUniform {
    face_index: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0) var env_cube: texture_cube<f32>;
@group(0) @binding(1) var env_sampler: sampler;
@group(1) @binding(0) var<uniform> face: CubeFaceUniform;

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

fn cubemap_face_dir(face_idx: u32, uv: vec2<f32>) -> vec3<f32> {
    let a = uv.x * 2.0 - 1.0;
    let b = 1.0 - uv.y * 2.0;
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
    let normal = cubemap_face_dir(face.face_index, in.uv);
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.z) < 0.999);
    let right = normalize(cross(up, normal));
    let forward = cross(normal, right);

    var irradiance = vec3<f32>(0.0);
    var weight_sum = 0.0;

    let sample_delta = 0.065;
    for (var phi: f32 = 0.0; phi < 2.0 * PI; phi += sample_delta) {
        for (var theta: f32 = 0.0; theta < 0.5 * PI; theta += sample_delta) {
            let sin_t = sin(theta);
            let cos_t = cos(theta);
            let tangent_dir = vec3<f32>(sin_t * cos(phi), sin_t * sin(phi), cos_t);
            let world_dir = tangent_dir.x * right + tangent_dir.y * forward + tangent_dir.z * normal;

            let sample_rgb = max(textureSampleLevel(env_cube, env_sampler, world_dir, 2.0).rgb, vec3<f32>(0.0));
            let w = cos_t * sin_t;
            irradiance += sample_rgb * w;
            weight_sum += w;
        }
    }

    let normalized = irradiance / max(weight_sum, 1e-5);
    return vec4<f32>(normalized, 1.0);
}
