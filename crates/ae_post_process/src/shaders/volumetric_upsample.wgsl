// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Stage 6 MSAA-Compatible Depth-Weighted Bilateral Volumetric Upsample Pass.
// Composites half-resolution `(inscatter.rgb, transmittance.a)` onto resolved single-sample `Scene TX`
// via hardware blending (`src * One + dst * SrcAlpha`) using single-sample Z-prepass depth.

struct VolumetricUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    cascade_matrices: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    camera_pos_shadow: vec4<f32>,
    sun_dir_density: vec4<f32>,
    sun_color_aniso: vec4<f32>,
    fog_color_dist: vec4<f32>,
    height_godray_steps: vec4<f32>,
    full_half_dims: vec4<f32>,
    flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> vol: VolumetricUniform;
@group(0) @binding(1) var prepass_depth: texture_depth_2d;
@group(0) @binding(2) var vol_half_tex: texture_2d<f32>;

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VertexOut;
    out.clip_position = vec4<f32>(pos[vid], 0.0, 1.0);
    return out;
}

fn linear_view_z(uv: vec2<f32>, depth: f32) -> f32 {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let view_h = vol.proj_inv * ndc;
    return abs(view_h.z / select(view_h.w, 1e-5, abs(view_h.w) < 1e-5));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if vol.flags.x == 0u {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let full_dim = vec2<i32>(max(vol.full_half_dims.xy, vec2<f32>(1.0)));
    let half_dim = vec2<i32>(max(vol.full_half_dims.zw, vec2<f32>(1.0)));
    let full_px = clamp(vec2<i32>(in.clip_position.xy), vec2<i32>(0), full_dim - 1);
    let full_d = textureLoad(prepass_depth, full_px, 0);
    let full_uv = (vec2<f32>(full_px) + 0.5) / vec2<f32>(full_dim);
    let full_z = linear_view_z(full_uv, full_d);
    let full_sky = f32(full_d >= 0.99999);

    let half_coord_f = (vec2<f32>(full_px) + 0.5) * 0.5 - vec2<f32>(0.5);
    let base_half = clamp(vec2<i32>(floor(half_coord_f)), vec2<i32>(0), half_dim - 1);
    let frac = clamp(half_coord_f - vec2<f32>(base_half), vec2<f32>(0.0), vec2<f32>(1.0));

    var accum = vec4<f32>(0.0);
    var w_sum = 0.0;
    var best_sample = textureLoad(vol_half_tex, base_half, 0);
    var best_diff = 1e9;

    for (var dy: i32 = 0; dy <= 1; dy = dy + 1) {
        for (var dx: i32 = 0; dx <= 1; dx = dx + 1) {
            let h_px = clamp(base_half + vec2<i32>(dx, dy), vec2<i32>(0), half_dim - 1);
            let tap_val = textureLoad(vol_half_tex, h_px, 0);
            let h_full_px = clamp(h_px * 2, vec2<i32>(0), full_dim - 1);
            let tap_d = textureLoad(prepass_depth, h_full_px, 0);
            let tap_uv = (vec2<f32>(h_full_px) + 0.5) / vec2<f32>(full_dim);
            let tap_z = linear_view_z(tap_uv, tap_d);
            let tap_sky = f32(tap_d >= 0.99999);

            let rel_depth_diff = abs(full_z - tap_z) / max(full_z, 0.25) + 12.0 * abs(full_sky - tap_sky);
            if rel_depth_diff < best_diff {
                best_diff = rel_depth_diff;
                best_sample = tap_val;
            }

            let bx = select(1.0 - frac.x, frac.x, dx == 1);
            let by = select(1.0 - frac.y, frac.y, dy == 1);
            let w = (bx * by + 1e-4) * exp(-rel_depth_diff * 18.0);
            accum += tap_val * w;
            w_sum += w;
        }
    }

    let result = select(best_sample, accum / w_sum, w_sum > 1e-5);
    return vec4<f32>(max(result.rgb, vec3<f32>(0.0)), clamp(result.a, 0.0, 1.0));
}
