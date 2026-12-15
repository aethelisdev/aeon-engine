// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Procedural atmosphere, solar direction, sunset color interpolation, ambient fill, and fog evaluation.
//!
//! Serves as the single authoritative CPU model producing synchronized [`SkyUniform`] and
//! [`LightUniform`] state from environment configuration without touching GPU handles.

use crate::settings::SkyQuality;
use crate::uniforms::{LightUniform, MAX_POINT_LIGHTS, PointLightUniform, SkyUniform};

/// High-level environment, solar, procedural cloud, and fog configuration.
///
/// Consumed by [`evaluate_environment`] to produce synchronized sky and directional lighting uniforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvironmentLightConfig {
    /// Base atmospheric sRGB sky tint (`[r, g, b]`).
    pub environment_color: [f32; 3],
    /// Active sky shader complexity tier.
    pub sky_quality: SkyQuality,
    /// Solar elevation angle in radians relative to the horizon.
    pub sun_pitch: f32,
    /// Solar compass azimuth in radians.
    pub sun_yaw: f32,
    /// Atmospheric Rayleigh/Mie scattering density multiplier.
    pub atmosphere_density: f32,
    /// Physical Chappuis ozone absorption multiplier.
    pub ozone_density: f32,
    /// Angular sun disc size multiplier.
    pub sun_disc_size: f32,
    /// Solar glow halo strength multiplier.
    pub sun_glow_strength: f32,
    /// Procedural cloud coverage (`0.0..=1.0`).
    pub cloud_coverage: f32,
    /// Procedural cloud optical density multiplier.
    pub cloud_density: f32,
    /// Procedural cloud drift speed multiplier.
    pub cloud_speed: f32,
    /// Procedural cloud noise evolution rate multiplier.
    pub cloud_evolution: f32,
    /// Cloud deck base altitude in meters.
    pub cloud_altitude: f32,
    /// Cloud deck thickness in meters.
    pub cloud_thickness: f32,
    /// Enables atmospheric distance/height fog blended into horizon sky color.
    pub fog_enabled: bool,
    /// Distance scale controlling height-fog optical depth when enabled.
    pub fog_distance: f32,
    /// Altitude falloff rate in reciprocal meters (`exp(-falloff * y)`).
    pub fog_height_falloff: f32,
    /// World-space reference floor height where fog reaches peak density.
    pub fog_base_height: f32,
}

impl Default for EnvironmentLightConfig {
    fn default() -> Self {
        Self {
            environment_color: [0.12, 0.35, 0.65],
            sky_quality: SkyQuality::High,
            sun_pitch: 0.5,
            sun_yaw: 0.5,
            atmosphere_density: 1.0,
            ozone_density: 1.0,
            sun_disc_size: 1.0,
            sun_glow_strength: 1.0,
            cloud_coverage: 0.45,
            cloud_density: 1.0,
            cloud_speed: 1.0,
            cloud_evolution: 1.0,
            cloud_altitude: 1500.0,
            cloud_thickness: 3000.0,
            fog_enabled: true,
            fog_distance: 800.0,
            fog_height_falloff: 0.045,
            fog_base_height: 0.0,
        }
    }
}

/// Synchronized sky and directional lighting uniforms derived from [`EnvironmentLightConfig`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvironmentEvaluation {
    /// Procedural sky shader uniform buffer data.
    pub sky: SkyUniform,
    /// Scene PBR directional light, ambient fill, and fog uniform data.
    pub light: LightUniform,
}

/// Computes a finite, normalized vector pointing towards the sun from pitch/yaw angles (radians).
///
/// Non-finite inputs (`NaN` or infinity) fall back cleanly to zenith `[0.0, 1.0, 0.0]`.
#[must_use]
pub fn sun_direction_from_angles(pitch: f32, yaw: f32) -> [f32; 3] {
    if !pitch.is_finite() || !yaw.is_finite() {
        return [0.0, 1.0, 0.0];
    }
    let cos_p = pitch.cos();
    let raw = [cos_p * yaw.sin(), pitch.sin(), cos_p * yaw.cos()];
    let len_sq = raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2];
    if !len_sq.is_finite() || len_sq < 1e-12 {
        return [0.0, 1.0, 0.0];
    }
    let inv_len = len_sq.sqrt().recip();
    [raw[0] * inv_len, raw[1] * inv_len, raw[2] * inv_len]
}

/// Converts a perceptual sRGB environment color `[r, g, b]` into linear `[f64; 3]` clear channels.
///
/// Clamps negative and non-finite channels to `0.0` before applying the gamma `2.2` curve.
#[must_use]
pub fn linear_clear_rgb(environment_color: [f32; 3]) -> [f64; 3] {
    let to_linear = |c: f32| -> f64 {
        if c.is_finite() && c > 0.0 {
            (c as f64).powf(2.2)
        } else {
            0.0
        }
    };
    [
        to_linear(environment_color[0]),
        to_linear(environment_color[1]),
        to_linear(environment_color[2]),
    ]
}

fn sanitize_non_negative(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        fallback
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-6 {
        return 0.0;
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Computes optical transmittance through spherical Rayleigh, Mie, and Ozone atmosphere layers
/// from ground camera altitude towards `sun_dir`, matching `atmosphere_luts.wgsl`.
fn evaluate_solar_transmittance(
    sun_dir: [f32; 3],
    atmo_density: f32,
    ozone_density: f32,
) -> [f32; 3] {
    if sun_dir[1] <= -0.08 {
        return [0.0, 0.0, 0.0];
    }
    const PLANET_R_KM: f32 = 6360.0;
    const ATMOS_TOP_KM: f32 = 6460.0;
    const CAM_R_KM: f32 = 6360.2;
    const RAYLEIGH: [f32; 3] = [5.802e-3, 13.558e-3, 33.1e-3];
    const MIE_EXT: f32 = 1.68e-3;
    const OZONE: [f32; 3] = [0.650e-3, 1.881e-3, 0.085e-3];

    let sin_s = (1.0 - sun_dir[1] * sun_dir[1]).max(0.0).sqrt();
    let cos_s = sun_dir[1].clamp(-0.2, 1.0);
    let ro_y = CAM_R_KM;
    let b = ro_y * cos_s;
    let c = ro_y * ro_y - ATMOS_TOP_KM * ATMOS_TOP_KM;
    let max_t = (-b + (b * b - c).max(0.0).sqrt()).max(0.0);

    let atmo = atmo_density.max(0.01);
    let ozone = ozone_density.max(0.0);
    let steps = 16;
    let dt = max_t / steps as f32;
    let mut tau = [0.0_f32; 3];

    for i in 0..steps {
        let t = (i as f32 + 0.5) * dt;
        let px = sin_s * t;
        let py = ro_y + cos_s * t;
        let h = (px * px + py * py).sqrt() - PLANET_R_KM;
        let rho_r = (-h.max(0.0) / 8.0).exp() * atmo;
        let rho_m = (-h.max(0.0) / 1.2).exp() * atmo;
        let rho_o = (1.0 - (h.max(0.0) - 25.0).abs() / 15.0).max(0.0) * ozone;
        for ch in 0..3 {
            tau[ch] += (RAYLEIGH[ch] * rho_r + MIE_EXT * rho_m + OZONE[ch] * rho_o) * dt;
        }
    }

    let horizon_vis = smoothstep(-0.06, 0.05, sun_dir[1]);
    [
        (-tau[0]).exp() * horizon_vis,
        (-tau[1]).exp() * horizon_vis,
        (-tau[2]).exp() * horizon_vis,
    ]
}

/// Evaluates synchronized [`SkyUniform`] and [`LightUniform`] state from [`EnvironmentLightConfig`].
///
/// Derives solar direction, Rayleigh/Mie horizon and zenith tints, sunset color transitions,
/// elevation-scaled ambient fill light, and horizon-matched atmospheric fog.
#[must_use]
pub fn evaluate_environment(
    config: &EnvironmentLightConfig,
    elapsed_secs: f32,
    grid_scale: f32,
) -> EnvironmentEvaluation {
    let sun_dir = sun_direction_from_angles(config.sun_pitch, config.sun_yaw);

    let env_r = sanitize_non_negative(config.environment_color[0], 0.0);
    let env_g = sanitize_non_negative(config.environment_color[1], 0.0);
    let env_b = sanitize_non_negative(config.environment_color[2], 0.0);
    let atmo_density = sanitize_non_negative(config.atmosphere_density, 1.0);
    let ozone_density = sanitize_non_negative(config.ozone_density, 1.0);

    // Preserve pure physical Rayleigh/Mie/Ozone Earth scattering when `environment_color` is
    // at its `[0.12, 0.35, 0.65]` default, while allowing artistic sky tinting and dark overrides.
    let env_luma = 0.2126 * env_r + 0.7152 * env_g + 0.0722 * env_b;
    const DEFAULT_ENV_LUMA: f32 = 0.322712;
    let luma_scale = (env_luma / DEFAULT_ENV_LUMA).clamp(0.0, 2.5);
    let sky_tint = [
        ((1.0 + (env_r - 0.12) * 1.15) * luma_scale).clamp(0.0, 2.5),
        ((1.0 + (env_g - 0.35) * 1.15) * luma_scale).clamp(0.0, 2.5),
        ((1.0 + (env_b - 0.65) * 1.15) * luma_scale).clamp(0.0, 2.5),
    ];

    let elevation = sun_dir[1].max(0.0);
    let daylight = smoothstep(-0.08, 0.35, sun_dir[1]);
    let sky_day_scale = 0.08 + 0.92 * daylight;

    // Horizon scatter match for atmospheric distance fog (`fog_params`) paired with Sky-View LUT.
    let horizon_color = [
        0.24 * sky_day_scale * sky_tint[0],
        0.42 * sky_day_scale * sky_tint[1],
        0.72 * sky_day_scale * sky_tint[2],
        1.0,
    ];
    let zenith_color = [sky_tint[0], sky_tint[1], sky_tint[2], 1.0];

    let sky = SkyUniform {
        sun_direction: [sun_dir[0], sun_dir[1], sun_dir[2], 0.0],
        sun_color: [1.0, 0.98, 0.94, 100.0],
        horizon_color,
        zenith_color,
        atmosphere_density: atmo_density,
        ozone_density,
        sun_disc_size: sanitize_non_negative(config.sun_disc_size, 1.0),
        sun_glow_strength: sanitize_non_negative(config.sun_glow_strength, 1.0),
        cloud_coverage: config.cloud_coverage.clamp(0.0, 1.0),
        cloud_density: sanitize_non_negative(config.cloud_density, 1.0),
        cloud_speed: if config.cloud_speed.is_finite() {
            config.cloud_speed
        } else {
            1.0
        },
        cloud_evolution: sanitize_non_negative(config.cloud_evolution, 1.0),
        cloud_altitude: sanitize_non_negative(config.cloud_altitude, 1500.0),
        cloud_thickness: sanitize_non_negative(config.cloud_thickness, 3000.0),
        time: sanitize_non_negative(elapsed_secs, 0.0),
        sky_quality_mode: config.sky_quality as u32,
    };

    // Physical directional solar illuminance attenuated by CPU optical depth transmittance.
    let sun_trans = evaluate_solar_transmittance(sun_dir, atmo_density, ozone_density);
    const SUN_ILLUMINANCE: f32 = 4.2;
    let light_color = [
        SUN_ILLUMINANCE * sun_trans[0],
        SUN_ILLUMINANCE * sun_trans[1],
        SUN_ILLUMINANCE * sun_trans[2],
    ];

    // Fallback hemisphere ambient matches deep Rayleigh sky irradiance when IBL is disabled.
    let ambient_intensity = (0.28 + elevation * 0.25) * sky_day_scale;
    let ambient_color = [
        0.16 * sky_tint[0] * ambient_intensity,
        0.34 * sky_tint[1] * ambient_intensity,
        0.72 * sky_tint[2] * ambient_intensity,
    ];

    let fog_dist = if config.fog_enabled {
        sanitize_non_negative(config.fog_distance, 0.0)
    } else {
        0.0
    };
    let fog_falloff = if config.fog_height_falloff.is_finite() {
        config.fog_height_falloff.clamp(0.001, 1.0)
    } else {
        0.045
    };
    let fog_base_h = if config.fog_base_height.is_finite() {
        config.fog_base_height.clamp(-500.0, 2000.0)
    } else {
        0.0
    };
    let fog_density = if fog_dist > 1.0 {
        (2.4 / fog_dist).clamp(0.0, 0.25)
    } else {
        0.0
    };

    let light = LightUniform {
        direction: sun_dir,
        grid_scale: if grid_scale.is_finite() && grid_scale > 0.001 {
            grid_scale
        } else {
            1.0
        },
        color: light_color,
        point_light_count: 0,
        ambient_color,
        _padding3: 0,
        fog_params: [
            horizon_color[0],
            horizon_color[1],
            horizon_color[2],
            fog_dist,
        ],
        point_lights: [PointLightUniform::default(); MAX_POINT_LIGHTS],
        height_fog_params: [fog_falloff, fog_base_h, fog_density, 0.92],
    };

    EnvironmentEvaluation { sky, light }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn test_sunset_vs_zenith_lighting_and_fog_invariants() {
        let golden_hour_cfg = EnvironmentLightConfig {
            sun_pitch: 0.12,
            sun_yaw: 0.0,
            fog_enabled: true,
            fog_distance: 450.0,
            ..Default::default()
        };
        let golden_eval = evaluate_environment(&golden_hour_cfg, 12.5, 2.0);
        // Low elevation yields warm sunset tint (R > G > B) and HDR illuminance > 1.0.
        assert!(golden_eval.light.color[0] > golden_eval.light.color[1]);
        assert!(golden_eval.light.color[1] > golden_eval.light.color[2]);
        assert!(golden_eval.light.color[0] > 1.0);
        assert_eq!(golden_eval.light.fog_params[3], 450.0);
        assert_eq!(golden_eval.light.grid_scale, 2.0);
        assert_eq!(golden_eval.sky.time, 12.5);

        let noon_cfg = EnvironmentLightConfig {
            sun_pitch: FRAC_PI_2,
            sun_yaw: 0.0,
            fog_enabled: false,
            fog_distance: 450.0,
            ..Default::default()
        };
        let noon_eval = evaluate_environment(&noon_cfg, 0.0, 1.0);
        // At zenith, sun points straight up with physical HDR daylight illuminance.
        assert!((noon_eval.light.direction[1] - 1.0).abs() < 1e-5);
        assert!(noon_eval.light.color[0] > 3.0);
        assert!(noon_eval.light.color[2] > golden_eval.light.color[2]);
        assert!(noon_eval.light.ambient_color[0] > golden_eval.light.ambient_color[0]);
        assert!(noon_eval.sky.horizon_color[2] > golden_eval.sky.horizon_color[2]);
        assert_eq!(noon_eval.light.fog_params[3], 0.0);

        // Below horizon, direct sun fades cleanly to zero while sky keeps dim night floor.
        let night_eval = evaluate_environment(
            &EnvironmentLightConfig {
                sun_pitch: -0.25,
                ..noon_cfg
            },
            0.0,
            1.0,
        );
        assert_eq!(night_eval.light.color, [0.0, 0.0, 0.0]);
        assert!(night_eval.sky.horizon_color[2] > 0.0);
        assert!(night_eval.sky.horizon_color[2] < noon_eval.sky.horizon_color[2]);
        assert!(night_eval.light.ambient_color[2] < noon_eval.light.ambient_color[2]);

        // Black custom sky tint must stay black without spurious white injection.
        let black_eval = evaluate_environment(
            &EnvironmentLightConfig {
                environment_color: [0.0, 0.0, 0.0],
                ..noon_cfg
            },
            0.0,
            1.0,
        );
        assert_eq!(black_eval.sky.horizon_color, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(black_eval.sky.zenith_color, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn test_non_finite_and_negative_environment_inputs_clamp_safely() {
        assert_eq!(sun_direction_from_angles(f32::NAN, 0.5), [0.0, 1.0, 0.0]);
        assert_eq!(
            sun_direction_from_angles(0.5, f32::INFINITY),
            [0.0, 1.0, 0.0]
        );
        assert_eq!(linear_clear_rgb([-0.5, f32::NAN, 1.0]), [0.0, 0.0, 1.0]);

        let invalid_cfg = EnvironmentLightConfig {
            environment_color: [-1.0, f32::NAN, 0.5],
            sun_pitch: f32::NAN,
            sun_yaw: 0.0,
            fog_enabled: true,
            fog_distance: -250.0,
            fog_height_falloff: f32::NAN,
            fog_base_height: 99_999.0,
            ..Default::default()
        };
        let eval = evaluate_environment(&invalid_cfg, -5.0, -3.0);
        assert_eq!(eval.light.direction, [0.0, 1.0, 0.0]);
        assert_eq!(eval.light.grid_scale, 1.0);
        assert_eq!(eval.light.fog_params[3], 0.0);
        assert_eq!(eval.light.height_fog_params[0], 0.045);
        assert_eq!(eval.light.height_fog_params[1], 2000.0);
        assert_eq!(eval.light.height_fog_params[2], 0.0);
        assert_eq!(eval.sky.time, 0.0);
        assert!(eval.light.ambient_color.iter().all(|c| c.is_finite()));
    }
}
