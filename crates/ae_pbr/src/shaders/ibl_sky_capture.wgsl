// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Renders the procedural atmospheric sky (`SkyUniform`) into one face of the environment cubemap.

struct SkyUniform {
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    horizon_color: vec4<f32>,
    zenith_color: vec4<f32>,
    atmosphere_density: f32,
    ozone_density: f32,
    sun_disc_size: f32,
    sun_glow_strength: f32,
    cloud_coverage: f32,
    cloud_density: f32,
    cloud_speed: f32,
    cloud_evolution: f32,
    cloud_altitude: f32,
    cloud_thickness: f32,
    time: f32,
    sky_quality_mode: u32,
}

struct CubeFaceUniform {
    face_index: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(1) @binding(0) var<uniform> face: CubeFaceUniform;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32((vid & 1u) << 2u);
    let y = f32((vid & 2u) << 1u);
    out.clip_position = vec4<f32>(x - 1.0, 1.0 - y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5, y * 0.5);
    return out;
}

fn cubemap_face_dir(face_idx: u32, uv: vec2<f32>) -> vec3<f32> {
    let a = uv.x * 2.0 - 1.0;
    let b = 1.0 - uv.y * 2.0;
    switch face_idx {
        case 0u: { return normalize(vec3<f32>( 1.0,  b,   -a)); }
        case 1u: { return normalize(vec3<f32>(-1.0,  b,    a)); }
        case 2u: { return normalize(vec3<f32>( a,    1.0, -b)); }
        case 3u: { return normalize(vec3<f32>( a,   -1.0,  b)); }
        case 4u: { return normalize(vec3<f32>( a,    b,    1.0)); }
        default: { return normalize(vec3<f32>(-a,    b,   -1.0)); }
    }
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = cubemap_face_dir(face.face_index, in.uv);
    let sun_dir = normalize(sky.sun_direction.xyz);

    let altitude = max(0.0, dir.y);
    let sun_angle = max(0.0, sun_dir.y);
    let sun_dot = max(0.0, dot(dir, sun_dir));

    let horizon_factor = pow(1.0 - altitude, 4.8);
    var base_sky = mix(sky.zenith_color.rgb, sky.horizon_color.rgb, horizon_factor);

    let sunset_factor = 1.0 - clamp(sun_angle * 3.5, 0.0, 1.0);
    let sunset_tint = vec3<f32>(1.0, 0.38, 0.10);
    let ozone_twilight_tint = vec3<f32>(0.20, 0.28, 0.75) * sky.ozone_density;
    let twilight_boost = pow(sunset_factor, 2.0) * (1.0 - horizon_factor) * 0.45;
    base_sky = mix(base_sky, base_sky * ozone_twilight_tint + base_sky, twilight_boost);

    let rayleigh_phase = 0.75 * (1.0 + sun_dot * sun_dot);
    let sun_warmth = pow(sun_dot, 5.0) * 0.12 * horizon_factor;
    let warm_tone = mix(vec3<f32>(1.0, 0.94, 0.82), sunset_tint, sunset_factor);
    base_sky = mix(base_sky, base_sky * warm_tone, sun_warmth * sky.atmosphere_density);

    let horizon_blend = smoothstep(-0.08, 0.04, dir.y);
    let haze_intensity = pow(1.0 - altitude, 8.0) * 0.28 * sky.atmosphere_density * horizon_blend;
    let haze_color = mix(sky.horizon_color.rgb, sunset_tint, sunset_factor);
    base_sky = mix(base_sky, haze_color, haze_intensity * rayleigh_phase);

    // Lower hemisphere warm-tinted ground bounce reflection.
    let ground_factor = smoothstep(0.0, -0.30, dir.y);
    let ground_tone = sky.horizon_color.rgb * 0.45;
    base_sky = mix(base_sky, ground_tone, ground_factor);

    // Softened solar aureole and capped disc radiance to prevent prefilter fireflies.
    let raw_sun_dot = dot(dir, sun_dir);
    if raw_sun_dot > -0.1 {
        let angular_dist = acos(clamp(raw_sun_dot, -1.0, 1.0));
        let sun_radius = sky.sun_disc_size * 0.025;
        let on_disc = smoothstep(sun_radius * 1.4, sun_radius * 0.8, angular_dist);
        let core_tint = mix(vec3<f32>(1.0, 0.98, 0.94), sunset_tint, sunset_factor);
        let inner_corona = exp(-angular_dist * (60.0 / max(0.3, sky.sun_disc_size))) * 2.5;
        let g = 0.86;
        let denom = 1.0 + g * g - 2.0 * g * max(0.0, raw_sun_dot);
        let hg_wide = (1.0 - g * g) / max(1e-4, denom * sqrt(denom));
        let glare = (inner_corona + hg_wide * 0.0008 * sky.atmosphere_density) * sky.sun_glow_strength * horizon_blend;
        let clamped_disc = core_tint * (12.0 * on_disc) * horizon_blend * step(0.0, dir.y);
        base_sky += clamped_disc + mix(vec3<f32>(1.0, 0.96, 0.88), sunset_tint, sunset_factor) * glare;
    }

    return vec4<f32>(max(base_sky, vec3<f32>(0.0)), 1.0);
}
