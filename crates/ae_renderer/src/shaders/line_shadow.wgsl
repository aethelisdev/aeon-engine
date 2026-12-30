// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Depth-only and alpha-tested cutout ShadowDepth shader for LineRenderer ribbons.
// Matches ae_pbr::ShadowSystem light_space_bgl_vs at @group(0).

const LINE_SHADOW_SDF_PACK_SCALE: f32 = 2.0;
const LINE_SHADOW_INV_SQRT2: f32 = 0.70710678;

struct CascadeUniform {
    matrix: mat4x4<f32>,
}

struct LineShadowUniform {
    // x: texture_scale_u, y: texture_scale_v, z: uv_scroll_u, w: uv_scroll_v
    uv_transform: vec4<f32>,
    // x: elapsed_time, y: edge_softness_px, z: depth_fade_distance, w: emissive_intensity
    render_params: vec4<f32>,
    // x: alpha_cutoff, y: is_premultiplied, z: tex_is_premul, w: receive_shadows
    mode_flags: vec4<f32>,
    // x: is_opaque_or_cutout, y: is_cutout, z: has_pbr_material, w: reserved
    pass_flags: vec4<f32>,
}

@group(0) @binding(0) var<uniform> cascade: CascadeUniform;

@group(1) @binding(0) var<uniform> line_u: LineShadowUniform;
@group(1) @binding(1) var line_texture: texture_2d<f32>;
@group(1) @binding(2) var line_sampler: sampler;

struct LineShadowVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge_packed: vec2<f32>,
}

struct LineShadowCutoutOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) sdf_edge: vec2<f32>,
    @location(2) vertex_alpha: f32,
}

@vertex
fn vs_line_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return cascade.matrix * vec4<f32>(position, 1.0);
}

@vertex
fn vs_line_shadow_cutout(v: LineShadowVertexInput) -> LineShadowCutoutOutput {
    var out: LineShadowCutoutOutput;
    out.clip_position = cascade.matrix * vec4<f32>(v.position, 1.0);
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge_packed * LINE_SHADOW_SDF_PACK_SCALE;
    out.vertex_alpha = v.color.a;
    return out;
}

@fragment
fn fs_line_shadow_cutout(in: LineShadowCutoutOutput) {
    let scrolled_uv = in.uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
    let dist = length(in.sdf_edge);
    let fw = vec2<f32>(fwidth(in.sdf_edge.x), fwidth(in.sdf_edge.y));
    let aa = max(length(fw) * LINE_SHADOW_INV_SQRT2 * max(line_u.render_params.y, 0.0), 1e-4);
    let edge_alpha = 1.0 - smoothstep(max(1.0 - 2.0 * aa, 0.0), 1.0, dist);
    let tex_alpha = textureSample(line_texture, line_sampler, scrolled_uv).a;
    let alpha = tex_alpha * in.vertex_alpha * edge_alpha;
    if alpha < line_u.mode_flags.x {
        discard;
    }
}
