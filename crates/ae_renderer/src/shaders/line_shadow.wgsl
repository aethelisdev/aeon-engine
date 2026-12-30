// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Depth-only and alpha-tested cutout ShadowDepth shader for LineRenderer ribbons.
// Matches ae_pbr::ShadowSystem light_space_bgl_vs at @group(0).

struct CascadeUniform {
    matrix: mat4x4<f32>,
}

struct LineShadowUniform {
    // x: texture_scale_u, y: texture_scale_v, z: uv_scroll_u, w: uv_scroll_v
    uv_transform: vec4<f32>,
    // x: uv1_scale_u, y: uv1_scale_v, z: uv1_scroll_u, w: uv1_scroll_v
    uv1_transform: vec4<f32>,
    // x: elapsed_time, y: edge_softness_px, z: depth_fade_distance, w: emissive_intensity
    render_params: vec4<f32>,
    // x: alpha_cutoff, y: is_premultiplied, z: tex_is_premul, w: receive_shadows
    mode_flags: vec4<f32>,
    // x: is_opaque_or_cutout, y: is_cutout, z: has_pbr_material, w: prepass_roughness
    pass_flags: vec4<f32>,
    // x: probe_enabled (0|1), y: probe_intensity_override (-1 = global, >=0 = explicit)
    probe_params: vec4<f32>,
    // Object-to-world transform for GPU-side static LineSpace::Local ribbons.
    model_matrix: mat4x4<f32>,
    // Inverse-transpose upper 3x3 padded to mat4x4 (layout parity with LineDrawUniform).
    normal_matrix: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> cascade: CascadeUniform;

@group(1) @binding(0) var<uniform> line_u: LineShadowUniform;
@group(1) @binding(1) var line_texture: texture_2d<f32>;
@group(1) @binding(2) var line_sampler: sampler;
@group(1) @binding(3) var line_uv1_texture: texture_2d<f32>;
@group(1) @binding(4) var line_uv1_sampler: sampler;

struct LineShadowVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge: vec2<f32>,
}

struct LineShadowUv1Input {
    @location(6) uv1: vec2<f32>,
}

struct LineShadowCutoutOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) sdf_edge: vec2<f32>,
    @location(2) vertex_alpha: f32,
    @location(3) uv1: vec2<f32>,
}

@vertex
fn vs_line_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    let world_pos = line_u.model_matrix * vec4<f32>(position, 1.0);
    return cascade.matrix * world_pos;
}

@vertex
fn vs_line_shadow_cutout(v: LineShadowVertexInput, u1: LineShadowUv1Input) -> LineShadowCutoutOutput {
    var out: LineShadowCutoutOutput;
    let world_pos = line_u.model_matrix * vec4<f32>(v.position, 1.0);
    out.clip_position = cascade.matrix * world_pos;
    out.uv = v.uv;
    out.uv1 = u1.uv1;
    out.sdf_edge = v.sdf_edge;
    out.vertex_alpha = v.color.a;
    return out;
}

@fragment
fn fs_line_shadow_cutout(in: LineShadowCutoutOutput) {
    let scrolled_uv = in.uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
    let scrolled_uv1 = in.uv1 * line_u.uv1_transform.xy + line_u.uv1_transform.zw * line_u.render_params.x;
    let tex_alpha = textureSample(line_texture, line_sampler, scrolled_uv).a;
    let uv1_alpha = textureSample(line_uv1_texture, line_uv1_sampler, scrolled_uv1).a;
    let dist = length(in.sdf_edge);
    let fw = vec2<f32>(fwidth(in.sdf_edge.x), fwidth(in.sdf_edge.y));
    let softness = max(line_u.render_params.y, 0.0);
    let aa = max(length(fw) * 0.70710678 * softness, 1e-4);
    let edge_alpha = 1.0 - smoothstep(max(1.0 - 2.0 * aa, 0.0), 1.0, dist);
    let cutoff = max(line_u.mode_flags.x, 0.01);
    if (tex_alpha * uv1_alpha * in.vertex_alpha * edge_alpha) < cutoff {
        discard;
    }
}
