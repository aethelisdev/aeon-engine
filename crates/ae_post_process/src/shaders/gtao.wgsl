// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Ground Truth Ambient Occlusion (Jimenez et al. 2016) compute & bilateral denoise pass.
// Reads single-sample Hi-Z mip 0 depth + octahedral world normal and outputs smooth visibility [0, 1].

const PI: f32 = 3.14159265359;
const PI_HALF: f32 = 1.57079632679;

struct ScreenSpaceUniform {
    view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    camera_pos_hiz: vec4<f32>,
    viewport_inv: vec4<f32>,
    gtao_params: vec4<f32>, // x: radius, y: intensity, z: steps, w: reserved
    ssr_params: vec4<f32>,  // x: max_roughness, y: max_steps, z: thickness, w: intensity
    flags: vec4<u32>,       // x: gtao_enabled, y: ssr_enabled, z: hiz_mip_count, w: has_prev_hdr
}

@group(0) @binding(0) var<uniform> params: ScreenSpaceUniform;
@group(0) @binding(1) var hiz_tex: texture_2d<f32>;
@group(0) @binding(2) var prepass_normal: texture_2d<f32>;
@group(0) @binding(3) var ao_raw_tex: texture_2d<f32>;
@group(0) @binding(4) var dst_ao: texture_storage_2d<rgba8unorm, write>;

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq < 1e-10 {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}

fn oct_sign_not_zero(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, v.x >= 0.0), select(-1.0, 1.0, v.y >= 0.0));
}

fn oct_decode(p: vec2<f32>) -> vec3<f32> {
    var n = vec3<f32>(p.x, p.y, 1.0 - abs(p.x) - abs(p.y));
    if n.z < 0.0 {
        let unfolded = (1.0 - abs(n.yx)) * oct_sign_not_zero(n.xy);
        n = vec3<f32>(unfolded.x, unfolded.y, n.z);
    }
    return safe_normalize(n, vec3<f32>(0.0, 1.0, 0.0));
}

fn world_to_view_dir(v_world: vec3<f32>) -> vec3<f32> {
    return safe_normalize(
        vec3<f32>(
            dot(params.view_inv[0].xyz, v_world),
            dot(params.view_inv[1].xyz, v_world),
            dot(params.view_inv[2].xyz, v_world),
        ),
        vec3<f32>(0.0, 0.0, 1.0),
    );
}

fn reconstruct_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let view_h = params.proj_inv * ndc;
    return view_h.xyz / select(view_h.w, 1e-5, abs(view_h.w) < 1e-5);
}

fn interleaved_gradient_noise(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

fn integrate_arc_pos(h: f32, n: f32) -> f32 {
    return 0.25 * (-cos(2.0 * h - n) + cos(n) + 2.0 * h * sin(n));
}

fn integrate_arc_neg(h: f32, n: f32) -> f32 {
    return 0.25 * (-cos(2.0 * h + n) + cos(n) - 2.0 * h * sin(n));
}

fn evaluate_horizon_step(
    center_view: vec3<f32>,
    view_dir: vec3<f32>,
    uv_tap: vec2<f32>,
    world_radius: f32,
    inv_radius: f32,
    cos_floor: f32,
    dim_i: vec2<i32>,
) -> f32 {
    if uv_tap.x < 0.0 || uv_tap.x > 1.0 || uv_tap.y < 0.0 || uv_tap.y > 1.0 {
        return cos_floor;
    }
    let tap_px = clamp(vec2<i32>(uv_tap * params.viewport_inv.xy), vec2<i32>(0), dim_i - 1);
    let tap_depth = textureLoad(hiz_tex, tap_px, 0).r;
    if tap_depth >= 0.99999 {
        return cos_floor;
    }
    let tap_view = reconstruct_view_pos(uv_tap, tap_depth);
    let horizon = tap_view - center_view;
    let dist_sq = dot(horizon, horizon);
    if dist_sq < 1e-7 {
        return cos_floor;
    }
    let dist = sqrt(dist_sq);
    if dist > world_radius {
        return cos_floor;
    }
    let cos_h = dot(horizon / dist, view_dir);
    let falloff = clamp((world_radius - dist) * inv_radius * 2.0, 0.0, 1.0);
    return mix(cos_floor, cos_h, falloff);
}

@compute @workgroup_size(8, 8, 1)
fn cs_gtao(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim_u = vec2<u32>(textureDimensions(dst_ao));
    if gid.x >= dim_u.x || gid.y >= dim_u.y {
        return;
    }
    let coord = vec2<i32>(gid.xy);
    let nr = textureLoad(prepass_normal, coord, 0);
    if nr.w < 0.5 || params.flags.x == 0u {
        textureStore(dst_ao, coord, vec4<f32>(1.0));
        return;
    }

    let depth = textureLoad(hiz_tex, coord, 0).r;
    if depth >= 0.99999 {
        textureStore(dst_ao, coord, vec4<f32>(1.0));
        return;
    }

    let dim_i = vec2<i32>(dim_u);
    let uv = (vec2<f32>(coord) + 0.5) * params.viewport_inv.zw;
    let center_view = reconstruct_view_pos(uv, depth);
    let view_dir = safe_normalize(-center_view, vec3<f32>(0.0, 0.0, 1.0));
    let view_n = world_to_view_dir(oct_decode(nr.xy));

    let world_radius = clamp(params.gtao_params.x, 0.05, 8.0);
    let inv_radius = 1.0 / world_radius;
    let center_world = (params.view_inv * vec4<f32>(center_view, 1.0)).xyz;
    let radius_clip = params.view_proj * vec4<f32>(center_world + params.view_inv[0].xyz * world_radius, 1.0);
    let radius_ndc = radius_clip.xy / max(abs(radius_clip.w), 1e-4);
    let radius_uv_est = vec2<f32>(radius_ndc.x * 0.5 + 0.5, 0.5 - radius_ndc.y * 0.5);
    let screen_radius_uv = clamp(length(radius_uv_est - uv), params.viewport_inv.zw.x * 3.0, 0.16);
    let aspect = params.viewport_inv.x * params.viewport_inv.w;

    let steps_per_side = clamp(u32(params.gtao_params.z) / 2u, 2u, 8u);
    let slice_count = 2u;
    let noise_a = interleaved_gradient_noise(vec2<f32>(coord));
    let noise_step = interleaved_gradient_noise(vec2<f32>(coord) + vec2<f32>(17.0, 31.0));

    var visibility = 0.0;
    for (var s: u32 = 0u; s < slice_count; s = s + 1u) {
        let angle = (noise_a + f32(s) / f32(slice_count)) * PI;
        let omega = vec2<f32>(cos(angle), sin(angle));
        let uv_dir = vec2<f32>(omega.x / max(aspect, 0.01), omega.y) * screen_radius_uv;

        let slice_dir_view = safe_normalize(vec3<f32>(omega.x, -omega.y, 0.0), vec3<f32>(1.0, 0.0, 0.0));
        let ortho_dir = safe_normalize(slice_dir_view - view_dir * dot(slice_dir_view, view_dir), slice_dir_view);
        let plane_n = safe_normalize(cross(slice_dir_view, view_dir), vec3<f32>(0.0, 1.0, 0.0));
        let proj_n = view_n - plane_n * dot(view_n, plane_n);
        let proj_n_len = length(proj_n);
        if proj_n_len < 1e-4 {
            visibility += 1.0;
            continue;
        }
        let cos_n = clamp(dot(proj_n / proj_n_len, view_dir), -1.0, 1.0);
        let n_angle = sign(dot(proj_n, ortho_dir)) * acos(cos_n);

        var max_cos_pos = cos(clamp(n_angle + PI_HALF, 0.0, PI));
        var max_cos_neg = cos(clamp(PI_HALF - n_angle, 0.0, PI));

        for (var step_i: u32 = 0u; step_i < steps_per_side; step_i = step_i + 1u) {
            let t_norm = (f32(step_i) + 0.2 + 0.75 * noise_step) / f32(steps_per_side);
            let step_offset = uv_dir * (t_norm * t_norm);
            max_cos_pos = max(
                max_cos_pos,
                evaluate_horizon_step(center_view, view_dir, uv + step_offset, world_radius, inv_radius, max_cos_pos, dim_i),
            );
            max_cos_neg = max(
                max_cos_neg,
                evaluate_horizon_step(center_view, view_dir, uv - step_offset, world_radius, inv_radius, max_cos_neg, dim_i),
            );
        }

        let h1 = min(acos(clamp(max_cos_pos, -1.0, 1.0)), clamp(n_angle + PI_HALF, 0.0, PI));
        let h2 = min(acos(clamp(max_cos_neg, -1.0, 1.0)), clamp(PI_HALF - n_angle, 0.0, PI));
        let slice_vis = proj_n_len * (integrate_arc_pos(h1, n_angle) + integrate_arc_neg(h2, n_angle));
        visibility += max(slice_vis, 0.0);
    }

    let raw_vis = clamp(visibility / f32(slice_count), 0.0, 1.0);
    textureStore(dst_ao, coord, vec4<f32>(raw_vis, raw_vis, raw_vis, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn cs_gtao_denoise(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim_u = vec2<u32>(textureDimensions(dst_ao));
    if gid.x >= dim_u.x || gid.y >= dim_u.y {
        return;
    }
    let coord = vec2<i32>(gid.xy);
    let center_nr = textureLoad(prepass_normal, coord, 0);
    if center_nr.w < 0.5 || params.flags.x == 0u {
        textureStore(dst_ao, coord, vec4<f32>(1.0));
        return;
    }

    let dim_i = vec2<i32>(dim_u);
    let center_d = textureLoad(hiz_tex, coord, 0).r;
    if center_d >= 0.99999 {
        textureStore(dst_ao, coord, vec4<f32>(1.0));
        return;
    }

    let center_uv = (vec2<f32>(coord) + 0.5) * params.viewport_inv.zw;
    let center_z = abs(reconstruct_view_pos(center_uv, center_d).z);
    let center_n = oct_decode(center_nr.xy);

    var ao_sum = 0.0;
    var w_sum = 0.0;

    for (var dy: i32 = -2; dy <= 2; dy = dy + 1) {
        for (var dx: i32 = -2; dx <= 2; dx = dx + 1) {
            let tap = clamp(coord + vec2<i32>(dx, dy), vec2<i32>(0), dim_i - 1);
            let tap_nr = textureLoad(prepass_normal, tap, 0);
            if tap_nr.w < 0.5 {
                continue;
            }
            let tap_d = textureLoad(hiz_tex, tap, 0).r;
            let tap_uv = (vec2<f32>(tap) + 0.5) * params.viewport_inv.zw;
            let tap_z = abs(reconstruct_view_pos(tap_uv, tap_d).z);
            let tap_n = oct_decode(tap_nr.xy);

            let spatial_w = exp(-f32(dx * dx + dy * dy) * 0.22);
            let depth_diff = abs(center_z - tap_z) / max(center_z * 0.04, 0.02);
            let depth_w = exp(-depth_diff * depth_diff * 4.0);
            let normal_w = pow(max(dot(center_n, tap_n), 0.0), 8.0);
            let w = spatial_w * depth_w * normal_w;

            ao_sum += textureLoad(ao_raw_tex, tap, 0).r * w;
            w_sum += w;
        }
    }

    let fallback = textureLoad(ao_raw_tex, coord, 0).r;
    let final_ao = clamp(select(fallback, ao_sum / max(w_sum, 1e-5), w_sum > 1e-5), 0.0, 1.0);
    textureStore(dst_ao, coord, vec4<f32>(final_ao, final_ao, final_ao, 1.0));
}
