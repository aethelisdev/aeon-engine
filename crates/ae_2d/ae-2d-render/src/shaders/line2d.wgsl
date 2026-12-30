// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// 2D planar ribbon shader matching ae_renderer's LineVertex (32 B) ABI and SDF/compositing math.
// Targets depth-less painter-ordered 2D color surfaces (no scene depth fade or shadow cascades).

const LINE_INV_SQRT2: f32 = 0.70710678;

struct CameraUniform {
    view_proj: mat4x4<f32>,
}

struct Line2DUniform {
    // x: texture_scale_u, y: texture_scale_v, z: uv_scroll_u, w: uv_scroll_v
    uv_transform: vec4<f32>,
    // x: elapsed_time, y: edge_softness_px, z: emissive_intensity, w: alpha_cutoff
    render_params: vec4<f32>,
    // x: is_opaque_or_cutout, y: is_cutout, z: is_premultiplied, w: tex_is_premul
    mode_flags: vec4<f32>,
    // Object-to-world transform for GPU-side static LineSpace::Local ribbons.
    model_matrix: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(1) @binding(0) var<uniform> line_u: Line2DUniform;
@group(1) @binding(1) var line_texture: texture_2d<f32>;
@group(1) @binding(2) var line_sampler: sampler;

struct LineVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge: vec2<f32>,
}

struct LineVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
}

@vertex
fn vs_main(v: LineVertexInput) -> LineVertexOutput {
    var out: LineVertexOutput;
    let world_pos = line_u.model_matrix * vec4<f32>(v.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.color = v.color;
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge;
    return out;
}

// Vector-gradient SDF anti-aliasing preserving center brightness on 1-2 px thin ribbons.
fn line2d_sdf_edge_alpha(sdf_edge: vec2<f32>) -> f32 {
    let dist = length(sdf_edge);
    let fw = vec2<f32>(fwidth(sdf_edge.x), fwidth(sdf_edge.y));
    let softness = max(line_u.render_params.y, 0.0);
    let aa = max(length(fw) * LINE_INV_SQRT2 * softness, 1e-4);
    return 1.0 - smoothstep(max(1.0 - 2.0 * aa, 0.0), 1.0, dist);
}

@fragment
fn fs_main(in: LineVertexOutput) -> @location(0) vec4<f32> {
    let scrolled_uv = in.uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
    let sdf_edge_alpha = line2d_sdf_edge_alpha(in.sdf_edge);
    let is_opaque_or_cutout = line_u.mode_flags.x > 0.5;
    let is_cutout = line_u.mode_flags.y > 0.5;
    let base_sample = textureSample(line_texture, line_sampler, scrolled_uv);

    if is_cutout && (base_sample.a * in.color.a * sdf_edge_alpha) < max(line_u.render_params.w, 0.01) {
        discard;
    }

    let emissive = max(line_u.render_params.z, 0.0);
    let base_rgb = base_sample.rgb * in.color.rgb * emissive;
    if is_opaque_or_cutout {
        return vec4<f32>(base_rgb, 1.0);
    }

    let tex_is_premul = line_u.mode_flags.w > 0.5;
    let tex_a_mask = select(base_sample.a, 1.0, tex_is_premul);
    let coverage = clamp(base_sample.a * sdf_edge_alpha, 0.0, 1.0);
    let out_alpha = clamp(in.color.a * coverage, 0.0, 1.0);
    let rgb_factor = select(
        in.color.a * tex_a_mask * sdf_edge_alpha,
        select(coverage, sdf_edge_alpha, tex_is_premul),
        line_u.mode_flags.z > 0.5,
    );
    return vec4<f32>(base_rgb * rgb_factor, out_alpha);
}
