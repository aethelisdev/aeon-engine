// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// 1x Depth + Octahedral Normal + Roughness Z-Prepass shader for Opaque and Cutout LineRenderer
// ribbons. Matches ae_pbr/src/shaders/prepass.wgsl encoding byte-for-byte so GTAO, SSR, Hi-Z
// occlusion, Volumetric Fog, and Z-prepass depth-fade include opaque/cutout ribbons accurately.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    camera_pos: vec4<f32>,
}

struct LinePrepassUniform {
    uv_transform: vec4<f32>,
    uv1_transform: vec4<f32>,
    render_params: vec4<f32>,
    mode_flags: vec4<f32>,
    pass_flags: vec4<f32>,
    model_matrix: mat4x4<f32>,
    normal_matrix: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;

@group(1) @binding(0) var<uniform> line_u: LinePrepassUniform;
@group(1) @binding(1) var line_texture: texture_2d<f32>;
@group(1) @binding(2) var line_sampler: sampler;

struct PrepassVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge: vec2<f32>,
}

struct PrepassLightingInput {
    @location(4) normal: vec4<f32>,
    @location(5) tangent: vec4<f32>,
}

struct PrepassUnlitOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
    @location(3) vertex_alpha: f32,
}

struct PrepassLitOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
    @location(3) vertex_alpha: f32,
}

fn prepass_safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq < 1e-10 {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}

fn prepass_oct_sign_not_zero(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, v.x >= 0.0), select(-1.0, 1.0, v.y >= 0.0));
}

fn prepass_oct_encode(n: vec3<f32>) -> vec2<f32> {
    let l1 = abs(n.x) + abs(n.y) + abs(n.z);
    var p = n.xy / max(l1, 1e-6);
    if n.z < 0.0 {
        p = (1.0 - abs(p.yx)) * prepass_oct_sign_not_zero(p);
    }
    return p;
}

@vertex
fn vs_line_prepass_unlit(v: PrepassVertexInput) -> PrepassUnlitOut {
    var out: PrepassUnlitOut;
    let world_pos = (line_u.model_matrix * vec4<f32>(v.position, 1.0)).xyz;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge;
    out.vertex_alpha = v.color.a;
    return out;
}

@vertex
fn vs_line_prepass_lit(v: PrepassVertexInput, l: PrepassLightingInput) -> PrepassLitOut {
    var out: PrepassLitOut;
    let world_pos = (line_u.model_matrix * vec4<f32>(v.position, 1.0)).xyz;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    let n_ws = (line_u.normal_matrix * vec4<f32>(l.normal.xyz, 0.0)).xyz;
    out.world_normal = prepass_safe_normalize(n_ws, vec3<f32>(0.0, 0.0, 1.0));
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge;
    out.vertex_alpha = v.color.a;
    return out;
}

fn prepass_sdf_edge_alpha(sdf_edge: vec2<f32>) -> f32 {
    let dist = length(sdf_edge);
    let fw = vec2<f32>(fwidth(sdf_edge.x), fwidth(sdf_edge.y));
    let softness = max(line_u.render_params.y, 0.0);
    let aa = max(length(fw) * 0.70710678 * softness, 1e-4);
    return 1.0 - smoothstep(max(1.0 - 2.0 * aa, 0.0), 1.0, dist);
}

@fragment
fn fs_line_prepass_opaque_unlit(in: PrepassUnlitOut) -> @location(0) vec4<f32> {
    let n = prepass_safe_normalize(
        cross(dpdx(in.world_pos), dpdy(in.world_pos)),
        vec3<f32>(0.0, 0.0, 1.0),
    );
    return vec4<f32>(prepass_oct_encode(n), 1.0, 1.0);
}

@fragment
fn fs_line_prepass_opaque_lit(
    in: PrepassLitOut,
    @builtin(front_facing) is_front: bool,
) -> @location(0) vec4<f32> {
    let flip = select(-1.0, 1.0, is_front);
    let n = prepass_safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 0.0, 1.0));
    let roughness = clamp(select(0.55, line_u.pass_flags.w, line_u.pass_flags.w > 0.0), 0.04, 1.0);
    return vec4<f32>(prepass_oct_encode(n), roughness, 1.0);
}

@fragment
fn fs_line_prepass_cutout_unlit(in: PrepassUnlitOut) -> @location(0) vec4<f32> {
    let scrolled_uv =
        in.uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
    let tex_alpha = textureSample(line_texture, line_sampler, scrolled_uv).a;
    let edge_alpha = prepass_sdf_edge_alpha(in.sdf_edge);
    let cutoff = max(line_u.mode_flags.x, 0.01);
    if (tex_alpha * in.vertex_alpha * edge_alpha) < cutoff {
        discard;
    }
    let n = prepass_safe_normalize(
        cross(dpdx(in.world_pos), dpdy(in.world_pos)),
        vec3<f32>(0.0, 0.0, 1.0),
    );
    return vec4<f32>(prepass_oct_encode(n), 1.0, 1.0);
}

@fragment
fn fs_line_prepass_cutout_lit(
    in: PrepassLitOut,
    @builtin(front_facing) is_front: bool,
) -> @location(0) vec4<f32> {
    let scrolled_uv =
        in.uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
    let tex_alpha = textureSample(line_texture, line_sampler, scrolled_uv).a;
    let edge_alpha = prepass_sdf_edge_alpha(in.sdf_edge);
    let cutoff = max(line_u.mode_flags.x, 0.01);
    if (tex_alpha * in.vertex_alpha * edge_alpha) < cutoff {
        discard;
    }
    let flip = select(-1.0, 1.0, is_front);
    let n = prepass_safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 0.0, 1.0));
    let roughness = clamp(select(0.55, line_u.pass_flags.w, line_u.pass_flags.w > 0.0), 0.04, 1.0);
    return vec4<f32>(prepass_oct_encode(n), roughness, 1.0);
}
