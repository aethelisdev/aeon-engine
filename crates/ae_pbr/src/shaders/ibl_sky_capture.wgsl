// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Renders the physical Sky-Atmosphere LUT radiance into one face of the IBL environment cubemap.
//! Concatenated after `atmosphere_common.wgsl` so IBL reflections match viewport sky 1:1.

struct CubeFaceUniform {
    face_index: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var lut_transmittance: texture_2d<f32>;
@group(0) @binding(2) var lut_sky_view: texture_2d<f32>;
@group(0) @binding(3) var lut_sky_sampler: sampler;
@group(0) @binding(4) var lut_trans_sampler: sampler;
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

    let lut_uv = sky_view_dir_to_lut_uv(dir);
    var color = max(textureSampleLevel(lut_sky_view, lut_sky_sampler, lut_uv, 0.0).rgb, vec3<f32>(0.0));

    // Softly blend lower hemisphere ground bounce for natural dark-side reflections on chrome/metals.
    if dir.y < 0.0 {
        let horiz_uv = sky_view_dir_to_lut_uv(normalize(vec3<f32>(dir.x, 0.03, dir.z)));
        let zenith_uv = sky_view_dir_to_lut_uv(vec3<f32>(0.0, 1.0, 0.0));
        let horizon_rgb = max(textureSampleLevel(lut_sky_view, lut_sky_sampler, horiz_uv, 0.0).rgb, vec3<f32>(0.0));
        let zenith_rgb = max(textureSampleLevel(lut_sky_view, lut_sky_sampler, zenith_uv, 0.0).rgb, vec3<f32>(0.0));
        let ground_bounce = (horizon_rgb * 0.45 + zenith_rgb * 0.35) * vec3<f32>(0.22, 0.24, 0.28);
        let ground_mix = smoothstep(0.0, -0.25, dir.y);
        color = mix(color, ground_bounce, ground_mix);
    }

    // Softened solar aureole and clamped sun core for clean prefilter mip integration without fireflies.
    let trans_uv = transmittance_params_to_lut_uv(CAMERA_RADIUS_KM, clamp(sun_dir.y, -0.25, 1.0));
    let sun_trans = max(textureSampleLevel(lut_transmittance, lut_trans_sampler, trans_uv, 0.0).rgb, vec3<f32>(0.0));
    let raw_sun_dot = dot(dir, sun_dir);
    if raw_sun_dot > 0.7 && dir.y > -0.02 {
        let angular_dist = acos(clamp(raw_sun_dot, -1.0, 1.0));
        let sun_radius = clamp(sky.sun_disc_size, 0.1, 4.0) * 0.022;
        let on_disc = smoothstep(sun_radius * 1.4, sun_radius * 0.7, angular_dist);
        let corona = exp(-angular_dist * (65.0 / max(0.3, sky.sun_disc_size))) * 1.8 * sky.sun_glow_strength;
        let horizon_vis = smoothstep(-0.02, 0.03, dir.y);
        color += (sky.sun_color.rgb * sun_trans) * (10.0 * on_disc + corona) * horizon_vis;
    }

    return vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
}
