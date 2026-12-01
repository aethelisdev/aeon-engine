// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Stage 5 Hierarchical-Z Screen Space Reflections (SSR) compute pass & roughness-aware bilateral resolve.
// Traces rays through Forward-Z MIN Hi-Z depth pyramid, refines intersections, and samples
// previous-frame un-tonemapped HDR scene (`prev_hdr_scene`) using `prev_view_proj` reprojection
// for zero read/write barrier conflicts on WebGPU.

struct ScreenSpaceUniform {
    view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    camera_pos_hiz: vec4<f32>,
    viewport_inv: vec4<f32>,
    gtao_params: vec4<f32>,
    ssr_params: vec4<f32>, // x: max_roughness, y: max_steps, z: thickness, w: intensity
    flags: vec4<u32>,      // x: gtao_enabled, y: ssr_enabled, z: hiz_mip_count, w: has_prev_hdr
}

@group(0) @binding(0) var<uniform> params: ScreenSpaceUniform;
@group(0) @binding(1) var hiz_tex: texture_2d<f32>;
@group(0) @binding(2) var prepass_normal: texture_2d<f32>;
@group(0) @binding(3) var src_hdr_tex: texture_2d<f32>;
@group(0) @binding(4) var linear_sampler: sampler;
@group(0) @binding(5) var dst_ssr: texture_storage_2d<rgba16float, write>;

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

fn reconstruct_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let view_h = params.proj_inv * ndc;
    return view_h.xyz / select(view_h.w, 1e-5, abs(view_h.w) < 1e-5);
}

fn reconstruct_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let view_p = reconstruct_view_pos(uv, depth);
    return (params.view_inv * vec4<f32>(view_p, 1.0)).xyz;
}

fn linear_view_depth(uv: vec2<f32>, depth: f32) -> f32 {
    return abs(reconstruct_view_pos(uv, depth).z);
}

fn screen_edge_fade(uv: vec2<f32>) -> f32 {
    let d_edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    return smoothstep(0.0, 0.08, d_edge);
}

fn clip_ray_t_max(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    var t_max = 1.0;
    if abs(dir.x) > 1e-6 {
        let tx = select((0.0 - origin.x) / dir.x, (1.0 - origin.x) / dir.x, dir.x > 0.0);
        t_max = min(t_max, max(tx, 0.0));
    }
    if abs(dir.y) > 1e-6 {
        let ty = select((0.0 - origin.y) / dir.y, (1.0 - origin.y) / dir.y, dir.y > 0.0);
        t_max = min(t_max, max(ty, 0.0));
    }
    if abs(dir.z) > 1e-6 {
        let tz = select((0.0 - origin.z) / dir.z, (1.0 - origin.z) / dir.z, dir.z > 0.0);
        t_max = min(t_max, max(tz, 0.0));
    }
    return t_max;
}

@compute @workgroup_size(8, 8, 1)
fn cs_ssr_trace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim_u = vec2<u32>(textureDimensions(dst_ssr));
    if gid.x >= dim_u.x || gid.y >= dim_u.y {
        return;
    }
    let coord = vec2<i32>(gid.xy);
    if params.flags.y == 0u || params.flags.w == 0u {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let nr = textureLoad(prepass_normal, coord, 0);
    if nr.w < 0.5 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let roughness = nr.z;
    let max_roughness = clamp(params.ssr_params.x, 0.04, 1.0);
    if roughness > max_roughness {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let depth0 = textureLoad(hiz_tex, coord, 0).r;
    if depth0 >= 0.99999 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let uv0 = (vec2<f32>(coord) + 0.5) * params.viewport_inv.zw;
    let world_pos = reconstruct_world_pos(uv0, depth0);
    let n_world = oct_decode(nr.xy);
    let v_world = safe_normalize(params.camera_pos_hiz.xyz - world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let r_world = reflect(-v_world, n_world);

    let cam_dist = distance(params.camera_pos_hiz.xyz, world_pos);
    let ray_origin_world = world_pos + n_world * max(0.015, cam_dist * 0.004);
    let clip0 = params.view_proj * vec4<f32>(ray_origin_world, 1.0);
    let d_clip = params.view_proj * vec4<f32>(r_world, 0.0);

    var max_world_dist = 160.0;
    if d_clip.w < -1e-6 {
        max_world_dist = min(max_world_dist, max((clip0.w - 0.08) / (-d_clip.w), 0.0));
    }
    if max_world_dist <= 0.01 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let clip1 = clip0 + d_clip * max_world_dist;
    let ndc0 = clip0.xyz / max(abs(clip0.w), 1e-5);
    let ndc1 = clip1.xyz / max(abs(clip1.w), 1e-5);
    let uvz0 = vec3<f32>(ndc0.x * 0.5 + 0.5, 0.5 - ndc0.y * 0.5, ndc0.z);
    let uvz1 = vec3<f32>(ndc1.x * 0.5 + 0.5, 0.5 - ndc1.y * 0.5, ndc1.z);
    let ray_uvz = uvz1 - uvz0;

    let uv_len = length(ray_uvz.xy * params.viewport_inv.xy);
    if uv_len < 1.0 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let t_max = clip_ray_t_max(uvz0, ray_uvz);
    let one_px_t = 1.0 / max(uv_len, 1.0);
    var t = min(one_px_t * 1.5, t_max);
    var prev_t = t;

    let max_steps = clamp(u32(params.ssr_params.y), 8u, 96u);
    let top_mip = clamp(i32(params.flags.z) - 1, 0, 5);
    let dim_i = vec2<i32>(dim_u);
    var mip: i32 = 0;
    var hit_found = false;
    var hit_t = 0.0;

    for (var step_idx: u32 = 0u; step_idx < max_steps; step_idx = step_idx + 1u) {
        if t > t_max {
            break;
        }
        let pos = uvz0 + ray_uvz * t;
        if pos.x < 0.0 || pos.x > 1.0 || pos.y < 0.0 || pos.y > 1.0 || pos.z <= 0.0 || pos.z >= 0.99999 {
            break;
        }

        let mip_dim = vec2<f32>(textureDimensions(hiz_tex, mip));
        let mip_max = vec2<i32>(mip_dim) - 1;
        let cell = floor(pos.xy * mip_dim);
        let cell_coord = clamp(vec2<i32>(cell), vec2<i32>(0), mip_max);
        let hiz_d = textureLoad(hiz_tex, cell_coord, mip).r;

        if pos.z < hiz_d {
            let bound = (cell + select(vec2<f32>(0.0), vec2<f32>(1.0), ray_uvz.xy >= vec2<f32>(0.0))) / mip_dim;
            let tx = select(1e9, (bound.x - pos.x) / ray_uvz.x, abs(ray_uvz.x) > 1e-6);
            let ty = select(1e9, (bound.y - pos.y) / ray_uvz.y, abs(ray_uvz.y) > 1e-6);
            let min_xy_dt = 0.25 / max(max(mip_dim.x, mip_dim.y) * max(abs(ray_uvz.x), abs(ray_uvz.y)), 1e-4);
            let dt = min(max(min(tx, ty), 0.0) + min_xy_dt, max(one_px_t * exp2(f32(mip)), 0.002));

            let crosses_inside_cell = mip > 0 && ray_uvz.z > 0.0 && (pos.z + ray_uvz.z * dt) >= hiz_d;
            if crosses_inside_cell {
                mip = mip - 1;
            } else {
                prev_t = t;
                t = t + dt;
                mip = min(mip + 1, top_mip);
            }
        } else if mip > 0 {
            mip = mip - 1;
        } else {
            if hiz_d < 0.99999 {
                let ray_z = linear_view_depth(pos.xy, pos.z);
                let surf_z = linear_view_depth(pos.xy, hiz_d);
                let thickness = max(params.ssr_params.z, surf_z * 0.05);
                if (ray_z - surf_z) <= thickness {
                    hit_found = true;
                    hit_t = t;
                    break;
                }
            }
            prev_t = t;
            t = t + one_px_t;
        }
    }

    if !hit_found {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    // Binary refinement inside mip 0 for crisp sub-pixel reflection contact.
    var lo = prev_t;
    var hi = hit_t;
    for (var ref_i: u32 = 0u; ref_i < 4u; ref_i = ref_i + 1u) {
        let mid = 0.5 * (lo + hi);
        let mpos = uvz0 + ray_uvz * mid;
        let mpx = clamp(vec2<i32>(mpos.xy * params.viewport_inv.xy), vec2<i32>(0), dim_i - 1);
        let md = textureLoad(hiz_tex, mpx, 0).r;
        if mpos.z >= md {
            hi = mid;
        } else {
            lo = mid;
        }
    }

    let hit_uvz = uvz0 + ray_uvz * hi;
    let hit_px = clamp(vec2<i32>(hit_uvz.xy * params.viewport_inv.xy), vec2<i32>(0), dim_i - 1);
    let hit_scene_d = textureLoad(hiz_tex, hit_px, 0).r;
    if hit_scene_d >= 0.99999 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let hit_nr = textureLoad(prepass_normal, hit_px, 0);
    if hit_nr.w < 0.5 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    // Reproject hit world coordinate into previous frame's linear HDR buffer via `prev_view_proj`.
    let hit_world = reconstruct_world_pos(hit_uvz.xy, hit_scene_d);
    let prev_clip = params.prev_view_proj * vec4<f32>(hit_world, 1.0);
    if prev_clip.w <= 0.001 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }
    let prev_ndc = prev_clip.xyz / prev_clip.w;
    let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
    if prev_uv.x <= 0.0 || prev_uv.x >= 1.0 || prev_uv.y <= 0.0 || prev_uv.y >= 1.0 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let reflected_hdr = clamp(
        textureSampleLevel(src_hdr_tex, linear_sampler, prev_uv, 0.0).rgb,
        vec3<f32>(0.0),
        vec3<f32>(64.0),
    );
    let edge_w = min(screen_edge_fade(hit_uvz.xy), screen_edge_fade(prev_uv));
    let rough_w = 1.0 - smoothstep(max_roughness * 0.65, max_roughness, roughness);
    let back_ray_w = smoothstep(-0.75, -0.15, dot(r_world, v_world));
    let confidence = clamp(edge_w * rough_w * back_ray_w, 0.0, 1.0);

    textureStore(dst_ssr, coord, vec4<f32>(reflected_hdr, confidence));
}

@compute @workgroup_size(8, 8, 1)
fn cs_ssr_resolve(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim_u = vec2<u32>(textureDimensions(dst_ssr));
    if gid.x >= dim_u.x || gid.y >= dim_u.y {
        return;
    }
    let coord = vec2<i32>(gid.xy);
    if params.flags.y == 0u || params.flags.w == 0u {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let center_nr = textureLoad(prepass_normal, coord, 0);
    if center_nr.w < 0.5 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let center_ssr = textureLoad(src_hdr_tex, coord, 0);
    let roughness = center_nr.z;
    if roughness <= 0.06 {
        textureStore(dst_ssr, coord, center_ssr);
        return;
    }

    let dim_i = vec2<i32>(dim_u);
    let center_d = textureLoad(hiz_tex, coord, 0).r;
    if center_d >= 0.99999 {
        textureStore(dst_ssr, coord, vec4<f32>(0.0));
        return;
    }

    let center_uv = (vec2<f32>(coord) + 0.5) * params.viewport_inv.zw;
    let center_z = linear_view_depth(center_uv, center_d);
    let center_n = oct_decode(center_nr.xy);
    let blur_spread = clamp((roughness - 0.06) / 0.35, 0.0, 1.0);

    var accum = center_ssr * 1.0;
    var w_sum = 1.0;

    for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
        for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
            if dx == 0 && dy == 0 {
                continue;
            }
            let tap = clamp(coord + vec2<i32>(dx, dy), vec2<i32>(0), dim_i - 1);
            let tap_nr = textureLoad(prepass_normal, tap, 0);
            if tap_nr.w < 0.5 {
                continue;
            }
            let tap_d = textureLoad(hiz_tex, tap, 0).r;
            let tap_uv = (vec2<f32>(tap) + 0.5) * params.viewport_inv.zw;
            let tap_z = linear_view_depth(tap_uv, tap_d);
            let tap_n = oct_decode(tap_nr.xy);

            let depth_diff = abs(center_z - tap_z) / max(center_z * 0.04, 0.02);
            let depth_w = exp(-depth_diff * depth_diff * 4.0);
            let normal_w = pow(max(dot(center_n, tap_n), 0.0), 12.0);
            let w = blur_spread * 0.75 * depth_w * normal_w;

            accum += textureLoad(src_hdr_tex, tap, 0) * w;
            w_sum += w;
        }
    }

    textureStore(dst_ssr, coord, accum / max(w_sum, 1e-5));
}
