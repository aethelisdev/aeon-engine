// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sanitized runtime configuration and GPU uniform payload for Hi-Z `MIN`, GTAO, and SSR passes.

/// Default world-space search radius in meters for GTAO horizon queries.
pub const DEFAULT_GTAO_RADIUS: f32 = 0.75;
/// Default blend intensity for GTAO ambient occlusion.
pub const DEFAULT_GTAO_INTENSITY: f32 = 1.0;
/// Default horizon integration step budget per GTAO pixel.
pub const DEFAULT_GTAO_STEPS: u32 = 8;
/// Default perceptual roughness threshold above which SSR skips tracing.
pub const DEFAULT_SSR_MAX_ROUGHNESS: f32 = 0.45;
/// Default hierarchical Hi-Z raymarch iteration limit for SSR.
pub const DEFAULT_SSR_MAX_STEPS: u32 = 48;
/// Default screen-space thickness threshold in meters separating solid hits from thin occlusion.
pub const DEFAULT_SSR_THICKNESS: f32 = 0.35;

const MAX_HIZ_LEVELS: u32 = 12;

/// Runtime toggles and quality parameters driving Stage 5 pre-pass, Hi-Z, GTAO, and SSR passes.
///
/// When both `gtao_enabled` and `ssr_enabled` are `false`, [`ScreenSpaceConfig::is_active`]
/// returns `false` and the renderer bypasses pre-pass target allocation and GPU dispatch (`0.0 ms`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScreenSpaceConfig {
    /// Enables single-sample GTAO horizon integration + bilateral denoise.
    pub gtao_enabled: bool,
    /// World-space horizon query radius in meters (`[0.05, 8.0]`).
    pub gtao_radius: f32,
    /// Final occlusion blend strength (`[0.0, 2.0]`).
    pub gtao_intensity: f32,
    /// Per-pixel horizon step budget (`2..=16`).
    pub gtao_steps: u32,
    /// Enables Hi-Z screen-space reflection tracing using previous-frame HDR reprojection.
    pub ssr_enabled: bool,
    /// Maximum surface perceptual roughness traced by SSR (`[0.04, 1.0]`).
    pub ssr_max_roughness: f32,
    /// Maximum Hi-Z raymarch step iterations (`8..=96`).
    pub ssr_max_steps: u32,
    /// Final SSR reflection blend intensity (`[0.0, 2.0]`).
    pub ssr_intensity: f32,
    /// Forces `1x` Depth+Normal pre-pass targets to stay active for volumetric bilateral upsampling.
    pub volumetric_prepass_enabled: bool,
}

impl Default for ScreenSpaceConfig {
    fn default() -> Self {
        Self {
            gtao_enabled: true,
            gtao_radius: DEFAULT_GTAO_RADIUS,
            gtao_intensity: DEFAULT_GTAO_INTENSITY,
            gtao_steps: DEFAULT_GTAO_STEPS,
            ssr_enabled: false,
            ssr_max_roughness: DEFAULT_SSR_MAX_ROUGHNESS,
            ssr_max_steps: DEFAULT_SSR_MAX_STEPS,
            ssr_intensity: 1.0,
            volumetric_prepass_enabled: false,
        }
    }
}

impl ScreenSpaceConfig {
    /// Returns a fully disabled configuration incurring `0.0 ms` GPU pre-pass/compute overhead.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            gtao_enabled: false,
            ssr_enabled: false,
            volumetric_prepass_enabled: false,
            ..Self::default_const()
        }
    }

    const fn default_const() -> Self {
        Self {
            gtao_enabled: true,
            gtao_radius: DEFAULT_GTAO_RADIUS,
            gtao_intensity: DEFAULT_GTAO_INTENSITY,
            gtao_steps: DEFAULT_GTAO_STEPS,
            ssr_enabled: false,
            ssr_max_roughness: DEFAULT_SSR_MAX_ROUGHNESS,
            ssr_max_steps: DEFAULT_SSR_MAX_STEPS,
            ssr_intensity: 1.0,
            volumetric_prepass_enabled: false,
        }
    }

    /// Returns `true` when at least one screen-space depth consumer is active.
    #[inline]
    #[must_use]
    pub const fn is_active(self) -> bool {
        let clean = self.sanitized();
        (clean.gtao_enabled && clean.gtao_intensity > 0.0)
            || (clean.ssr_enabled && clean.ssr_intensity > 0.0)
            || clean.volumetric_prepass_enabled
    }

    /// Returns `true` when GTAO horizon tracing and bilateral denoise should run.
    #[inline]
    #[must_use]
    pub const fn is_gtao_active(self) -> bool {
        let clean = self.sanitized();
        clean.gtao_enabled && clean.gtao_intensity > 0.0
    }

    /// Returns `true` when Hi-Z `MIN` SSR raymarching should run.
    #[inline]
    #[must_use]
    pub const fn is_ssr_active(self) -> bool {
        let clean = self.sanitized();
        clean.ssr_enabled && clean.ssr_intensity > 0.0
    }

    /// Clamps every scalar and integer budget to finite physical bounds.
    #[must_use]
    pub const fn sanitized(self) -> Self {
        let gtao_radius = if self.gtao_radius.is_finite() {
            self.gtao_radius.clamp(0.05, 8.0)
        } else {
            DEFAULT_GTAO_RADIUS
        };
        let gtao_intensity = if self.gtao_intensity.is_finite() {
            self.gtao_intensity.clamp(0.0, 2.0)
        } else {
            DEFAULT_GTAO_INTENSITY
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
            DEFAULT_SSR_MAX_ROUGHNESS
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
        Self {
            gtao_enabled: self.gtao_enabled,
            gtao_radius,
            gtao_intensity,
            gtao_steps,
            ssr_enabled: self.ssr_enabled,
            ssr_max_roughness,
            ssr_max_steps,
            ssr_intensity,
            volumetric_prepass_enabled: self.volumetric_prepass_enabled,
        }
    }
}

/// Decoupled camera matrices and eye position passed from the renderer without crate coupling.
#[derive(Copy, Clone, Debug)]
pub struct ScreenSpaceCameraData {
    /// Current frame projection * view matrix.
    pub view_proj: [[f32; 4]; 4],
    /// Inverse view matrix transforming view-space rays to world space.
    pub view_inv: [[f32; 4]; 4],
    /// Inverse projection matrix transforming NDC coordinates to view space.
    pub proj_inv: [[f32; 4]; 4],
    /// Camera eye world-space coordinates (`[x, y, z, 1.0]`).
    pub camera_pos: [f32; 4],
}

/// GPU uniform payload bound at `@group(0) @binding(0)` by GTAO and SSR compute shaders.
///
/// Total size is 336 bytes (exact multiple of 16 bytes, `Pod`/`Zeroable`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ScreenSpaceUniform {
    /// Current frame view-projection matrix.
    pub view_proj: [[f32; 4]; 4],
    /// Previous completed frame view-projection matrix used by SSR reprojection.
    pub prev_view_proj: [[f32; 4]; 4],
    /// Inverse view matrix (`camera -> world`).
    pub view_inv: [[f32; 4]; 4],
    /// Inverse projection matrix (`ndc -> view`).
    pub proj_inv: [[f32; 4]; 4],
    /// `[camera_pos.xyz, top_hiz_mip]`.
    pub camera_pos_hiz: [f32; 4],
    /// `[width, height, 1.0 / width, 1.0 / height]`.
    pub viewport_inv: [f32; 4],
    /// `[gtao_radius, gtao_intensity, gtao_steps as f32, 0.0]`.
    pub gtao_params: [f32; 4],
    /// `[ssr_max_roughness, ssr_max_steps as f32, thickness, ssr_intensity]`.
    pub ssr_params: [f32; 4],
    /// `[gtao_enabled, ssr_enabled, hiz_mip_count, has_prev_hdr]`.
    pub flags: [u32; 4],
}

impl ScreenSpaceUniform {
    /// Assembles a finite, validated GPU uniform buffer payload.
    #[must_use]
    pub fn build(
        camera: &ScreenSpaceCameraData,
        prev_view_proj: [[f32; 4]; 4],
        extent: (u32, u32),
        hiz_mip_count: u32,
        config: ScreenSpaceConfig,
        has_prev_hdr: bool,
    ) -> Self {
        let clean = config.sanitized();
        let w = extent.0.max(1) as f32;
        let h = extent.1.max(1) as f32;
        let mips = hiz_mip_count.max(1);
        Self {
            view_proj: camera.view_proj,
            prev_view_proj,
            view_inv: camera.view_inv,
            proj_inv: camera.proj_inv,
            camera_pos_hiz: [
                camera.camera_pos[0],
                camera.camera_pos[1],
                camera.camera_pos[2],
                (mips - 1) as f32,
            ],
            viewport_inv: [w, h, 1.0 / w, 1.0 / h],
            gtao_params: [
                clean.gtao_radius,
                clean.gtao_intensity,
                clean.gtao_steps as f32,
                0.0,
            ],
            ssr_params: [
                clean.ssr_max_roughness,
                clean.ssr_max_steps as f32,
                DEFAULT_SSR_THICKNESS,
                clean.ssr_intensity,
            ],
            flags: [
                u32::from(clean.is_gtao_active()),
                u32::from(clean.is_ssr_active()),
                mips,
                u32::from(has_prev_hdr),
            ],
        }
    }
}

/// Computes the mip-level count for the full Forward-Z Hi-Z `MIN` pyramid (`>= 1`).
#[must_use]
pub const fn compute_hiz_mip_count(width: u32, height: u32) -> u32 {
    let max_dim = if width > height { width } else { height };
    let safe_dim = if max_dim == 0 { 1 } else { max_dim };
    let levels = 32 - safe_dim.leading_zeros();
    if levels > MAX_HIZ_LEVELS {
        MAX_HIZ_LEVELS
    } else if levels == 0 {
        1
    } else {
        levels
    }
}

/// Returns `(mip_width, mip_height)` at `mip_level` following WebGPU floor-halving semantics (`>= 1`).
#[must_use]
pub const fn compute_hiz_mip_size(width: u32, height: u32, mip_level: u32) -> [u32; 2] {
    let mut w = if width == 0 { 1 } else { width };
    let mut h = if height == 0 { 1 } else { height };
    let mut i = 0;
    while i < mip_level {
        w = if w > 1 { w / 2 } else { 1 };
        h = if h > 1 { h / 2 } else { 1 };
        i += 1;
    }
    [w, h]
}

#[cfg(test)]
mod tests {
    use super::{
        ScreenSpaceCameraData, ScreenSpaceConfig, ScreenSpaceUniform, compute_hiz_mip_count,
        compute_hiz_mip_size,
    };

    #[test]
    fn test_screen_space_uniform_abi_and_hiz_dimensions() {
        assert_eq!(core::mem::size_of::<ScreenSpaceUniform>(), 336);
        assert_eq!(core::mem::size_of::<ScreenSpaceUniform>() % 16, 0);

        assert_eq!(compute_hiz_mip_count(0, 0), 1);
        assert_eq!(compute_hiz_mip_count(1, 1), 1);
        assert_eq!(compute_hiz_mip_count(1280, 720), 11);
        assert_eq!(compute_hiz_mip_size(1280, 720, 0), [1280, 720]);
        assert_eq!(compute_hiz_mip_size(1280, 720, 1), [640, 360]);
        assert_eq!(compute_hiz_mip_size(13, 7, 1), [6, 3]);
        assert_eq!(compute_hiz_mip_size(0, 0, 4), [1, 1]);
    }

    #[test]
    fn test_screen_space_config_sanitizes_malformed_inputs() {
        let broken = ScreenSpaceConfig {
            gtao_enabled: true,
            gtao_radius: f32::NAN,
            gtao_intensity: -1.5,
            gtao_steps: 0,
            ssr_enabled: true,
            ssr_max_roughness: 5.0,
            ssr_max_steps: 999,
            ssr_intensity: f32::INFINITY,
            volumetric_prepass_enabled: false,
        };
        let clean = broken.sanitized();
        assert_eq!(clean.gtao_radius, 0.75);
        assert_eq!(clean.gtao_intensity, 0.0);
        assert_eq!(clean.gtao_steps, 2);
        assert_eq!(clean.ssr_max_roughness, 1.0);
        assert_eq!(clean.ssr_max_steps, 96);
        assert_eq!(clean.ssr_intensity, 1.0);
        assert!(!clean.is_gtao_active());
        assert!(clean.is_ssr_active());

        let cam = ScreenSpaceCameraData {
            view_proj: [[1.0, 0.0, 0.0, 0.0]; 4],
            view_inv: [[1.0, 0.0, 0.0, 0.0]; 4],
            proj_inv: [[1.0, 0.0, 0.0, 0.0]; 4],
            camera_pos: [0.0, 2.0, 5.0, 1.0],
        };
        let u = ScreenSpaceUniform::build(&cam, cam.view_proj, (0, 0), 0, clean, false);
        assert_eq!(u.viewport_inv, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u.flags, [0, 1, 1, 0]);
    }
}
