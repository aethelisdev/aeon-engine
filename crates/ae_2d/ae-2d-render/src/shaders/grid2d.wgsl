// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct Grid2DUniform {
    inv_view_proj: mat4x4<f32>,
    grid_scale: f32,
    _pad: vec3<f32>,
}

@group(0) @binding(0)
var<uniform> grid: Grid2DUniform;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_xy: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    let x = select(-1.0, 3.0, vid == 1u);
    let y = select(-1.0, 3.0, vid == 2u);
    let world_h = grid.inv_view_proj * vec4<f32>(x, y, 0.0, 1.0);
    let w = select(1.0, world_h.w, abs(world_h.w) > 1e-6);

    var out: VertexOutput;
    out.clip_position = vec4<f32>(x, y, 0.0, 1.0);
    out.world_xy = world_h.xy / w;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let scale = max(grid.grid_scale, 0.05);
    let coord = in.world_xy / scale;
    let deriv1 = max(fwidth(coord), vec2<f32>(0.00001, 0.00001));

    // Minor unit lines with anti-aliasing and Moire LOD fade.
    let grid1 = abs(fract(coord - 0.5) - 0.5) / deriv1;
    let line1 = min(grid1.x, grid1.y);
    let raw_alpha1 = 1.0 - clamp(line1, 0.0, 1.0);
    let lod1 = clamp(1.0 - max(deriv1.x, deriv1.y) * 8.0, 0.0, 1.0);
    let minor_alpha = raw_alpha1 * lod1 * 0.20;

    // Major 10x structural lines.
    let coord10 = coord * 0.1;
    let deriv10 = max(fwidth(coord10), vec2<f32>(0.00001, 0.00001));
    let grid10 = abs(fract(coord10 - 0.5) - 0.5) / deriv10;
    let line10 = min(grid10.x, grid10.y);
    let raw_alpha10 = 1.0 - clamp(line10, 0.0, 1.0);
    let lod10 = clamp(1.0 - max(deriv10.x, deriv10.y) * 4.0, 0.0, 1.0);
    let major_alpha = raw_alpha10 * lod10 * 0.38;

    // Screen-space 1px origin axes (X axis at y=0, Y axis at x=0).
    let world_deriv = deriv1 * scale;
    let x_axis_alpha = (1.0 - clamp(abs(in.world_xy.y) / world_deriv.y, 0.0, 1.0)) * 0.70;
    let y_axis_alpha = (1.0 - clamp(abs(in.world_xy.x) / world_deriv.x, 0.0, 1.0)) * 0.70;

    var color = vec3<f32>(0.42, 0.45, 0.50);
    var combined_alpha = minor_alpha;

    if (major_alpha > combined_alpha) {
        let t = clamp((major_alpha - combined_alpha) / max(major_alpha, 0.001), 0.0, 1.0);
        color = mix(color, vec3<f32>(0.58, 0.62, 0.68), t);
        combined_alpha = major_alpha;
    }

    if (x_axis_alpha > combined_alpha) {
        let t = clamp((x_axis_alpha - combined_alpha) / max(x_axis_alpha, 0.001), 0.0, 1.0);
        color = mix(color, vec3<f32>(0.84, 0.34, 0.36), t);
        combined_alpha = x_axis_alpha;
    }

    if (y_axis_alpha > combined_alpha) {
        let t = clamp((y_axis_alpha - combined_alpha) / max(y_axis_alpha, 0.001), 0.0, 1.0);
        color = mix(color, vec3<f32>(0.34, 0.76, 0.44), t);
        combined_alpha = y_axis_alpha;
    }

    if (combined_alpha <= 0.005) {
        discard;
    }

    return vec4<f32>(color, combined_alpha);
}
