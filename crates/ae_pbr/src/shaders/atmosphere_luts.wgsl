// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(1) @binding(0) var lut_transmittance: texture_2d<f32>;
@group(1) @binding(1) var lut_multi_scatter: texture_2d<f32>;
@group(1) @binding(2) var lut_sampler: sampler;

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

@fragment
fn fs_transmittance(in: VertexOutput) -> @location(0) vec4<f32> {
    let params = lut_uv_to_transmittance_params(in.uv);
    let r = params.x;
    let cos_theta = params.y;
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let ro = vec3<f32>(0.0, r, 0.0);
    let rd = vec3<f32>(sin_theta, cos_theta, 0.0);

    let max_t = ray_sphere_intersect_nearest(ro, rd, ATMOS_TOP_RADIUS_KM);
    if max_t <= 0.0 {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }

    let atmo_mult = max(sky.atmosphere_density, 0.01);
    let ozone_mult = max(sky.ozone_density, 0.0);
    let step_count: u32 = 40u;
    let dt = max_t / f32(step_count);
    var optical_depth = vec3<f32>(0.0);

    for (var i: u32 = 0u; i < step_count; i = i + 1u) {
        let p = ro + rd * ((f32(i) + 0.5) * dt);
        let h = length(p) - PLANET_RADIUS_KM;
        let medium = sample_atmosphere_medium(h, atmo_mult, ozone_mult);
        optical_depth += medium.extinction * dt;
    }

    return vec4<f32>(exp(-optical_depth), 1.0);
}

fn sample_transmittance_at(r_km: f32, cos_zenith: f32) -> vec3<f32> {
    let uv = transmittance_params_to_lut_uv(r_km, cos_zenith);
    return textureSampleLevel(lut_transmittance, lut_sampler, uv, 0.0).rgb;
}

struct MultiScatterRayResult {
    l: vec3<f32>,
    f_ms: vec3<f32>,
}

fn integrate_multi_scatter_ray(
    ro: vec3<f32>,
    rd: vec3<f32>,
    sun_dir: vec3<f32>,
    atmo_mult: f32,
    ozone_mult: f32,
) -> MultiScatterRayResult {
    let t_atmo = ray_sphere_intersect_nearest(ro, rd, ATMOS_TOP_RADIUS_KM);
    let t_ground = ray_sphere_intersect_nearest(ro, rd, PLANET_RADIUS_KM);
    var t_max = t_atmo;
    var hit_ground = false;
    if t_ground >= 0.0 && (t_atmo < 0.0 || t_ground < t_atmo) {
        t_max = t_ground;
        hit_ground = true;
    }
    if t_max <= 0.0 {
        return MultiScatterRayResult(vec3<f32>(0.0), vec3<f32>(0.0));
    }

    let steps: u32 = 20u;
    let dt = t_max / f32(steps);
    let isotropic_phase = 1.0 / (4.0 * ATMOS_PI);
    var l_acc = vec3<f32>(0.0);
    var fms_acc = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);

    for (var i: u32 = 0u; i < steps; i = i + 1u) {
        let p = ro + rd * ((f32(i) + 0.5) * dt);
        let p_len = length(p);
        let up = p / max(p_len, 1e-4);
        let medium = sample_atmosphere_medium(p_len - PLANET_RADIUS_KM, atmo_mult, ozone_mult);
        let step_trans = exp(-medium.extinction * dt);

        let mu_s = dot(up, sun_dir);
        let trans_sun = sample_transmittance_at(p_len, mu_s);
        let ground_shadow = select(1.0, 0.0, ray_sphere_intersect_nearest(p, sun_dir, PLANET_RADIUS_KM) >= 0.0);
        let scattering = medium.rayleigh_scat + vec3<f32>(medium.mie_scat);

        let s_int = (scattering - scattering * step_trans) / max(medium.extinction, vec3<f32>(1e-7));
        let l_step = s_int * (trans_sun * ground_shadow * isotropic_phase);
        l_acc += throughput * l_step;
        fms_acc += throughput * s_int;
        throughput *= step_trans;
    }

    if hit_ground {
        let p_hit = ro + rd * t_max;
        let up_g = normalize(p_hit);
        let n_dot_l = max(dot(up_g, sun_dir), 0.0);
        let trans_g = sample_transmittance_at(PLANET_RADIUS_KM + 0.01, n_dot_l);
        l_acc += throughput * trans_g * SKY_GROUND_ALBEDO * (n_dot_l / ATMOS_PI);
    }

    return MultiScatterRayResult(l_acc, fms_acc);
}

@fragment
fn fs_multi_scatter(in: VertexOutput) -> @location(0) vec4<f32> {
    let cos_sun_zenith = clamp(in.uv.x * 2.0 - 1.0, -1.0, 1.0);
    let sin_sun_zenith = sqrt(max(1.0 - cos_sun_zenith * cos_sun_zenith, 0.0));
    let sun_dir = vec3<f32>(sin_sun_zenith, cos_sun_zenith, 0.0);
    let altitude_km = clamp(in.uv.y, 0.01, 0.99) * (ATMOS_TOP_RADIUS_KM - PLANET_RADIUS_KM);
    let ro = vec3<f32>(0.0, PLANET_RADIUS_KM + altitude_km, 0.0);

    let atmo_mult = max(sky.atmosphere_density, 0.01);
    let ozone_mult = max(sky.ozone_density, 0.0);

    var l_2nd = vec3<f32>(0.0);
    var f_ms = vec3<f32>(0.0);
    let dir_count: u32 = 64u;
    let golden_angle = 2.39996323;

    for (var idx: u32 = 0u; idx < dir_count; idx = idx + 1u) {
        let z = 1.0 - (2.0 * (f32(idx) + 0.5)) / f32(dir_count);
        let r_xy = sqrt(max(1.0 - z * z, 0.0));
        let phi = f32(idx) * golden_angle;
        let rd = vec3<f32>(r_xy * cos(phi), z, r_xy * sin(phi));

        let res = integrate_multi_scatter_ray(ro, rd, sun_dir, atmo_mult, ozone_mult);
        let weight = 1.0 / f32(dir_count);
        l_2nd += res.l * weight;
        f_ms += res.f_ms * weight;
    }

    let psi = l_2nd / max(vec3<f32>(1.0) - f_ms, vec3<f32>(0.05));
    return vec4<f32>(max(psi, vec3<f32>(0.0)), 1.0);
}

@fragment
fn fs_sky_view(in: VertexOutput) -> @location(0) vec4<f32> {
    let rd = lut_uv_to_sky_view_dir(in.uv);
    let sun_dir = normalize(sky.sun_direction.xyz);
    let ro = vec3<f32>(0.0, CAMERA_RADIUS_KM, 0.0);
    let max_t = ray_atmosphere_max_t(ro, rd);
    if max_t <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let atmo_mult = max(sky.atmosphere_density, 0.01);
    let ozone_mult = max(sky.ozone_density, 0.0);
    let cos_theta = dot(rd, sun_dir);
    let phase_r = rayleigh_phase(cos_theta);
    let glow_mult = clamp(sky.sun_glow_strength, 0.0, 4.0);
    let phase_m = cornette_shanks_mie_phase(MIE_PHASE_G, cos_theta) * glow_mult;

    let steps: u32 = 32u;
    var lum = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);
    var t_prev = 0.0;

    for (var i: u32 = 0u; i < steps; i = i + 1u) {
        let frac = (f32(i) + 0.5) / f32(steps);
        // Non-linear step distribution packs extra samples along dense low-altitude Mie layer.
        let t_next = max_t * frac * frac;
        let t_mid = 0.5 * (t_prev + t_next);
        let dt = t_next - t_prev;
        t_prev = t_next;

        let p = ro + rd * t_mid;
        let p_len = length(p);
        let up = p / max(p_len, 1e-4);
        let height_km = p_len - PLANET_RADIUS_KM;
        let medium = sample_atmosphere_medium(height_km, atmo_mult, ozone_mult);
        let step_trans = exp(-medium.extinction * dt);

        let mu_s = dot(up, sun_dir);
        let trans_sun = sample_transmittance_at(p_len, mu_s);
        let planet_hit = ray_sphere_intersect_nearest(p, sun_dir, PLANET_RADIUS_KM);
        let sun_vis = select(1.0, 0.0, planet_hit >= 0.0);

        let ms_uv = vec2<f32>(
            clamp(mu_s * 0.5 + 0.5, 0.0, 1.0),
            clamp(height_km / (ATMOS_TOP_RADIUS_KM - PLANET_RADIUS_KM), 0.0, 1.0),
        );
        let ms_psi = textureSampleLevel(lut_multi_scatter, lut_sampler, ms_uv, 0.0).rgb;

        let scat_sun = medium.rayleigh_scat * phase_r + vec3<f32>(medium.mie_scat * phase_m);
        let total_scat = medium.rayleigh_scat + vec3<f32>(medium.mie_scat);
        let s_light = scat_sun * (trans_sun * sun_vis) + total_scat * ms_psi;

        let s_int = (s_light - s_light * step_trans) / max(medium.extinction, vec3<f32>(1e-7));
        lum += throughput * s_int;
        throughput *= step_trans;
    }

    let t_ground = ray_sphere_intersect_nearest(ro, rd, PLANET_RADIUS_KM);
    if t_ground >= 0.0 {
        let p_hit = ro + rd * t_ground;
        let up_g = normalize(p_hit);
        let n_dot_l = max(dot(up_g, sun_dir), 0.0);
        let trans_g = sample_transmittance_at(PLANET_RADIUS_KM + 0.01, n_dot_l);
        let ms_g = textureSampleLevel(
            lut_multi_scatter,
            lut_sampler,
            vec2<f32>(clamp(n_dot_l * 0.5 + 0.5, 0.0, 1.0), 0.02),
            0.0,
        ).rgb;
        // Cool atmospheric lower-hemisphere bounce preserving muted steel-indigo below horizon.
        let earth_bounce = SKY_GROUND_ALBEDO * (trans_g * (n_dot_l / ATMOS_PI) * 0.65 + ms_g * 1.15 + vec3<f32>(0.05, 0.065, 0.10));
        lum += throughput * earth_bounce;
    }

    // Multiply by solar spectrum and optional artistic tint (`zenith_color.rgb` = 1.0 at Earth default).
    let sky_tint = max(sky.zenith_color.rgb, vec3<f32>(0.0));
    let sun_rgb = max(sky.sun_color.rgb, vec3<f32>(0.0)) * SKY_SOLAR_ILLUMINANCE;
    let final_sky = lum * sun_rgb * sky_tint;
    return vec4<f32>(max(final_sky, vec3<f32>(0.0)), 1.0);
}
