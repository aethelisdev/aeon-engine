// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Convolves an environment cubemap across roughness mip levels via GGX importance sampling.

const PI: f32 = 3.14159265359;
const SAMPLE_COUNT: u32 = 64u;

struct CubePrefilterUniform {
    face_index: u32,
    roughness: f32,
    env_resolution: f32,
    max_env_mip: f32,
}

@group(0) @binding(0) var env_cube: texture_cube<f32>;
@group(0) @binding(1) var env_sampler: sampler;
@group(1) @binding(0) var<uniform> params: CubePrefilterUniform;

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

fn radical_inverse_vdc(bits_in: u32) -> f32 {
    var bits = bits_in;
    bits = (bits << 16u) | (bits >> 16u);
    bits = ((bits & 0x55555555u) << 1u) | ((bits & 0xAAAAAAAAu) >> 1u);
    bits = ((bits & 0x33333333u) << 2u) | ((bits & 0xCCCCCCCCu) >> 2u);
    bits = ((bits & 0x0F0F0F0Fu) << 4u) | ((bits & 0xF0F0F0F0u) >> 4u);
    bits = ((bits & 0x00FF00FFu) << 8u) | ((bits & 0xFF00FF00u) >> 8u);
    return f32(bits) * 2.3283064365386963e-10;
}

fn hammersley(i: u32, n: u32) -> vec2<f32> {
    return vec2<f32>(f32(i) / f32(n), radical_inverse_vdc(i));
}

fn importance_sample_ggx(xi: vec2<f32>, normal: vec3<f32>, roughness: f32) -> vec3<f32> {
    let a = roughness * roughness;
    let phi = 2.0 * PI * xi.x;
    let cos_theta = sqrt((1.0 - xi.y) / max(1.0 + (a * a - 1.0) * xi.y, 1e-6));
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));

    let h_tangent = vec3<f32>(cos(phi) * sin_theta, sin(phi) * sin_theta, cos_theta);
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.z) < 0.999);
    let tangent = normalize(cross(up, normal));
    let bitangent = cross(normal, tangent);

    return normalize(tangent * h_tangent.x + bitangent * h_tangent.y + normal * h_tangent.z);
}

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let n_dot_h2 = n_dot_h * n_dot_h;
    let denom = n_dot_h2 * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = cubemap_face_dir(params.face_index, in.uv);
    let r = n;
    let v = r;

    if params.roughness <= 0.001 {
        let mirror = max(textureSampleLevel(env_cube, env_sampler, r, 0.0).rgb, vec3<f32>(0.0));
        return vec4<f32>(mirror, 1.0);
    }

    var prefiltered_color = vec3<f32>(0.0);
    var total_weight = 0.0;
    let env_res = max(params.env_resolution, 1.0);
    let sa_texel = 4.0 * PI / (6.0 * env_res * env_res);

    for (var i: u32 = 0u; i < SAMPLE_COUNT; i = i + 1u) {
        let xi = hammersley(i, SAMPLE_COUNT);
        let h = importance_sample_ggx(xi, n, params.roughness);
        let l = normalize(2.0 * dot(v, h) * h - v);

        let n_dot_l = max(dot(n, l), 0.0);
        if n_dot_l > 0.0 {
            let n_dot_h = max(dot(n, h), 0.0);
            let h_dot_v = max(dot(h, v), 0.0);
            let d = distribution_ggx(n_dot_h, params.roughness);
            let pdf = max((d * n_dot_h) / max(4.0 * h_dot_v, 1e-4), 1e-4);
            let sa_sample = 1.0 / (f32(SAMPLE_COUNT) * pdf + 1e-4);
            let mip_level = clamp(0.5 * log2(sa_sample / sa_texel), 0.0, params.max_env_mip);

            let sample_rgb = clamp(
                textureSampleLevel(env_cube, env_sampler, l, mip_level).rgb,
                vec3<f32>(0.0),
                vec3<f32>(32.0)
            );
            prefiltered_color += sample_rgb * n_dot_l;
            total_weight += n_dot_l;
        }
    }

    return vec4<f32>(prefiltered_color / max(total_weight, 1e-5), 1.0);
}
