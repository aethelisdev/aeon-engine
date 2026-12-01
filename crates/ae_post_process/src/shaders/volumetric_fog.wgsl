// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Stage 6 Half-Resolution Volumetric Fog & CSM-Shadowed God Rays Compute Pass.
// Integrates height-attenuated Beer-Lambert extinction and Henyey-Greenstein sunlight scattering.

const PI: f32 = 3.14159265359;

struct VolumetricUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    cascade_matrices: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    camera_pos_shadow: vec4<f32>,   // xyz: camera_pos, w: shadow_bias
    sun_dir_density: vec4<f32>,     // xyz: sun_dir, w: volumetric_density
    sun_color_aniso: vec4<f32>,     // xyz: sun_color, w: hg_anisotropy
    fog_color_dist: vec4<f32>,      // xyz: fog_color, w: max_fog_distance
    height_godray_steps: vec4<f32>, // x: height_falloff, y: base_height, z: god_rays_intensity, w: steps
    full_half_dims: vec4<f32>,      // x: full_w, y: full_h, z: half_w, w: half_h
    flags: vec4<u32>,               // x: enabled, y: shadow_enabled, z: cascade_count, w: reserved
}

@group(0) @binding(0) var<uniform> vol: VolumetricUniform;
@group(0) @binding(1) var prepass_depth: texture_depth_2d;
@group(0) @binding(2) var shadow_map: texture_depth_2d_array;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(0) @binding(4) var dst_vol: texture_storage_2d<rgba16float, write>;

fn interleaved_gradient_noise(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

fn reconstruct_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let view_h = vol.proj_inv * ndc;
    let view_p = view_h.xyz / select(view_h.w, 1e-5, abs(view_h.w) < 1e-5);
    return (vol.view_inv * vec4<f32>(view_p, 1.0)).xyz;
}

fn henyey_greenstein_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-3);
    return (1.0 - g2) / (4.0 * PI * denom * sqrt(denom));
}

fn resolve_cascade(cam_dist: f32) -> i32 {
    let count = i32(vol.flags.z);
    if count > 0 && cam_dist < vol.cascade_splits.x {
        return 0;
    } else if count > 1 && cam_dist < vol.cascade_splits.y {
        return 1;
    } else if count > 2 && cam_dist < vol.cascade_splits.z {
        return 2;
    }
    return max(count - 1, 0);
}

fn sample_volumetric_shadow(world_pos: vec3<f32>, cam_dist: f32) -> f32 {
    if vol.flags.y == 0u || cam_dist > vol.cascade_splits.w {
        return 1.0;
    }
    let cascade_idx = resolve_cascade(cam_dist);
    let light_space_pos = vol.cascade_matrices[cascade_idx] * vec4<f32>(world_pos, 1.0);
    let proj_coords = light_space_pos.xyz / max(abs(light_space_pos.w), 1e-5);
    let uv = vec2<f32>(proj_coords.x * 0.5 + 0.5, proj_coords.y * -0.5 + 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj_coords.z < 0.0 || proj_coords.z > 1.0 {
        return 1.0;
    }
    let cascade_bias_mult = array<f32, 4>(1.0, 2.0, 4.0, 8.0);
    let bias = vol.camera_pos_shadow.w * cascade_bias_mult[cascade_idx];
    return textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv,
        cascade_idx,
        proj_coords.z - bias,
    );
}

@compute @workgroup_size(8, 8, 1)
fn cs_volumetric_fog(@builtin(global_invocation_id) gid: vec3<u32>) {
    let half_dim = vec2<u32>(textureDimensions(dst_vol));
    if gid.x >= half_dim.x || gid.y >= half_dim.y {
        return;
    }
    let half_coord = vec2<i32>(gid.xy);
    if vol.flags.x == 0u || vol.sun_dir_density.w <= 1e-6 {
        textureStore(dst_vol, half_coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let full_dim = vec2<i32>(max(vol.full_half_dims.xy, vec2<f32>(1.0)));
    let px_full = clamp(half_coord * 2, vec2<i32>(0), full_dim - 1);
    let d = textureLoad(prepass_depth, px_full, 0);
    let uv = (vec2<f32>(px_full) + 0.5) / vec2<f32>(full_dim);

    let is_sky = d >= 0.99999;
    let cam_pos = vol.camera_pos_shadow.xyz;
    let world_end = reconstruct_world_pos(uv, min(d, 0.9999));
    let ray_raw = world_end - cam_pos;
    let raw_len = length(ray_raw);
    if raw_len < 1e-4 {
        textureStore(dst_vol, half_coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let ray_dir = ray_raw / raw_len;
    let max_march = clamp(vol.fog_color_dist.w, 10.0, 220.0);
    let march_dist = select(min(raw_len, max_march), max_march, is_sky);

    let steps = clamp(u32(vol.height_godray_steps.w), 8u, 48u);
    let dt = march_dist / f32(steps);
    let jitter = interleaved_gradient_noise(vec2<f32>(gid.xy));

    let base_density = clamp(vol.sun_dir_density.w, 0.0, 0.25);
    let falloff = max(vol.height_godray_steps.x, 0.001);
    let base_h = vol.height_godray_steps.y;
    let god_rays = clamp(vol.height_godray_steps.z, 0.0, 4.0);
    let sun_dir = vol.sun_dir_density.xyz;
    let phase = henyey_greenstein_phase(dot(ray_dir, sun_dir), clamp(vol.sun_color_aniso.w, -0.85, 0.85));
    // Physically normalized Mie forward solar scattering + horizon air-light (sky dome already
    // holds atmospheric LUT extinction so sky pixels only receive shadowed light shafts).
    let sun_scatter_base = vol.sun_color_aniso.rgb * (god_rays * 0.22 * phase);
    let ambient_scatter = select(vol.fog_color_dist.rgb * 0.35, vec3<f32>(0.0), is_sky);

    var accum_inscatter = vec3<f32>(0.0);
    var transmittance = 1.0;

    for (var i: u32 = 0u; i < steps; i = i + 1u) {
        let t = (f32(i) + jitter) * dt;
        let sample_pos = cam_pos + ray_dir * t;
        let h_above = max(sample_pos.y - base_h, 0.0);
        let local_density = base_density * exp(-clamp(falloff * h_above, 0.0, 32.0));
        if local_density <= 1e-6 {
            continue;
        }

        let vis = sample_volumetric_shadow(sample_pos, t);
        let step_trans = exp(-local_density * dt);
        let step_radiance = ambient_scatter + sun_scatter_base * vis;
        let sky_shaft_atten = select(1.0, 0.35 * vis, is_sky);
        let step_inscatter = step_radiance * (1.0 - step_trans) * sky_shaft_atten;

        accum_inscatter += transmittance * step_inscatter;
        if !is_sky {
            transmittance *= step_trans;
            if transmittance < 0.08 {
                transmittance = 0.08;
                break;
            }
        }
    }

    textureStore(
        dst_vol,
        half_coord,
        vec4<f32>(max(accum_inscatter, vec3<f32>(0.0)), clamp(transmittance, 0.08, 1.0)),
    );
}
