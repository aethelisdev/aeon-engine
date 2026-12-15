// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sanitized runtime parameters and 16-byte aligned GPU uniform payload for volumetric fog.

/// Default half-resolution extinction density (`1/m`), aligned with clear daylight outdoor
/// atmospheric haze (`2.4 / 800.0 m = 0.003`).
pub const DEFAULT_VOLUMETRIC_DENSITY: f32 = 0.003;
/// Default Henyey-Greenstein forward scattering phase factor (`g`).
pub const DEFAULT_VOLUMETRIC_ANISOTROPY: f32 = 0.65;
/// Default per-pixel volumetric raymarch iteration count.
pub const DEFAULT_VOLUMETRIC_STEPS: u32 = 24;
/// Default direct solar shaft (God Ray) intensity multiplier.
pub const DEFAULT_VOLUMETRIC_GOD_RAYS: f32 = 1.0;

/// Runtime toggles and scattering parameters for Stage 6 volumetric fog & god-rays.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VolumetricConfig {
    /// Enables half-resolution volumetric raymarch + bilateral upsample pass.
    pub enabled: bool,
    /// Base Beer-Lambert extinction density (`[0.0, 0.25]`).
    pub density: f32,
    /// Henyey-Greenstein scattering asymmetry (`[-0.85, 0.85]`).
    pub anisotropy: f32,
    /// Raymarch steps per half-resolution pixel (`8..=48`).
    pub steps: u32,
    /// Sunlight forward scattering boost (`[0.0, 4.0]`).
    pub god_rays_intensity: f32,
    /// Exponential altitude density falloff (`[0.001, 1.0]`).
    pub height_falloff: f32,
    /// World-space reference floor height in meters (`[-500.0, 2000.0]`).
    pub base_height: f32,
    /// Maximum raymarch distance in meters (`[10.0, 220.0]`).
    pub max_distance: f32,
}

impl Default for VolumetricConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            density: DEFAULT_VOLUMETRIC_DENSITY,
            anisotropy: DEFAULT_VOLUMETRIC_ANISOTROPY,
            steps: DEFAULT_VOLUMETRIC_STEPS,
            god_rays_intensity: DEFAULT_VOLUMETRIC_GOD_RAYS,
            height_falloff: 0.045,
            base_height: 0.0,
            max_distance: 180.0,
        }
    }
}

impl VolumetricConfig {
    /// Returns a disabled volumetric configuration incurring `0.0 ms` pass cost.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            density: DEFAULT_VOLUMETRIC_DENSITY,
            anisotropy: DEFAULT_VOLUMETRIC_ANISOTROPY,
            steps: DEFAULT_VOLUMETRIC_STEPS,
            god_rays_intensity: DEFAULT_VOLUMETRIC_GOD_RAYS,
            height_falloff: 0.045,
            base_height: 0.0,
            max_distance: 180.0,
        }
    }

    /// Returns `true` when volumetric raymarching and bilateral upsampling should run.
    #[inline]
    #[must_use]
    pub const fn is_active(self) -> bool {
        let clean = self.sanitized();
        clean.enabled && clean.density > 0.0
    }

    /// Clamps every continuous scalar and step budget to safe physical bounds.
    #[must_use]
    pub const fn sanitized(self) -> Self {
        let density = if self.density.is_finite() {
            self.density.clamp(0.0, 0.25)
        } else {
            DEFAULT_VOLUMETRIC_DENSITY
        };
        let anisotropy = if self.anisotropy.is_finite() {
            self.anisotropy.clamp(-0.85, 0.85)
        } else {
            DEFAULT_VOLUMETRIC_ANISOTROPY
        };
        let steps = if self.steps < 8 {
            8
        } else if self.steps > 48 {
            48
        } else {
            self.steps
        };
        let god_rays_intensity = if self.god_rays_intensity.is_finite() {
            self.god_rays_intensity.clamp(0.0, 4.0)
        } else {
            DEFAULT_VOLUMETRIC_GOD_RAYS
        };
        let height_falloff = if self.height_falloff.is_finite() {
            self.height_falloff.clamp(0.001, 1.0)
        } else {
            0.045
        };
        let base_height = if self.base_height.is_finite() {
            self.base_height.clamp(-500.0, 2000.0)
        } else {
            0.0
        };
        let max_distance = if self.max_distance.is_finite() {
            self.max_distance.clamp(10.0, 220.0)
        } else {
            180.0
        };
        Self {
            enabled: self.enabled,
            density,
            anisotropy,
            steps,
            god_rays_intensity,
            height_falloff,
            base_height,
            max_distance,
        }
    }
}

/// Decoupled camera, sun, fog, and CSM cascade inputs passed from `ae_renderer`.
#[derive(Copy, Clone, Debug)]
pub struct VolumetricLightInputs {
    pub view_proj: [[f32; 4]; 4],
    pub view_inv: [[f32; 4]; 4],
    pub proj_inv: [[f32; 4]; 4],
    pub cascade_matrices: [[[f32; 4]; 4]; 4],
    pub cascade_splits: [f32; 4],
    pub camera_pos: [f32; 3],
    pub shadow_bias: f32,
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub cascade_count: u32,
    pub shadow_enabled: bool,
}

/// 576-byte WebGPU-aligned GPU uniform buffer payload for Stage 6 volumetric fog shaders.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VolumetricUniform {
    pub view_proj: [[f32; 4]; 4],
    pub view_inv: [[f32; 4]; 4],
    pub proj_inv: [[f32; 4]; 4],
    pub cascade_matrices: [[[f32; 4]; 4]; 4],
    pub cascade_splits: [f32; 4],
    pub camera_pos_shadow: [f32; 4],
    pub sun_dir_density: [f32; 4],
    pub sun_color_aniso: [f32; 4],
    pub fog_color_dist: [f32; 4],
    pub height_godray_steps: [f32; 4],
    pub full_half_dims: [f32; 4],
    pub flags: [u32; 4],
}

impl VolumetricUniform {
    /// Builds a sanitized GPU uniform payload from camera, light/CSM inputs, and volumetric settings.
    #[must_use]
    pub fn build(
        inputs: &VolumetricLightInputs,
        full_extent: (u32, u32),
        config: VolumetricConfig,
    ) -> Self {
        let clean = config.sanitized();
        let fw = full_extent.0.max(1);
        let fh = full_extent.1.max(1);
        let (hw, hh) = compute_volumetric_extent(fw, fh);
        let bias = if inputs.shadow_bias.is_finite() && inputs.shadow_bias >= 0.0 {
            inputs.shadow_bias
        } else {
            0.005
        };
        Self {
            view_proj: inputs.view_proj,
            view_inv: inputs.view_inv,
            proj_inv: inputs.proj_inv,
            cascade_matrices: inputs.cascade_matrices,
            cascade_splits: inputs.cascade_splits,
            camera_pos_shadow: [
                inputs.camera_pos[0],
                inputs.camera_pos[1],
                inputs.camera_pos[2],
                bias,
            ],
            sun_dir_density: [
                inputs.sun_direction[0],
                inputs.sun_direction[1],
                inputs.sun_direction[2],
                clean.density,
            ],
            sun_color_aniso: [
                inputs.sun_color[0],
                inputs.sun_color[1],
                inputs.sun_color[2],
                clean.anisotropy,
            ],
            fog_color_dist: [
                inputs.fog_color[0],
                inputs.fog_color[1],
                inputs.fog_color[2],
                clean.max_distance,
            ],
            height_godray_steps: [
                clean.height_falloff,
                clean.base_height,
                clean.god_rays_intensity,
                clean.steps as f32,
            ],
            full_half_dims: [fw as f32, fh as f32, hw as f32, hh as f32],
            flags: [
                u32::from(clean.is_active()),
                u32::from(inputs.shadow_enabled),
                inputs.cascade_count.clamp(1, 4),
                0,
            ],
        }
    }
}

/// Computes half-resolution volumetric target dimensions (`>= 1`).
#[must_use]
pub const fn compute_volumetric_extent(full_width: u32, full_height: u32) -> (u32, u32) {
    let w = if full_width == 0 { 1 } else { full_width };
    let h = if full_height == 0 { 1 } else { full_height };
    (w.div_ceil(2), h.div_ceil(2))
}

/// Estimates VRAM footprint (bytes) of the half-resolution `Rgba16Float` volumetric target.
#[must_use]
pub fn estimate_volumetric_vram_bytes(full_width: u32, full_height: u32) -> usize {
    let (hw, hh) = compute_volumetric_extent(full_width, full_height);
    (hw as usize).saturating_mul(hh as usize).saturating_mul(8)
}

#[cfg(test)]
mod tests {
    use super::{
        VolumetricConfig, VolumetricLightInputs, VolumetricUniform, compute_volumetric_extent,
        estimate_volumetric_vram_bytes,
    };

    #[test]
    fn test_volumetric_uniform_abi_and_boundary_sanitization() {
        assert_eq!(core::mem::size_of::<VolumetricUniform>(), 576);
        assert_eq!(core::mem::size_of::<VolumetricUniform>() % 16, 0);

        assert_eq!(compute_volumetric_extent(0, 0), (1, 1));
        assert_eq!(compute_volumetric_extent(1280, 720), (640, 360));
        assert_eq!(compute_volumetric_extent(1281, 721), (641, 361));
        assert!(estimate_volumetric_vram_bytes(1280, 720) > 0);

        let broken = VolumetricConfig {
            enabled: true,
            density: f32::NAN,
            anisotropy: 5.0,
            steps: 1,
            god_rays_intensity: -2.0,
            height_falloff: f32::NEG_INFINITY,
            base_height: 99999.0,
            max_distance: 2.0,
        };
        let clean = broken.sanitized();
        assert_eq!(clean.density, super::DEFAULT_VOLUMETRIC_DENSITY);
        assert_eq!(clean.anisotropy, 0.85);
        assert_eq!(clean.steps, 8);
        assert_eq!(clean.god_rays_intensity, 0.0);
        assert_eq!(clean.height_falloff, 0.045);
        assert_eq!(clean.base_height, 2000.0);
        assert_eq!(clean.max_distance, 10.0);

        let inputs = VolumetricLightInputs {
            view_proj: [[1.0, 0.0, 0.0, 0.0]; 4],
            view_inv: [[1.0, 0.0, 0.0, 0.0]; 4],
            proj_inv: [[1.0, 0.0, 0.0, 0.0]; 4],
            cascade_matrices: [[[1.0, 0.0, 0.0, 0.0]; 4]; 4],
            cascade_splits: [4.0, 15.0, 50.0, 150.0],
            camera_pos: [0.0, 2.0, 5.0],
            shadow_bias: f32::NAN,
            sun_direction: [0.0, 1.0, 0.0],
            sun_color: [3.0, 3.0, 3.0],
            fog_color: [0.4, 0.5, 0.7],
            cascade_count: 99,
            shadow_enabled: true,
        };
        let u = VolumetricUniform::build(&inputs, (0, 0), clean);
        assert_eq!(u.full_half_dims, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u.camera_pos_shadow[3], 0.005);
        assert_eq!(u.flags, [1, 1, 4, 0]);
    }
}
