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
    /// Enables atmospheric distance fog blended into horizon sky color.
    pub fog_enabled: bool,
    /// Distance at which fog reaches full occlusion when enabled.
    pub fog_distance: f32,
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

    // Calibrate sky dome radiance and directional sunlight into an HDR daylight/sunset range
    // matching physical `albedo / PI` BRDF + ACES filmic tonemapping at `exposure = 1.0`.
    let env_luma = 0.2126 * env_r + 0.7152 * env_g + 0.0722 * env_b;
    let elevation = sun_dir[1].max(0.0);
    let daylight = smoothstep(-0.08, 0.35, sun_dir[1]);
    let sky_day_scale = 0.12 + 0.88 * daylight;

    let mix_rgb = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let horizon_scale = 1.65 * sky_day_scale;
    let zenith_scale = 1.05 * sky_day_scale;
    let horizon_color = [
        mix_rgb(env_r, env_luma * 1.15, 0.52) * horizon_scale,
        mix_rgb(env_g, env_luma * 1.15, 0.52) * horizon_scale,
        mix_rgb(env_b, env_luma * 1.15, 0.52) * horizon_scale,
        1.0,
    ];
    let zenith_color = [
        mix_rgb(env_r, env_luma * 0.70, 0.10) * zenith_scale,
        mix_rgb(env_g, env_luma * 0.85, 0.10) * zenith_scale,
        mix_rgb(env_b, env_luma * 1.10, 0.10) * zenith_scale,
        1.0,
    ];

    let sky = SkyUniform {
        sun_direction: [sun_dir[0], sun_dir[1], sun_dir[2], 0.0],
        sun_color: [1.0, 0.95, 0.85, 100.0],
        horizon_color,
        zenith_color,
        atmosphere_density: sanitize_non_negative(config.atmosphere_density, 1.0),
        ozone_density: sanitize_non_negative(config.ozone_density, 1.0),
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

    // Derive physical HDR solar illuminance and sunset attenuation from solar elevation.
    let sunset_blend = (elevation / 0.35).clamp(0.0, 1.0).powf(0.65);
    let sun_horizon_fade = smoothstep(-0.05, 0.08, sun_dir[1]);
    let sun_lux = (1.3 + 2.2 * sunset_blend) * sun_horizon_fade;
    let noon_color = [1.0_f32, 0.96, 0.91];
    let sunset_color = [1.0_f32, 0.44, 0.14];

    let light_color = [
        mix_rgb(sunset_color[0], noon_color[0], sunset_blend) * sun_lux,
        mix_rgb(sunset_color[1], noon_color[1], sunset_blend) * sun_lux,
        mix_rgb(sunset_color[2], noon_color[2], sunset_blend) * sun_lux,
    ];

    // Fallback hemisphere ambient matches sky IBL irradiance scale when IBL is disabled.
    let ambient_intensity = 0.25 + elevation * 0.25;
    let ambient_color = [
        mix_rgb(zenith_color[0], horizon_color[0], 0.5) * ambient_intensity,
        mix_rgb(zenith_color[1], horizon_color[1], 0.5) * ambient_intensity,
        mix_rgb(zenith_color[2], horizon_color[2], 0.5) * ambient_intensity,
    ];

    let fog_dist = if config.fog_enabled {
        sanitize_non_negative(config.fog_distance, 0.0)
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
        assert!(night_eval.sky.zenith_color[2] > 0.0);
        assert!(night_eval.sky.zenith_color[2] < noon_eval.sky.zenith_color[2]);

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
            ..Default::default()
        };
        let eval = evaluate_environment(&invalid_cfg, -5.0, -3.0);
        assert_eq!(eval.light.direction, [0.0, 1.0, 0.0]);
        assert_eq!(eval.light.grid_scale, 1.0);
        assert_eq!(eval.light.fog_params[3], 0.0);
        assert_eq!(eval.sky.time, 0.0);
        assert!(eval.light.ambient_color.iter().all(|c| c.is_finite()));
    }
}