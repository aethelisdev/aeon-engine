// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Project-wide PBR quality tiers, optional feature flags, presets, debug views, and
//! GPU global configuration uniform (`@group(0) @binding(1)`).

use crate::ibl::{IblResolution, PREFILTER_MIP_COUNT};

/// Default outdoor Beer-Lambert extinction density (`1/m`), matching `2.4 / 800.0 m = 0.003`.
const DEFAULT_VOLUMETRIC_DENSITY: f32 = 0.003;

/// Global PBR shading quality preset controlling active shader stages per project or hardware target.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PbrQualityTier {
    /// Full lighting pipeline: IBL, normal mapping, GTAO, SSR, clear coat, anisotropy, detail maps, PCSS.
    Ultra = 0,
    /// Standard  desktop PBR: IBL, normal mapping, anisotropy, clear coat, detail maps, multi-scattering.
    #[default]
    High = 1,
    /// Mid-tier PBR: IBL diffuse/specular, tangent-space normal mapping, and specular AA without screen-space passes.
    Medium = 2,
    /// Lightweight mobile/low-power path: IBL or direct diffuse + fast specular without heavy lobes.
    Low = 3,
    /// Direct + hemisphere stylization mode bypassing multi-bounce IBL and screen-space reflection passes.
    Stylized = 4,
}

/// Curated per-game graphics presets configuring [`PbrRenderConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderPreset {
    /// Maximum photographic fidelity (`Ultra` tier, 256px IBL, anisotropy, detail maps, GTAO, SSR, PCSS).
    UltraPhotoreal,
    /// Recommended desktop balance (`High` tier, 128px IBL, normal/detail/anisotropy/multi-scattering/clear-coat).
    #[default]
    BalancedPbr,
    /// Lightweight non-photorealistic stylized rendering bypassing heavy physically-based passes.
    StylizedLightweight,
    /// High-FPS low-power profile (`Low` tier, 64px IBL, single-scatter direct lighting).
    MobileFast,
}

/// Bitmask controlling optional PBR lighting subsystems evaluated on GPU in `@group(0) @binding(1)`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PbrFeatureFlags(u32);

impl PbrFeatureFlags {
    /// Empty feature mask (direct directional + point lighting only).
    pub const NONE: Self = Self(0);
    /// Image-Based Lighting (diffuse irradiance + split-sum prefiltered specular).
    pub const IBL: Self = Self(1 << 0);
    /// Tangent-space normal perturbation via MikkTSpace TBN frame.
    pub const NORMAL_MAPPING: Self = Self(1 << 1);
    /// Screen-space Ground Truth Ambient Occlusion pass.
    pub const GTAO: Self = Self(1 << 2);
    /// Hierarchical-Z Screen Space Reflections pass.
    pub const SSR: Self = Self(1 << 3);
    /// Anisotropic GGX specular lobe along surface tangent/bitangent.
    pub const ANISOTROPY: Self = Self(1 << 4);
    /// Dual-lobe clear-coat top dielectric layer.
    pub const CLEAR_COAT: Self = Self(1 << 5);
    /// High-frequency secondary detail albedo and detail normal modulation.
    pub const DETAIL_MAPS: Self = Self(1 << 6);
    /// Variable-penumbra soft shadow filtering.
    pub const PCSS_SHADOWS: Self = Self(1 << 7);
    /// Kulla-Conty / Fdez-Aguera multi-scattering GGX energy compensation.
    pub const MULTI_SCATTERING: Self = Self(1 << 8);
    /// Geometric screen-space derivative Specular Anti-Aliasing (`dpdx`/`dpdy` normal variance).
    pub const SPECULAR_AA: Self = Self(1 << 9);
    /// Extended shading models (`Subsurface` wrap/transmission and `Cloth` Charlie sheen).
    pub const ADVANCED_LOBES: Self = Self(1 << 10);
    /// Bilateral upsampled half-resolution volumetric fog & god-rays pass (Stage 6).
    pub const VOLUMETRIC_FOG: Self = Self(1 << 11);

    /// Wraps raw bitmask bits into [`PbrFeatureFlags`].
    #[inline]
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// Returns the raw integer bitmask written to [`PbrGlobalConfigUniform`].
    #[inline]
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Combines two feature masks using bitwise OR.
    #[inline]
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` when every bit in `flag` is enabled inside `self`.
    #[inline]
    #[must_use]
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Returns the recommended feature mask corresponding to a [`PbrQualityTier`].
    #[must_use]
    pub const fn for_tier(tier: PbrQualityTier) -> Self {
        match tier {
            PbrQualityTier::Ultra => Self(
                Self::IBL.0
                    | Self::NORMAL_MAPPING.0
                    | Self::GTAO.0
                    | Self::SSR.0
                    | Self::ANISOTROPY.0
                    | Self::CLEAR_COAT.0
                    | Self::DETAIL_MAPS.0
                    | Self::PCSS_SHADOWS.0
                    | Self::MULTI_SCATTERING.0
                    | Self::SPECULAR_AA.0
                    | Self::ADVANCED_LOBES.0
                    | Self::VOLUMETRIC_FOG.0,
            ),
            PbrQualityTier::High => Self(
                Self::IBL.0
                    | Self::NORMAL_MAPPING.0
                    | Self::GTAO.0
                    | Self::ANISOTROPY.0
                    | Self::CLEAR_COAT.0
                    | Self::DETAIL_MAPS.0
                    | Self::MULTI_SCATTERING.0
                    | Self::SPECULAR_AA.0
                    | Self::ADVANCED_LOBES.0,
            ),
            PbrQualityTier::Medium => {
                Self(Self::IBL.0 | Self::NORMAL_MAPPING.0 | Self::SPECULAR_AA.0)
            }
            PbrQualityTier::Low => Self(Self::IBL.0),
            PbrQualityTier::Stylized => Self::NONE,
        }
    }
}

/// GPU shader debug visualization channel selector in [`PbrGlobalConfigUniform`].
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PbrDebugView {
    /// Standard full physically based lighting result.
    #[default]
    Lit = 0,
    /// Unshaded base color albedo output.
    Albedo = 1,
    /// World-space surface normal encoded into `[0, 1]`.
    Normals = 2,
    /// Grayscale perceptual roughness buffer.
    Roughness = 3,
    /// Grayscale metallic mask buffer.
    Metallic = 4,
    /// Combined static + screen-space ambient occlusion factor.
    AmbientOcclusion = 5,
    /// Isolated indirect IBL irradiance and specular reflection contribution.
    IblOnly = 6,
    /// Self-illuminated emissive channel output.
    Emissive = 7,
    /// Isolated screen-space GTAO occlusion factor.
    GtaoOnly = 8,
    /// Isolated screen-space SSR reflection buffer.
    SsrOnly = 9,
    /// Directional shadow map cascade assignment color visualization.
    ShadowCascades = 10,
}

/// Optional per-game PBR feature configuration compiled into [`PbrGlobalConfigUniform`].
///
/// Allows games to run full photorealistic multi-scattering PBR, lightweight mobile PBR, or
/// stylized shading without duplicating render pipelines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PbrRenderConfig {
    /// Coarse shader tier controlling structural branching in `shader.wgsl`.
    pub quality_tier: PbrQualityTier,
    /// Enables procedural sky Split-Sum IBL and local `ReflectionProbe` sampling.
    pub ibl_enabled: bool,
    /// Global scalar multiplier applied to indirect IBL irradiance and reflections (`>= 0.0`).
    pub ibl_intensity: f32,
    /// Cubemap face resolution used when capturing global sky IBL.
    pub ibl_resolution: IblResolution,
    /// Enables MikkTSpace tangent-space normal map perturbation.
    pub normal_mapping_enabled: bool,
    /// Enables high-frequency secondary detail albedo & RNM detail normal blending.
    pub detail_maps_enabled: bool,
    /// Enables anisotropic GGX elongation along surface tangent/bitangent axes.
    pub anisotropy_enabled: bool,
    /// Enables screen-space derivative normal variance Specular Anti-Aliasing.
    pub specular_aa_enabled: bool,
    /// Enables multi-scattering GGX energy compensation for rough surfaces and metals.
    pub multi_scattering_enabled: bool,
    /// Enables extended material lobes (`ClearCoat`, `Subsurface`, `Cloth`).
    pub advanced_lobes_enabled: bool,
    /// Enables screen-space GTAO integration when active in Stage 5+.
    pub gtao_enabled: bool,
    /// World-space sampling radius in meters for GTAO horizon search (`[0.05, 8.0]`).
    pub gtao_radius: f32,
    /// Blend intensity scalar for GTAO contact occlusion (`[0.0, 2.0]`).
    pub gtao_intensity: f32,
    /// Per-pixel horizon integration step budget (`2..=16`).
    pub gtao_steps: u32,
    /// Enables Hi-Z screen-space reflections when active in Stage 5+.
    pub ssr_enabled: bool,
    /// Maximum perceptual roughness cutoff eligible for SSR tracing (`[0.04, 1.0]`).
    pub ssr_max_roughness: f32,
    /// Maximum hierarchical raymarch steps in the Hi-Z MIN pyramid (`8..=96`).
    pub ssr_max_steps: u32,
    /// Blend intensity scalar applied over prefiltered IBL specular reflections (`[0.0, 2.0]`).
    pub ssr_intensity: f32,
    /// Enables distance-aware soft blocker-search PCF/PCSS shadows when active in Stage 6+.
    pub pcss_shadows_enabled: bool,
    /// Enables half-resolution CSM-shadowed volumetric fog & god-rays with bilateral upsampling.
    pub volumetric_fog_enabled: bool,
    /// Base extinction density for volumetric raymarching (`[0.0, 0.25]`).
    pub volumetric_density: f32,
    /// Henyey-Greenstein forward scattering phase anisotropy (`[-0.85, 0.85]`).
    pub volumetric_anisotropy: f32,
    /// Raymarch integration step count per half-resolution pixel (`8..=48`).
    pub volumetric_steps: u32,
    /// Direct sunlight scattering boost producing atmospheric light shafts (`[0.0, 4.0]`).
    pub god_rays_intensity: f32,
    /// Viewport shader diagnostic output channel.
    pub debug_view: PbrDebugView,
}

impl Default for PbrRenderConfig {
    fn default() -> Self {
        Self::from_preset(RenderPreset::BalancedPbr)
    }
}

impl PbrRenderConfig {
    /// Builds a [`PbrRenderConfig`] calibrated for a target game [`RenderPreset`].
    #[must_use]
    pub const fn from_preset(preset: RenderPreset) -> Self {
        match preset {
            RenderPreset::UltraPhotoreal => Self {
                quality_tier: PbrQualityTier::Ultra,
                ibl_enabled: true,
                ibl_intensity: 1.0,
                ibl_resolution: IblResolution::High256,
                normal_mapping_enabled: true,
                detail_maps_enabled: true,
                anisotropy_enabled: true,
                specular_aa_enabled: true,
                multi_scattering_enabled: true,
                advanced_lobes_enabled: true,
                gtao_enabled: true,
                gtao_radius: 0.75,
                gtao_intensity: 1.0,
                gtao_steps: 12,
                ssr_enabled: true,
                ssr_max_roughness: 0.50,
                ssr_max_steps: 64,
                ssr_intensity: 1.0,
                pcss_shadows_enabled: true,
                volumetric_fog_enabled: true,
                volumetric_density: DEFAULT_VOLUMETRIC_DENSITY,
                volumetric_anisotropy: 0.65,
                volumetric_steps: 24,
                god_rays_intensity: 1.0,
                debug_view: PbrDebugView::Lit,
            },
            RenderPreset::BalancedPbr => Self {
                quality_tier: PbrQualityTier::High,
                ibl_enabled: true,
                ibl_intensity: 1.0,
                ibl_resolution: IblResolution::Medium128,
                normal_mapping_enabled: true,
                detail_maps_enabled: true,
                anisotropy_enabled: true,
                specular_aa_enabled: true,
                multi_scattering_enabled: true,
                advanced_lobes_enabled: true,
                gtao_enabled: true,
                gtao_radius: 0.75,
                gtao_intensity: 1.0,
                gtao_steps: 8,
                ssr_enabled: false,
                ssr_max_roughness: 0.45,
                ssr_max_steps: 48,
                ssr_intensity: 1.0,
                pcss_shadows_enabled: false,
                volumetric_fog_enabled: false,
                volumetric_density: DEFAULT_VOLUMETRIC_DENSITY,
                volumetric_anisotropy: 0.65,
                volumetric_steps: 24,
                god_rays_intensity: 1.0,
                debug_view: PbrDebugView::Lit,
            },
            RenderPreset::StylizedLightweight => Self {
                quality_tier: PbrQualityTier::Stylized,
                ibl_enabled: false,
                ibl_intensity: 1.0,
                ibl_resolution: IblResolution::Low64,
                normal_mapping_enabled: false,
                detail_maps_enabled: false,
                anisotropy_enabled: false,
                specular_aa_enabled: false,
                multi_scattering_enabled: false,
                advanced_lobes_enabled: false,
                gtao_enabled: false,
                gtao_radius: 0.75,
                gtao_intensity: 1.0,
                gtao_steps: 6,
                ssr_enabled: false,
                ssr_max_roughness: 0.45,
                ssr_max_steps: 32,
                ssr_intensity: 1.0,
                pcss_shadows_enabled: false,
                volumetric_fog_enabled: false,
                volumetric_density: DEFAULT_VOLUMETRIC_DENSITY,
                volumetric_anisotropy: 0.65,
                volumetric_steps: 16,
                god_rays_intensity: 1.0,
                debug_view: PbrDebugView::Lit,
            },
            RenderPreset::MobileFast => Self {
                quality_tier: PbrQualityTier::Low,
                ibl_enabled: true,
                ibl_intensity: 1.0,
                ibl_resolution: IblResolution::Low64,
                normal_mapping_enabled: false,
                detail_maps_enabled: false,
                anisotropy_enabled: false,
                specular_aa_enabled: false,
                multi_scattering_enabled: false,
                advanced_lobes_enabled: false,
                gtao_enabled: false,
                gtao_radius: 0.75,
                gtao_intensity: 1.0,
                gtao_steps: 4,
                ssr_enabled: false,
                ssr_max_roughness: 0.35,
                ssr_max_steps: 24,
                ssr_intensity: 1.0,
                pcss_shadows_enabled: false,
                volumetric_fog_enabled: false,
                volumetric_density: DEFAULT_VOLUMETRIC_DENSITY,
                volumetric_anisotropy: 0.65,
                volumetric_steps: 16,
                god_rays_intensity: 1.0,
                debug_view: PbrDebugView::Lit,
            },
        }
    }

    /// Returns a copy with all continuous scalars clamped to finite physical bounds.
    ///
    /// Clamps `ibl_intensity in [0, 8]`, `gtao_radius in [0.05, 8.0]`, `gtao_intensity in [0, 2]`,
    /// `gtao_steps in 2..=16`, `ssr_max_roughness in [0.04, 1.0]`, `ssr_max_steps in 8..=96`,
    /// `ssr_intensity in [0, 2]`, `volumetric_density in [0, 0.25]`,
    /// `volumetric_anisotropy in [-0.85, 0.85]`, `volumetric_steps in 8..=48`,
    /// and `god_rays_intensity in [0, 4]`.
    #[must_use]
    pub const fn sanitized(&self) -> Self {
        let ibl_intensity = if self.ibl_intensity.is_finite() {
            self.ibl_intensity.clamp(0.0, 8.0)
        } else {
            1.0
        };
        let gtao_radius = if self.gtao_radius.is_finite() {
            self.gtao_radius.clamp(0.05, 8.0)
        } else {
            0.75
        };
        let gtao_intensity = if self.gtao_intensity.is_finite() {
            self.gtao_intensity.clamp(0.0, 2.0)
        } else {
            1.0
        };
        let gtao_steps = if self.gtao_steps < 2 {
            2
        } else if self.gtao_steps > 16 {
            16
        } else {
            self.gtao_steps
        };
        let ssr_max_roughness = if self.ssr_max_roughness.is_finite() {
            self.ssr_max_roughness.clamp(0.04, 1.0)
        } else {
            0.45
        };
        let ssr_max_steps = if self.ssr_max_steps < 8 {
            8
        } else if self.ssr_max_steps > 96 {
            96
        } else {
            self.ssr_max_steps
        };
        let ssr_intensity = if self.ssr_intensity.is_finite() {
            self.ssr_intensity.clamp(0.0, 2.0)
        } else {
            1.0
        };
        let volumetric_density = if self.volumetric_density.is_finite() {
            self.volumetric_density.clamp(0.0, 0.25)
        } else {
            DEFAULT_VOLUMETRIC_DENSITY
        };
        let volumetric_anisotropy = if self.volumetric_anisotropy.is_finite() {
            self.volumetric_anisotropy.clamp(-0.85, 0.85)
        } else {
            0.65
        };
        let volumetric_steps = if self.volumetric_steps < 8 {
            8
        } else if self.volumetric_steps > 48 {
            48
        } else {
            self.volumetric_steps
        };
        let god_rays_intensity = if self.god_rays_intensity.is_finite() {
            self.god_rays_intensity.clamp(0.0, 4.0)
        } else {
            1.0
        };
        Self {
            ibl_intensity,
            gtao_radius,
            gtao_intensity,
            gtao_steps,
            ssr_max_roughness,
            ssr_max_steps,
            ssr_intensity,
            volumetric_density,
            volumetric_anisotropy,
            volumetric_steps,
            god_rays_intensity,
            ..*self
        }
    }

    /// Packs enabled boolean subsystem toggles into a GPU [`PbrFeatureFlags`] bitmask.
    #[must_use]
    pub const fn feature_flags(&self) -> PbrFeatureFlags {
        let mut bits = 0u32;
        if self.ibl_enabled {
            bits |= PbrFeatureFlags::IBL.bits();
        }
        if self.normal_mapping_enabled {
            bits |= PbrFeatureFlags::NORMAL_MAPPING.bits();
        }
        if self.gtao_enabled {
            bits |= PbrFeatureFlags::GTAO.bits();
        }
        if self.ssr_enabled {
            bits |= PbrFeatureFlags::SSR.bits();
        }
        if self.anisotropy_enabled {
            bits |= PbrFeatureFlags::ANISOTROPY.bits();
        }
        if self.advanced_lobes_enabled {
            bits |= PbrFeatureFlags::CLEAR_COAT.bits() | PbrFeatureFlags::ADVANCED_LOBES.bits();
        }
        if self.detail_maps_enabled {
            bits |= PbrFeatureFlags::DETAIL_MAPS.bits();
        }
        if self.pcss_shadows_enabled {
            bits |= PbrFeatureFlags::PCSS_SHADOWS.bits();
        }
        if self.multi_scattering_enabled {
            bits |= PbrFeatureFlags::MULTI_SCATTERING.bits();
        }
        if self.specular_aa_enabled {
            bits |= PbrFeatureFlags::SPECULAR_AA.bits();
        }
        if self.volumetric_fog_enabled {
            bits |= PbrFeatureFlags::VOLUMETRIC_FOG.bits();
        }
        PbrFeatureFlags::from_bits(bits)
    }

    /// Converts this configuration into a WGSL-aligned [`PbrGlobalConfigUniform`].
    #[must_use]
    pub const fn to_global_uniform(
        &self,
        max_reflection_mip: f32,
        gtao_strength: f32,
        ssr_strength: f32,
    ) -> PbrGlobalConfigUniform {
        let clean = self.sanitized();
        let mip = if max_reflection_mip.is_finite() {
            max_reflection_mip.clamp(0.0, 8.0)
        } else {
            (PREFILTER_MIP_COUNT - 1) as f32
        };
        let gtao = if clean.gtao_enabled && gtao_strength.is_finite() {
            gtao_strength.clamp(0.0, 2.0)
        } else {
            0.0
        };
        let ssr = if clean.ssr_enabled && ssr_strength.is_finite() {
            ssr_strength.clamp(0.0, 2.0)
        } else {
            0.0
        };
        PbrGlobalConfigUniform {
            quality_tier: clean.quality_tier as u32,
            feature_flags: clean.feature_flags().bits(),
            debug_view: clean.debug_view as u32,
            ibl_intensity: if clean.ibl_enabled {
                clean.ibl_intensity
            } else {
                0.0
            },
            max_reflection_mip: mip,
            gtao_strength: gtao,
            ssr_strength: ssr,
            _padding: 0,
        }
    }
}

/// Global PBR runtime quality and feature toggle uniform bound at `@group(0) @binding(1)`.
///
/// Exact 32-byte alignment matching WGSL uniform layout rules (`2 x vec4`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PbrGlobalConfigUniform {
    /// Active [`PbrQualityTier`] discriminant (`0..=4`).
    pub quality_tier: u32,
    /// Enabled [`PbrFeatureFlags`] bitmask.
    pub feature_flags: u32,
    /// Active [`PbrDebugView`] visualization override (`0 = Lit`).
    pub debug_view: u32,
    /// Global multiplier for indirect IBL contribution (`default = 1.0`).
    pub ibl_intensity: f32,
    /// Maximum mip index of the prefiltered specular environment cubemap (`mip_count - 1`).
    pub max_reflection_mip: f32,
    /// Screen-space GTAO intensity scalar (`0.0` while inactive).
    pub gtao_strength: f32,
    /// Screen-space SSR intensity scalar (`0.0` while inactive).
    pub ssr_strength: f32,
    /// Reserved alignment padding keeping total struct size a multiple of 16 bytes.
    pub _padding: u32,
}

impl Default for PbrGlobalConfigUniform {
    fn default() -> Self {
        PbrRenderConfig::default().to_global_uniform((PREFILTER_MIP_COUNT - 1) as f32, 0.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PbrFeatureFlags, PbrGlobalConfigUniform, PbrQualityTier, PbrRenderConfig, RenderPreset,
    };

    #[test]
    fn test_pbr_global_config_abi_and_preset_flags() {
        assert_eq!(core::mem::size_of::<PbrGlobalConfigUniform>(), 32);
        assert_eq!(core::mem::size_of::<PbrGlobalConfigUniform>() % 16, 0);

        let ultra = PbrFeatureFlags::for_tier(PbrQualityTier::Ultra);
        let medium = PbrFeatureFlags::for_tier(PbrQualityTier::Medium);
        let stylized = PbrFeatureFlags::for_tier(PbrQualityTier::Stylized);

        assert!(ultra.contains(PbrFeatureFlags::IBL));
        assert!(ultra.contains(PbrFeatureFlags::SSR));
        assert!(ultra.contains(PbrFeatureFlags::GTAO));
        assert!(ultra.contains(PbrFeatureFlags::MULTI_SCATTERING));
        assert!(medium.contains(PbrFeatureFlags::NORMAL_MAPPING));
        assert!(!medium.contains(PbrFeatureFlags::SSR));
        assert_eq!(stylized, PbrFeatureFlags::NONE);

        let balanced = PbrRenderConfig::from_preset(RenderPreset::BalancedPbr);
        let flags = balanced.feature_flags();
        assert!(flags.contains(PbrFeatureFlags::ANISOTROPY));
        assert!(flags.contains(PbrFeatureFlags::MULTI_SCATTERING));
        assert!(flags.contains(PbrFeatureFlags::SPECULAR_AA));
        assert!(!flags.contains(PbrFeatureFlags::SSR));
    }

    #[test]
    fn test_pbr_render_config_sanitizes_malformed_scalars() {
        let broken = PbrRenderConfig {
            ibl_enabled: true,
            ibl_intensity: f32::NAN,
            gtao_enabled: false,
            gtao_radius: -2.0,
            gtao_intensity: f32::INFINITY,
            gtao_steps: 0,
            ssr_enabled: true,
            ssr_max_roughness: 0.0,
            ssr_max_steps: 999,
            ssr_intensity: f32::NAN,
            volumetric_fog_enabled: true,
            volumetric_density: f32::INFINITY,
            volumetric_anisotropy: -5.0,
            volumetric_steps: 999,
            god_rays_intensity: f32::NAN,
            ..PbrRenderConfig::default()
        };
        let clean = broken.sanitized();
        assert_eq!(clean.gtao_radius, 0.05);
        assert_eq!(clean.gtao_intensity, 1.0);
        assert_eq!(clean.gtao_steps, 2);
        assert_eq!(clean.ssr_max_roughness, 0.04);
        assert_eq!(clean.ssr_max_steps, 96);
        assert_eq!(clean.ssr_intensity, 1.0);
        assert_eq!(clean.volumetric_density, super::DEFAULT_VOLUMETRIC_DENSITY);
        assert_eq!(clean.volumetric_anisotropy, -0.85);
        assert_eq!(clean.volumetric_steps, 48);
        assert_eq!(clean.god_rays_intensity, 1.0);
        assert!(
            broken
                .feature_flags()
                .contains(PbrFeatureFlags::VOLUMETRIC_FOG)
        );
        assert_eq!(clean.volumetric_density, super::DEFAULT_VOLUMETRIC_DENSITY);
        assert_eq!(clean.volumetric_anisotropy, -0.85);
        assert_eq!(clean.volumetric_steps, 48);
        assert_eq!(clean.god_rays_intensity, 1.0);
        assert!(
            broken
                .feature_flags()
                .contains(PbrFeatureFlags::VOLUMETRIC_FOG)
        );

        let uniform = broken.to_global_uniform(-4.0, 1.0, f32::INFINITY);
        assert_eq!(uniform.ibl_intensity, 1.0);
        assert_eq!(uniform.max_reflection_mip, 0.0);
        assert_eq!(uniform.gtao_strength, 0.0);
        assert_eq!(uniform.ssr_strength, 0.0);

        let disabled_ibl = PbrRenderConfig {
            ibl_enabled: false,
            ibl_intensity: 5.0,
            ..PbrRenderConfig::default()
        };
        assert_eq!(
            disabled_ibl.to_global_uniform(4.0, 0.0, 0.0).ibl_intensity,
            0.0
        );
    }
}
