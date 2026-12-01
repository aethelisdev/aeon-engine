// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Physical Hillaire Sky-Atmosphere Viewer, Optical Solar Disc & Procedural Tropospheric Clouds.
//!
//! Concatenated after `atmosphere_common.wgsl`; samples precomputed `lut_transmittance`
//! and `lut_sky_view` for `0.0 ms` atmospheric scattering parity with IBL captures.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    position: vec4<f32>,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(1) @binding(0) var<uniform> sky: SkyUniform;
@group(1) @binding(1) var lut_transmittance: texture_2d<f32>;
@group(1) @binding(2) var lut_sky_view: texture_2d<f32>;
@group(1) @binding(3) var lut_sky_sampler: sampler;
@group(1) @binding(4) var lut_trans_sampler: sampler;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) view_direction: vec3<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) in_vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32((in_vertex_index & 1u) << 2u);
    let y = f32((in_vertex_index & 2u) << 1u);
    let pos_ndc = vec4<f32>(x - 1.0, 1.0 - y, 1.0, 1.0);
    out.clip_position = pos_ndc;

    var view_rot_inv = camera.view_inv;
    view_rot_inv[3][0] = 0.0;
    view_rot_inv[3][1] = 0.0;
    view_rot_inv[3][2] = 0.0;

    let unprojected = camera.proj_inv * pos_ndc;
    out.view_direction = (view_rot_inv * vec4<f32>(unprojected.xyz, 0.0)).xyz;
    return out;
}

fn sample_sky_view(dir: vec3<f32>) -> vec3<f32> {
    let uv = sky_view_dir_to_lut_uv(dir);
    return max(textureSampleLevel(lut_sky_view, lut_sky_sampler, uv, 0.0).rgb, vec3<f32>(0.0));
}

fn sample_sun_transmittance(sun_dir: vec3<f32>) -> vec3<f32> {
    let uv = transmittance_params_to_lut_uv(CAMERA_RADIUS_KM, clamp(sun_dir.y, -0.25, 1.0));
    return max(textureSampleLevel(lut_transmittance, lut_trans_sampler, uv, 0.0).rgb, vec3<f32>(0.0));
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031 + vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return mix(
        mix(hash12(i), hash12(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash12(i + vec2<f32>(0.0, 1.0)), hash12(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

fn fbm_octaves(p: vec2<f32>, octaves: u32) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var pos = p;
    let rot = mat2x2<f32>(0.80, 0.60, -0.60, 0.80);
    for (var i = 0u; i < octaves; i++) {
        v += a * value_noise(pos);
        pos = rot * pos * 2.02 + vec2<f32>(1.7, 9.2);
        a *= 0.5;
    }
    return v;
}

fn sample_clouds_animated(p: vec2<f32>, evolution_phase: vec2<f32>, is_high: bool) -> f32 {
    if !is_high {
        return fbm_octaves(p + evolution_phase, 3u);
    }
    let warp_x = fbm_octaves(p + evolution_phase, 3u);
    let warp_y = fbm_octaves(p + vec2<f32>(4.3, 1.7) - evolution_phase, 3u);
    return fbm_octaves(p + vec2<f32>(warp_x, warp_y) * 0.14, 5u);
}

struct CloudResult {
    color: vec3<f32>,
    alpha: f32,
    density: f32,
}

fn render_procedural_clouds(
    dir: vec3<f32>,
    sun_dir: vec3<f32>,
    sun_transmittance: vec3<f32>,
    zenith_sky: vec3<f32>,
    horizon_sky: vec3<f32>,
    is_high: bool,
) -> CloudResult {
    var cr: CloudResult;
    cr.color = vec3<f32>(0.0);
    cr.alpha = 0.0;
    cr.density = 0.0;

    if dir.y <= 0.015 || sky.cloud_coverage <= 0.01 {
        return cr;
    }

    let altitude_norm = clamp(sky.cloud_altitude / 1500.0, 0.25, 4.0);
    let dome_dist = 1.0 / (dir.y + 0.10 * (1.0 - dir.y));
    let world_pos = (dir.xz * dome_dist) * altitude_norm;

    let wind_rate = sky.cloud_speed * 0.08;
    let wind = vec2<f32>(sky.time * wind_rate, sky.time * wind_rate * 0.35);
    let evo_rate = sky.cloud_evolution * 0.06;
    let evolution_phase = vec2<f32>(sin(sky.time * evo_rate * 0.7), cos(sky.time * evo_rate * 0.5)) * 0.25;
    let uv = (world_pos + vec2<f32>(123.45, 678.90)) * 1.50 + wind;

    let cluster_octaves = select(2u, 4u, is_high);
    let cluster = fbm_octaves(uv * 0.40 + evolution_phase * 0.40, cluster_octaves);
    let cluster_mask = smoothstep(0.28, 0.70, cluster);

    let detail = sample_clouds_animated(uv * 1.15, evolution_phase, is_high);
    let raw_cloud = detail * (cluster_mask * 0.65 + 0.35);

    let coverage_threshold = 1.0 - clamp(sky.cloud_coverage, 0.0, 1.0);
    let threshold = coverage_threshold * 0.65;
    let d = smoothstep(threshold - 0.06, threshold + 0.24, raw_cloud);
    let density = d * (1.0 + d * 1.8) * sky.cloud_density;

    if density <= 0.0005 {
        return cr;
    }

    var direct_sun_illum = 0.5;
    var silver_lining = 0.0;
    if is_high {
        let sun_step = sun_dir.xz * 0.12;
        let sun_sample_val = sample_clouds_animated((uv + sun_step) * 1.15, evolution_phase, true)
            * (cluster_mask * 0.65 + 0.35);
        let sun_d = smoothstep(threshold - 0.06, threshold + 0.24, sun_sample_val);
        let sun_density = sun_d * (1.0 + sun_d * 1.8) * sky.cloud_density;

        let sun_slope = clamp(0.5 + (raw_cloud - sun_sample_val) * 3.0, 0.15, 1.0);
        let sun_transmission = exp(-sun_density * 1.4);
        let powder_sugar = 1.0 - exp(-density * 2.4);
        direct_sun_illum = clamp(sun_slope * sun_transmission * powder_sugar, 0.0, 1.0);

        let cos_theta = max(0.0, dot(dir, sun_dir));
        silver_lining = pow(cos_theta, 16.0) * exp(-density * 1.3) * density * 0.75;
    } else {
        direct_sun_illum = clamp(1.0 - exp(-density * 2.0), 0.0, 1.0);
    }

    // Physical sunlit tops driven by multiple-scattered daylight white vs cool sky-lit cloud bellies.
    let tint = max(sky.zenith_color.rgb, vec3<f32>(0.0));
    let beam_white = mix(sun_transmittance, vec3<f32>(dot(sun_transmittance, vec3<f32>(0.333))), 0.55);
    let sun_beam = sky.sun_color.rgb * beam_white * 2.6 * max(sun_dir.y * 0.25 + 0.75, 0.0);
    let sky_ambient = (zenith_sky * 0.65 + horizon_sky * 0.35 + vec3<f32>(0.10, 0.14, 0.20) * tint);
    let lit_cloud = sky_ambient * 0.78 + sun_beam * (0.32 + 1.10 * direct_sun_illum + silver_lining * 0.55);

    let horizon_fade = smoothstep(0.015, 0.16, dir.y);
    let alpha = (1.0 - exp(-density * 2.5)) * horizon_fade * 0.92;
    let aerial_mix = mix(lit_cloud, horizon_sky, (1.0 - horizon_fade) * 0.45);

    cr.color = aerial_mix;
    cr.alpha = alpha;
    cr.density = density * horizon_fade;
    return cr;
}

fn calculate_solar_disc(dir: vec3<f32>, sun_dir: vec3<f32>, sun_transmittance: vec3<f32>) -> vec3<f32> {
    let sun_dot = dot(dir, sun_dir);
    if sun_dot <= 0.8 {
        return vec3<f32>(0.0);
    }
    let angular_dist = acos(clamp(sun_dot, -1.0, 1.0));
    let sun_radius = clamp(sky.sun_disc_size, 0.1, 4.0) * 0.010;
    let r_rel = clamp(angular_dist / max(1e-5, sun_radius), 0.0, 1.0);
    let on_disc = smoothstep(sun_radius * 1.06, sun_radius * 0.92, angular_dist);
    let mu = sqrt(max(0.0, 1.0 - r_rel * r_rel));
    let limb_darkening = 1.0 - 0.55 * (1.0 - mu);

    let corona = exp(-angular_dist * (95.0 / max(0.3, sky.sun_disc_size))) * 1.4 * sky.sun_glow_strength;
    let disc_radiance = sky.sun_color.rgb * sun_transmittance * (sky.sun_color.w * 0.28);
    let visibility = smoothstep(-0.02, 0.02, dir.y);
    return (disc_radiance * (limb_darkening * on_disc) + sun_transmittance * corona) * visibility;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.view_direction);
    let sun_dir = normalize(sky.sun_direction.xyz);
    let sun_trans = sample_sun_transmittance(sun_dir);
    let base_sky = sample_sky_view(dir);

    let solar = calculate_solar_disc(dir, sun_dir, sun_trans);
    if sky.sky_quality_mode == 0u {
        return vec4<f32>(base_sky + solar, 1.0);
    }

    let is_high = sky.sky_quality_mode >= 2u;
    let zenith_sky = sample_sky_view(vec3<f32>(0.0, 1.0, 0.0));
    let horiz_dir = normalize(vec3<f32>(dir.x, 0.03, dir.z));
    let horizon_sky = sample_sky_view(horiz_dir);
    let clouds = render_procedural_clouds(dir, sun_dir, sun_trans, zenith_sky, horizon_sky, is_high);

    let disc_vis = 1.0 - smoothstep(0.08, 0.70, clouds.alpha);
    let forward_scatter = (sky.sun_color.rgb * sun_trans * 0.45)
        * pow(max(dot(dir, sun_dir), 0.0), 64.0)
        * clouds.alpha
        * exp(-clouds.density * 0.65);

    let final_rgb = mix(base_sky + solar * disc_vis, clouds.color + forward_scatter, clouds.alpha);
    return vec4<f32>(max(final_rgb, vec3<f32>(0.0)), 1.0);
}
