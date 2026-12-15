// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use ae_light::{
    CascadeShadowConfig, EnvironmentLightConfig, PcfQuality, ShadowResolution, ShadowSoftnessMode,
    SkyQuality,
};
pub use ae_pbr::{
    IblResolution, PREFILTER_MIP_COUNT, PbrDebugView, PbrGlobalConfigUniform, PbrQualityTier,
    PbrRenderConfig, RenderPreset,
};
pub use ae_post_process::{
    AutoExposureConfig, BloomBlendMode, BloomParams, TonemapMode, VolumetricConfig,
};

/// Frame rate limit options for the render loop.
///
/// Applied via winit present mode / frame pacing. `Uncapped` allows
/// the GPU to render as fast as possible (may cause tearing without VSync).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FpsLimit {
    Limit60,
    Limit120,
    Uncapped,
}

impl FpsLimit {
    pub fn label(self) -> &'static str {
        match self {
            FpsLimit::Limit60 => "60 FPS",
            FpsLimit::Limit120 => "120 FPS",
            FpsLimit::Uncapped => "Uncapped",
        }
    }

    /// Returns the target frame-rate cap in Hertz, or `None` when uncapped.
    #[must_use]
    pub const fn target_hz(self) -> Option<f32> {
        match self {
            FpsLimit::Limit60 => Some(60.0),
            FpsLimit::Limit120 => Some(120.0),
            FpsLimit::Uncapped => None,
        }
    }
}

/// Aggregate runtime graphics configuration exposed in the Settings panel.
///
/// Controls shadow mapping, MSAA, bloom post-processing, FPS limiting,
/// sky atmosphere, sun parameters, and fog. Modified at runtime via
/// `EngineUiAction::UpdateGraphicsSettings`. All changes take effect
/// on the next frame without requiring pipeline recreation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GraphicsSettings {
    pub shadow_enabled: bool,
    pub shadow_resolution: ShadowResolution,
    pub shadow_pcf: PcfQuality,
    /// Directional shadow softness mode (`FixedPcf` vs `PcssVogelDisk`).
    pub shadow_softness_mode: ShadowSoftnessMode,
    /// Virtual solar angular penumbra tangent used by Blocker-Search PCSS (`[0.001, 0.15]`).
    pub pcss_light_size: f32,
    pub shadow_bias: f32,
    pub shadow_cascades: u32,
    pub shadow_cascade_splits: [f32; 4],

    pub msaa_samples: u32, // 1, 2, or 4

    /// Filmic tonemapping transfer curve used when resolving HDR lighting to display color.
    pub tonemap_mode: TonemapMode,
    /// Global camera exposure multiplier (or artistic compensation when auto-exposure is active) (`>= 0.0`).
    pub exposure: f32,
    /// Enables Stage 7 compute 64-bin log-luminance histogram auto-exposure (eye adaptation).
    pub auto_exposure_enabled: bool,
    /// Minimum scene log2 luminance clamped into the exposure histogram (`[-12.0, 16.0]`).
    pub auto_exposure_min_ev: f32,
    /// Maximum scene log2 luminance clamped into the exposure histogram (`[min_ev + 0.5, 20.0]`).
    pub auto_exposure_max_ev: f32,
    /// Lower cumulative histogram percentile trimming dark outliers (`[0.0, 0.95]`).
    pub auto_exposure_low_percent: f32,
    /// Upper cumulative histogram percentile trimming bright specular spikes (`[low_percent + 0.02, 1.0]`).
    pub auto_exposure_high_percent: f32,
    /// Eye-adaptation rate constant when scene brightens (`[0.05, 20.0]`).
    pub auto_exposure_speed_up: f32,
    /// Eye-adaptation rate constant when scene darkens (`[0.05, 20.0]`).
    pub auto_exposure_speed_down: f32,
    /// Artistic EV offset applied on top of calibrated middle-gray auto-exposure (`[-6.0, 6.0]`).
    pub auto_exposure_compensation_ev: f32,

    pub bloom_enabled: bool,
    pub bloom_intensity: f32,
    /// Blending strategy between base HDR scene and upsampled mip-chain bloom halo.
    pub bloom_blend_mode: BloomBlendMode,
    /// Soft-knee luminance threshold above which highlights feed the bloom pyramid.
    pub bloom_threshold: f32,
    /// Normalized soft-knee width around `bloom_threshold` (`[0.0, 1.0]`).
    pub bloom_knee: f32,
    /// Progressive mip-chain scatter weight controlling wide halo reach (`[0.0, 1.0]`).
    pub bloom_scatter: f32,
    /// Tent filter texel radius applied during mip upsampling (`>= 0.0`).
    pub bloom_filter_radius: f32,
    /// Prefilter HDR upper clamp preventing single-pixel fireflies from saturating the pyramid.
    pub bloom_clamp_max: f32,
    /// Linear RGB tint multiplier applied to resolved bloom energy (`[0.0, 16.0]`).
    pub bloom_tint: [f32; 3],

    pub fps_limit: FpsLimit,
    pub environment_color: [f32; 3],

    pub sky_quality: SkyQuality,
    pub sun_pitch: f32,
    pub sun_yaw: f32,
    pub atmosphere_density: f32,
    pub ozone_density: f32,
    pub sun_disc_size: f32,
    pub sun_glow_strength: f32,

    pub cloud_coverage: f32,
    pub cloud_density: f32,
    pub cloud_speed: f32,
    pub cloud_evolution: f32,
    pub cloud_altitude: f32,
    pub cloud_thickness: f32,

    pub fog_enabled: bool,
    pub fog_distance: f32,
    /// Exponential height fog vertical density decay rate (`1/m`, `[0.001, 1.0]`).
    pub fog_height_falloff: f32,
    /// World-space reference floor altitude where height fog reaches base density.
    pub fog_base_height: f32,

    /// Project-wide PBR shading quality tier, feature switches, IBL resolution, and debug view.
    pub pbr: PbrRenderConfig,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            shadow_enabled: true,
            shadow_resolution: ShadowResolution::High,
            shadow_pcf: PcfQuality::Soft,
            shadow_softness_mode: ShadowSoftnessMode::FixedPcf,
            pcss_light_size: 0.035,
            shadow_bias: 0.005,
            shadow_cascades: 4,
            shadow_cascade_splits: [4.0, 15.0, 50.0, 150.0],

            msaa_samples: 4,

            tonemap_mode: TonemapMode::AcesFitted,
            exposure: 1.0,
            auto_exposure_enabled: false,
            auto_exposure_min_ev: ae_post_process::DEFAULT_AUTO_EXPOSURE_MIN_EV,
            auto_exposure_max_ev: ae_post_process::DEFAULT_AUTO_EXPOSURE_MAX_EV,
            auto_exposure_low_percent: ae_post_process::DEFAULT_AUTO_EXPOSURE_LOW_PERCENT,
            auto_exposure_high_percent: ae_post_process::DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT,
            auto_exposure_speed_up: ae_post_process::DEFAULT_ADAPTATION_SPEED_UP,
            auto_exposure_speed_down: ae_post_process::DEFAULT_ADAPTATION_SPEED_DOWN,
            auto_exposure_compensation_ev: 0.0,

            bloom_enabled: true,
            bloom_intensity: 1.0,
            bloom_blend_mode: BloomBlendMode::Additive,
            bloom_threshold: ae_post_process::DEFAULT_BLOOM_THRESHOLD,
            bloom_knee: ae_post_process::DEFAULT_BLOOM_KNEE,
            bloom_scatter: ae_post_process::DEFAULT_BLOOM_SCATTER,
            bloom_filter_radius: ae_post_process::DEFAULT_BLOOM_FILTER_RADIUS,
            bloom_clamp_max: ae_post_process::DEFAULT_BLOOM_CLAMP_MAX,
            bloom_tint: [1.0, 1.0, 1.0],

            fps_limit: FpsLimit::Limit120,
            environment_color: [0.12, 0.35, 0.65], // Natural Earth sky tone, less "neon/sterile" blue

            sky_quality: SkyQuality::High,
            sun_pitch: 0.5,
            sun_yaw: 0.5,
            atmosphere_density: 1.0, // Standard Earth atmosphere multiplier (1.0 = Default)
            ozone_density: 1.0,      // Physical Chappuis ozone absorption multiplier
            sun_disc_size: 1.0,      // Standard natural sun size multiplier (1.0 = Default)
            sun_glow_strength: 1.0,  // Standard sun glow halo multiplier (1.0 = Default)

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

            pbr: PbrRenderConfig::default(),
        }
    }
}

impl GraphicsSettings {
    /// Extracts the CPU shadow cascade configuration for [`ae_light::compute_cascade_light_space`].
    #[must_use]
    pub const fn to_cascade_config(&self) -> CascadeShadowConfig {
        let softness_mode = if self.pbr.pcss_shadows_enabled {
            ShadowSoftnessMode::PcssVogelDisk
        } else {
            self.shadow_softness_mode
        };
        CascadeShadowConfig {
            enabled: self.shadow_enabled,
            resolution: self.shadow_resolution,
            pcf: self.shadow_pcf,
            softness_mode,
            pcss_light_size: self.pcss_light_size,
            bias: self.shadow_bias,
            cascade_count: self.shadow_cascades,
            cascade_splits: self.shadow_cascade_splits,
        }
    }

    /// Extracts environment, sun, cloud, and fog parameters for [`ae_light::evaluate_environment`].
    #[must_use]
    pub const fn to_environment_light_config(&self) -> EnvironmentLightConfig {
        EnvironmentLightConfig {
            environment_color: self.environment_color,
            sky_quality: self.sky_quality,
            sun_pitch: self.sun_pitch,
            sun_yaw: self.sun_yaw,
            atmosphere_density: self.atmosphere_density,
            ozone_density: self.ozone_density,
            sun_disc_size: self.sun_disc_size,
            sun_glow_strength: self.sun_glow_strength,
            cloud_coverage: self.cloud_coverage,
            cloud_density: self.cloud_density,
            cloud_speed: self.cloud_speed,
            cloud_evolution: self.cloud_evolution,
            cloud_altitude: self.cloud_altitude,
            cloud_thickness: self.cloud_thickness,
            fog_enabled: self.fog_enabled,
            fog_distance: self.fog_distance,
            fog_height_falloff: self.fog_height_falloff,
            fog_base_height: self.fog_base_height,
        }
    }

    /// Extracts sanitized GPU post-processing parameters for [`ae_post_process::PostProcessSystem`].
    ///
    /// When `bloom_enabled` is `false`, zeroes `intensity` so downsample/upsample passes bypass while
    /// preserving active `tonemap_mode` and `exposure` grading.
    #[must_use]
    pub const fn to_bloom_params(&self) -> BloomParams {
        BloomParams {
            intensity: if self.bloom_enabled {
                self.bloom_intensity
            } else {
                0.0
            },
            threshold: self.bloom_threshold,
            knee: self.bloom_knee,
            filter_radius: self.bloom_filter_radius,
            clamp_max: self.bloom_clamp_max,
            scatter: self.bloom_scatter,
            exposure: self.exposure,
            energy_norm: 1.0,
            tint_r: self.bloom_tint[0],
            tint_g: self.bloom_tint[1],
            tint_b: self.bloom_tint[2],
            tonemap_mode: self.tonemap_mode as u32,
            blend_mode: self.bloom_blend_mode as u32,
            surface_is_srgb: 1,
            _pad0: 0.0,
            _pad1: 0.0,
        }
        .sanitized()
    }

    /// Compiles sanitized global PBR configuration uniform data for GPU `@group(0) @binding(1)`.
    ///
    /// Enables GTAO and SSR strengths only on `High` / `Ultra` tiers where screen-space passes run.
    #[must_use]
    pub const fn to_pbr_global_uniform(&self) -> PbrGlobalConfigUniform {
        let clean = self.pbr.sanitized();
        let tier_allows_screen_space = matches!(
            clean.quality_tier,
            PbrQualityTier::Ultra | PbrQualityTier::High
        );
        let gtao_strength = if tier_allows_screen_space && clean.gtao_enabled {
            clean.gtao_intensity
        } else {
            0.0
        };
        let ssr_strength = if tier_allows_screen_space && clean.ssr_enabled {
            clean.ssr_intensity
        } else {
            0.0
        };
        clean.to_global_uniform(
            (PREFILTER_MIP_COUNT - 1) as f32,
            gtao_strength,
            ssr_strength,
        )
    }

    /// Builds sanitized Stage 5 screen-space GTAO and Hi-Z SSR runtime settings.
    ///
    /// Automatically disables both screen-space passes when running on `Medium`, `Low`, or
    /// `Stylized` tiers so disabled presets incur `0.0 ms` pre-pass and compute cost, while
    /// keeping the `1x` depth pre-pass active if Stage 6 volumetric fog requires bilateral upsampling.
    #[must_use]
    pub const fn to_screen_space_config(&self) -> ae_post_process::ScreenSpaceConfig {
        let clean = self.pbr.sanitized();
        let tier_allows = matches!(
            clean.quality_tier,
            PbrQualityTier::Ultra | PbrQualityTier::High
        );
        let volumetric_active = self.to_volumetric_config().is_active();
        ae_post_process::ScreenSpaceConfig {
            gtao_enabled: tier_allows && clean.gtao_enabled && clean.gtao_intensity > 0.0,
            gtao_radius: clean.gtao_radius,
            gtao_intensity: clean.gtao_intensity,
            gtao_steps: clean.gtao_steps,
            ssr_enabled: tier_allows && clean.ssr_enabled && clean.ssr_intensity > 0.0,
            ssr_max_roughness: clean.ssr_max_roughness,
            ssr_max_steps: clean.ssr_max_steps,
            ssr_intensity: clean.ssr_intensity,
            volumetric_prepass_enabled: volumetric_active,
        }
    }

    /// Builds sanitized Stage 7 compute histogram auto-exposure settings.
    #[must_use]
    pub const fn to_auto_exposure_config(&self) -> AutoExposureConfig {
        AutoExposureConfig {
            enabled: self.auto_exposure_enabled,
            min_ev: self.auto_exposure_min_ev,
            max_ev: self.auto_exposure_max_ev,
            low_percent: self.auto_exposure_low_percent,
            high_percent: self.auto_exposure_high_percent,
            speed_up: self.auto_exposure_speed_up,
            speed_down: self.auto_exposure_speed_down,
            compensation_ev: self.auto_exposure_compensation_ev,
        }
        .sanitized()
    }

    /// Builds sanitized Stage 6 half-resolution volumetric fog & god-rays configuration.
    ///
    /// Automatically disables volumetric raymarching below `High` tier or when global fog is off.
    #[must_use]
    pub const fn to_volumetric_config(&self) -> VolumetricConfig {
        let clean = self.pbr.sanitized();
        let tier_allows = matches!(
            clean.quality_tier,
            PbrQualityTier::Ultra | PbrQualityTier::High
        );
        let enabled = tier_allows
            && self.fog_enabled
            && clean.volumetric_fog_enabled
            && self.fog_distance > 1.0;
        VolumetricConfig {
            enabled,
            density: clean.volumetric_density,
            anisotropy: clean.volumetric_anisotropy,
            steps: clean.volumetric_steps,
            god_rays_intensity: clean.god_rays_intensity,
            height_falloff: self.fog_height_falloff,
            base_height: self.fog_base_height,
            max_distance: self.fog_distance,
        }
        .sanitized()
    }
}

#[cfg(test)]
mod tests {
    use super::{BloomBlendMode, GraphicsSettings, TonemapMode};

    #[test]
    fn test_to_bloom_params_mapping_bypass_and_sanitization() {
        let mut gs = GraphicsSettings::default();
        let active = gs.to_bloom_params();
        assert_eq!(active.intensity, 1.0);
        assert_eq!(active.threshold, 0.90);
        assert_eq!(active.knee, 0.50);
        assert_eq!(active.scatter, 0.65);
        assert_eq!(active.filter_radius, 1.0);
        assert_eq!(active.clamp_max, 64.0);
        assert_eq!(active.exposure, 1.0);
        assert_eq!(active.tonemap_mode, TonemapMode::AcesFitted as u32);
        assert_eq!(active.blend_mode, BloomBlendMode::Additive as u32);

        gs.tonemap_mode = TonemapMode::None;
        gs.bloom_blend_mode = BloomBlendMode::EnergyConserving;
        gs.exposure = 1.75;
        gs.bloom_enabled = false;
        let bypassed = gs.to_bloom_params();
        assert_eq!(bypassed.intensity, 0.0);
        assert_eq!(bypassed.exposure, 1.75);
        assert_eq!(bypassed.tonemap_mode, TonemapMode::None as u32);
        assert_eq!(bypassed.blend_mode, BloomBlendMode::EnergyConserving as u32);

        let malformed = GraphicsSettings {
            bloom_enabled: true,
            bloom_intensity: f32::NAN,
            bloom_threshold: -2.0,
            bloom_knee: 5.0,
            bloom_scatter: f32::INFINITY,
            bloom_filter_radius: -0.5,
            bloom_clamp_max: 0.1,
            bloom_tint: [-1.0, 99.0, f32::NAN],
            exposure: f32::NEG_INFINITY,
            ..Default::default()
        };
        let sanitized = malformed.to_bloom_params();
        assert_eq!(sanitized.intensity, 0.0);
        assert_eq!(sanitized.threshold, 0.0);
        assert_eq!(sanitized.knee, 1.0);
        assert_eq!(sanitized.filter_radius, 0.0);
        assert_eq!(sanitized.clamp_max, 1.0);
        assert_eq!(sanitized.exposure, 1.0);
        assert_eq!(
            [sanitized.tint_r, sanitized.tint_g, sanitized.tint_b],
            [0.0, 16.0, 1.0]
        );
    }

    #[test]
    fn test_to_pbr_global_uniform_maps_presets_and_gates_stage5_passes() {
        use super::{PbrQualityTier, PbrRenderConfig, RenderPreset};
        let gs = GraphicsSettings {
            pbr: PbrRenderConfig::from_preset(RenderPreset::UltraPhotoreal),
            ..Default::default()
        };
        let u = gs.to_pbr_global_uniform();
        assert_eq!(u.quality_tier, PbrQualityTier::Ultra as u32);
        assert_eq!(u.ibl_intensity, 1.0);
        assert_eq!(u.gtao_strength, 1.0);
        assert_eq!(u.ssr_strength, 1.0);

        let ss_ultra = gs.to_screen_space_config();
        assert!(ss_ultra.is_gtao_active());
        assert!(ss_ultra.is_ssr_active());
        assert!(ss_ultra.volumetric_prepass_enabled);
        assert!(gs.to_volumetric_config().is_active());
        assert_eq!(
            gs.to_cascade_config().softness_mode,
            super::ShadowSoftnessMode::PcssVogelDisk
        );

        let balanced = GraphicsSettings::default();
        let bu = balanced.to_pbr_global_uniform();
        assert_eq!(bu.gtao_strength, 1.0);
        assert_eq!(bu.ssr_strength, 0.0);
        assert!(balanced.to_screen_space_config().is_gtao_active());
        assert!(!balanced.to_screen_space_config().is_ssr_active());
        assert!(!balanced.to_volumetric_config().is_active());

        // Medium/Low/Stylized tiers gate off Stage 5 screen-space passes cleanly even if flags are set.
        let medium = GraphicsSettings {
            pbr: PbrRenderConfig {
                quality_tier: PbrQualityTier::Medium,
                gtao_enabled: true,
                ssr_enabled: true,
                gtao_intensity: f32::NAN,
                ssr_intensity: -2.0,
                ..PbrRenderConfig::default()
            },
            ..Default::default()
        };
        let mu = medium.to_pbr_global_uniform();
        assert_eq!(mu.gtao_strength, 0.0);
        assert_eq!(mu.ssr_strength, 0.0);
        assert!(!medium.to_screen_space_config().is_active());

        let stylized = GraphicsSettings {
            pbr: PbrRenderConfig::from_preset(RenderPreset::StylizedLightweight),
            ..Default::default()
        };
        let su = stylized.to_pbr_global_uniform();
        assert_eq!(su.quality_tier, PbrQualityTier::Stylized as u32);
        assert_eq!(su.ibl_intensity, 0.0);
        assert_eq!(su.feature_flags, 0);
        assert!(!stylized.to_screen_space_config().is_active());

        let agx_auto = GraphicsSettings {
            tonemap_mode: TonemapMode::AgX,
            auto_exposure_enabled: true,
            auto_exposure_min_ev: 8.0,
            auto_exposure_max_ev: 1.0, // Inverted bound clamped safely above min_ev
            auto_exposure_compensation_ev: f32::NAN,
            ..Default::default()
        };
        assert_eq!(
            agx_auto.to_bloom_params().tonemap_mode,
            TonemapMode::AgX as u32
        );
        let ae_cfg = agx_auto.to_auto_exposure_config();
        assert!(ae_cfg.enabled);
        assert_eq!(ae_cfg.min_ev, 8.0);
        assert_eq!(ae_cfg.max_ev, 8.5);
        assert_eq!(ae_cfg.compensation_ev, 0.0);
    }
}
