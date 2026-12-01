// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

const ATMOS_PI: f32 = 3.14159265359;
const PLANET_RADIUS_KM: f32 = 6360.0;
const ATMOS_TOP_RADIUS_KM: f32 = 6460.0;
const CAMERA_ALTITUDE_KM: f32 = 0.2;
const CAMERA_RADIUS_KM: f32 = PLANET_RADIUS_KM + CAMERA_ALTITUDE_KM;

// Earth sea-level scattering/absorption cross sections in km^-1 (Hillaire 2020 / Bruneton Table 1).
const RAYLEIGH_SCATTER_KM: vec3<f32> = vec3<f32>(5.802e-3, 13.558e-3, 33.1e-3);
const RAYLEIGH_SCALE_HEIGHT_KM: f32 = 8.0;
const MIE_SCATTER_KM: f32 = 0.95e-3;
const MIE_EXTINCTION_KM: f32 = 1.08e-3;
const MIE_SCALE_HEIGHT_KM: f32 = 1.2;
const MIE_PHASE_G: f32 = 0.84;
const OZONE_ABSORP_KM: vec3<f32> = vec3<f32>(0.850e-3, 2.350e-3, 0.085e-3);
const SKY_GROUND_ALBEDO: vec3<f32> = vec3<f32>(0.065, 0.105, 0.195);
const SKY_SOLAR_ILLUMINANCE: f32 = 7.4;

struct SkyUniform {
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    horizon_color: vec4<f32>, // rgb: fog/horizon scatter match
    zenith_color: vec4<f32>,  // rgb: normalized environment tint ([1,1,1] = natural Earth)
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

struct MediumSample {
    rayleigh_scat: vec3<f32>,
    mie_scat: f32,
    extinction: vec3<f32>,
}

fn ray_sphere_intersect_nearest(ro: vec3<f32>, rd: vec3<f32>, radius: f32) -> f32 {
    let b = dot(ro, rd);
    let c = dot(ro, ro) - radius * radius;
    if c > 0.0 && b > 0.0 {
        return -1.0;
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return -1.0;
    }
    let sqrt_d = sqrt(disc);
    let t_near = -b - sqrt_d;
    if t_near >= 0.0 {
        return t_near;
    }
    return -b + sqrt_d;
}

fn ray_atmosphere_max_t(ro: vec3<f32>, rd: vec3<f32>) -> f32 {
    let t_atmo = ray_sphere_intersect_nearest(ro, rd, ATMOS_TOP_RADIUS_KM);
    if t_atmo < 0.0 {
        return -1.0;
    }
    let t_ground = ray_sphere_intersect_nearest(ro, rd, PLANET_RADIUS_KM);
    if t_ground >= 0.0 {
        return min(t_atmo, t_ground);
    }
    return t_atmo;
}

fn sample_atmosphere_medium(height_km: f32, atmo_mult: f32, ozone_mult: f32) -> MediumSample {
    let h = max(height_km, 0.0);
    let rho_r = exp(-h / RAYLEIGH_SCALE_HEIGHT_KM);
    let rho_m = exp(-h / MIE_SCALE_HEIGHT_KM);
    let rho_o = max(0.0, 1.0 - abs(h - 25.0) / 15.0);

    let r_scat = RAYLEIGH_SCATTER_KM * (rho_r * atmo_mult);
    let m_scat = MIE_SCATTER_KM * (rho_m * atmo_mult);
    let m_ext = MIE_EXTINCTION_KM * (rho_m * atmo_mult);
    let o_abs = OZONE_ABSORP_KM * (rho_o * ozone_mult);

    var m: MediumSample;
    m.rayleigh_scat = r_scat;
    m.mie_scat = m_scat;
    m.extinction = r_scat + vec3<f32>(m_ext) + o_abs;
    return m;
}

fn rayleigh_phase(cos_theta: f32) -> f32 {
    return (3.0 / (16.0 * ATMOS_PI)) * (1.0 + cos_theta * cos_theta);
}

fn cornette_shanks_mie_phase(g: f32, cos_theta: f32) -> f32 {
    let g2 = g * g;
    let num = 3.0 * (1.0 - g2) * (1.0 + cos_theta * cos_theta);
    let denom = 2.0 * (2.0 + g2) * pow(max(1.0 + g2 - 2.0 * g * cos_theta, 1e-4), 1.5);
    return num / (4.0 * ATMOS_PI * denom);
}

// Bruneton / Hillaire (2020) Transmittance LUT parameterization.
fn transmittance_params_to_lut_uv(r_km: f32, cos_theta: f32) -> vec2<f32> {
    let safe_r = clamp(r_km, PLANET_RADIUS_KM + 0.001, ATMOS_TOP_RADIUS_KM - 0.001);
    let h = sqrt(ATMOS_TOP_RADIUS_KM * ATMOS_TOP_RADIUS_KM - PLANET_RADIUS_KM * PLANET_RADIUS_KM);
    let rho = sqrt(max(safe_r * safe_r - PLANET_RADIUS_KM * PLANET_RADIUS_KM, 0.0));
    let discriminant = safe_r * safe_r * (cos_theta * cos_theta - 1.0)
        + ATMOS_TOP_RADIUS_KM * ATMOS_TOP_RADIUS_KM;
    let d = max(0.0, -safe_r * cos_theta + sqrt(max(discriminant, 0.0)));
    let d_min = ATMOS_TOP_RADIUS_KM - safe_r;
    let d_max = rho + h;
    let u = clamp((d - d_min) / max(d_max - d_min, 1e-4), 0.0, 1.0);
    let v = clamp(rho / max(h, 1e-4), 0.0, 1.0);
    return vec2<f32>(u, v);
}

fn lut_uv_to_transmittance_params(uv: vec2<f32>) -> vec2<f32> {
    let h = sqrt(ATMOS_TOP_RADIUS_KM * ATMOS_TOP_RADIUS_KM - PLANET_RADIUS_KM * PLANET_RADIUS_KM);
    let rho = h * clamp(uv.y, 0.0, 1.0);
    let r = sqrt(rho * rho + PLANET_RADIUS_KM * PLANET_RADIUS_KM);
    let d_min = ATMOS_TOP_RADIUS_KM - r;
    let d_max = rho + h;
    let d = d_min + clamp(uv.x, 0.0, 1.0) * (d_max - d_min);
    var cos_theta = 1.0;
    if d > 1e-4 {
        cos_theta = clamp((h * h - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
    }
    return vec2<f32>(r, cos_theta);
}

// Hillaire non-linear latitude mapping concentrating resolution around the horizon band.
fn sky_view_dir_to_lut_uv(dir: vec3<f32>) -> vec2<f32> {
    let horizon_beta = -acos(clamp(PLANET_RADIUS_KM / CAMERA_RADIUS_KM, -1.0, 1.0));
    let view_beta = asin(clamp(dir.y, -1.0, 1.0));
    let phi = atan2(dir.z, dir.x);
    let u = phi / (2.0 * ATMOS_PI) + 0.5;
    let l = view_beta - horizon_beta;
    var v: f32;
    if view_beta >= horizon_beta {
        let coord = sqrt(clamp(l / max(0.5 * ATMOS_PI - horizon_beta, 1e-4), 0.0, 1.0));
        v = 0.5 + 0.5 * coord;
    } else {
        let coord = sqrt(clamp(-l / max(0.5 * ATMOS_PI + horizon_beta, 1e-4), 0.0, 1.0));
        v = 0.5 - 0.5 * coord;
    }
    return vec2<f32>(u, clamp(v, 0.0046, 0.9954));
}

fn lut_uv_to_sky_view_dir(uv: vec2<f32>) -> vec3<f32> {
    let horizon_beta = -acos(clamp(PLANET_RADIUS_KM / CAMERA_RADIUS_KM, -1.0, 1.0));
    let phi = (uv.x - 0.5) * 2.0 * ATMOS_PI;
    var beta: f32;
    if uv.y >= 0.5 {
        let c = (uv.y - 0.5) * 2.0;
        beta = horizon_beta + c * c * (0.5 * ATMOS_PI - horizon_beta);
    } else {
        let c = (0.5 - uv.y) * 2.0;
        beta = horizon_beta - c * c * (0.5 * ATMOS_PI + horizon_beta);
    }
    let cos_b = cos(beta);
    return normalize(vec3<f32>(cos_b * cos(phi), sin(beta), cos_b * sin(phi)));
}
