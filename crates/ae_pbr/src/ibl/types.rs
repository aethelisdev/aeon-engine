// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data layouts, cubemap projection math, parallax box-projection helpers, and environment
//! dirty-tracking signatures for Split-Sum Image-Based Lighting (IBL).

use ae_light::SkyUniform;

/// Resolution per edge of the precomputed 2D BRDF integration LUT (`128x128`).
pub const BRDF_LUT_SIZE: u32 = 128;
/// Default resolution per cubemap face for the procedural sky capture (`128x128`).
pub const DEFAULT_SKY_CUBEMAP_SIZE: u32 = 128;
/// Resolution per cubemap face for cosine-weighted diffuse irradiance (`32x32`).
pub const IRRADIANCE_SIZE: u32 = 32;
/// Base resolution (mip 0) per cubemap face for GGX prefiltered specular (`128x128`).
pub const PREFILTER_SIZE: u32 = 128;
/// Number of roughness mip levels generated in prefiltered specular cubemaps (`roughness 0.0..=1.0`).
pub const PREFILTER_MIP_COUNT: u32 = 5;

/// Configurable quality preset controlling sky cubemap capture resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IblResolution {
    /// Lightweight `64x64` cubemap capture per face.
    Low64 = 64,
    /// Balanced `128x128` cubemap capture per face.
    #[default]
    Medium128 = 128,
    /// High-resolution `256x256` cubemap capture per face.
    High256 = 256,
}

impl IblResolution {
    /// Returns the edge size in pixels (`64`, `128`, or `256`).
    #[inline]
    #[must_use]
    pub const fn pixels(self) -> u32 {
        self as u32
    }
}

/// Small 16-byte uniform selecting the active cubemap face index (`0..=5`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CubeFaceUniform {
    /// Cubemap face layer (`0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z`).
    pub face_index: u32,
    pub _pad0: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

/// 16-byte uniform controlling face index and roughness level during GGX prefilter convolution.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CubePrefilterUniform {
    /// Cubemap face layer (`0..=5`).
    pub face_index: u32,
    /// Normalized perceptual roughness in `[0.0, 1.0]` for the current mip level.
    pub roughness: f32,
    /// Width/height of the source environment cubemap face in pixels.
    pub env_resolution: f32,
    /// Maximum mip index available on `env_cube` for Karis solid-angle mip filtering.
    pub max_env_mip: f32,
}

/// 16-byte uniform controlling face index and texel delta during cubemap mip downsampling.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CubeDownsampleUniform {
    /// Cubemap face layer (`0..=5`).
    pub face_index: u32,
    /// Normalized clip-space neighborhood half-texel step for bilinear box filtering.
    pub texel_delta: f32,
    pub _pad0: f32,
    pub _pad1: f32,
}

/// 64-byte uniform bound at `@group(1) @binding(8)` describing global sky fallback vs local
/// [`ae_plugin_api::ReflectionProbe`] parallax box-projection volumes.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ReflectionProbeUniform {
    /// World-space capture center `(xyz)` and spherical radius `(w)`.
    pub center_radius: [f32; 4],
    /// Volume AABB minimum `(xyz)` and local probe enable toggle (`w`: `0.0` global, `1.0` local).
    pub box_min_enabled: [f32; 4],
    /// Volume AABB maximum `(xyz)` and probe intensity multiplier `(w)`.
    pub box_max_intensity: [f32; 4],
    /// Packed probe metadata: `[box_projection (0|1), shape (0=Box|1=Sphere), blend_distance, 0.0]`.
    pub params: [f32; 4],
}

impl Default for ReflectionProbeUniform {
    fn default() -> Self {
        Self::global_sky()
    }
}

impl ReflectionProbeUniform {
    /// Returns the neutral descriptor used for global infinite sky IBL (`box_min_enabled.w = 0.0`).
    #[inline]
    #[must_use]
    pub const fn global_sky() -> Self {
        Self {
            center_radius: [0.0, 0.0, 0.0, 0.0],
            box_min_enabled: [0.0, 0.0, 0.0, 0.0],
            box_max_intensity: [0.0, 0.0, 0.0, 1.0],
            params: [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Constructs a local [`ReflectionProbeUniform`] from world center and sanitized probe parameters.
    #[must_use]
    pub fn from_probe(center: [f32; 3], probe: &ae_plugin_api::ReflectionProbe) -> Self {
        let s = probe.sanitized();
        let ex = s.extents[0];
        let ey = s.extents[1];
        let ez = s.extents[2];
        Self {
            center_radius: [center[0], center[1], center[2], ex],
            box_min_enabled: [center[0] - ex, center[1] - ey, center[2] - ez, 1.0],
            box_max_intensity: [center[0] + ex, center[1] + ey, center[2] + ez, s.intensity],
            params: [
                if s.box_projection { 1.0 } else { 0.0 },
                s.shape as u32 as f32,
                s.blend_distance,
                0.0,
            ],
        }
    }
}

/// Bit-exact cache signature covering all time-invariant fields of [`SkyUniform`] plus target resolution.
///
/// Ignoring animated `time` prevents costly cubemap re-convolution when clouds drift frame-to-frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EnvironmentSignature {
    words: [u32; 26],
    resolution: u32,
}

impl EnvironmentSignature {
    /// Captures an [`EnvironmentSignature`] from `sky` and cubemap edge `resolution`.
    #[must_use]
    pub fn from_sky(sky: &SkyUniform, resolution: u32) -> Self {
        let f = |v: f32| if v.is_finite() { v.to_bits() } else { 0 };
        Self {
            words: [
                f(sky.sun_direction[0]),
                f(sky.sun_direction[1]),
                f(sky.sun_direction[2]),
                f(sky.sun_color[0]),
                f(sky.sun_color[1]),
                f(sky.sun_color[2]),
                f(sky.sun_color[3]),
                f(sky.horizon_color[0]),
                f(sky.horizon_color[1]),
                f(sky.horizon_color[2]),
                f(sky.zenith_color[0]),
                f(sky.zenith_color[1]),
                f(sky.zenith_color[2]),
                f(sky.atmosphere_density),
                f(sky.ozone_density),
                f(sky.sun_disc_size),
                f(sky.sun_glow_strength),
                f(sky.cloud_coverage),
                f(sky.cloud_density),
                f(sky.cloud_speed),
                f(sky.cloud_evolution),
                f(sky.cloud_altitude),
                f(sky.cloud_thickness),
                sky.sky_quality_mode,
                resolution,
                0,
            ],
            resolution,
        }
    }
}

/// Computes the WGPU 90-degree perspective view-projection matrix (`[[f32; 4]; 4]`) aligned with
/// hardware cubemap face `0..=5` (`+X, -X, +Y, -Y, +Z, -Z`) from `eye`.
///
/// Uses exact cubemap basis vectors `[R, U, -F]` matching WebGPU `textureSample(cube, s, dir)`
/// texel orientation across every face.
#[must_use]
pub fn cubemap_face_view_proj(eye: [f32; 3], face: usize, near: f32, far: f32) -> [[f32; 4]; 4] {
    let (r, u, f) = match face {
        0 => (
            [0.0_f32, 0.0, -1.0],
            [0.0_f32, 1.0, 0.0],
            [1.0_f32, 0.0, 0.0],
        ),
        1 => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
        2 => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        3 => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        4 => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        _ => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
    };
    let dot3 = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let back = [-f[0], -f[1], -f[2]];
    let view = cgmath::Matrix4::new(
        r[0],
        u[0],
        back[0],
        0.0,
        r[1],
        u[1],
        back[1],
        0.0,
        r[2],
        u[2],
        back[2],
        0.0,
        -dot3(r, eye),
        -dot3(u, eye),
        -dot3(back, eye),
        1.0,
    );
    let safe_near = near.max(0.01);
    let safe_far = far.max(safe_near + 1.0);
    let proj = ae_camera::OPENGL_TO_WGPU_MATRIX
        * cgmath::perspective(cgmath::Deg(90.0), 1.0, safe_near, safe_far);
    (proj * view).into()
}

/// CPU reference implementation of box-projected parallax reflection correction matching WGSL.
///
/// Intersects ray `(world_pos, reflection)` against the probe AABB `[box_min, box_max]` and
/// returns the re-centered direction from `probe_center` toward the intersection point.
#[must_use]
pub fn parallax_correct_reflection(
    world_pos: [f32; 3],
    reflection: [f32; 3],
    probe_center: [f32; 3],
    box_min: [f32; 3],
    box_max: [f32; 3],
) -> [f32; 3] {
    let mut tmax = [0.0_f32; 3];
    for axis in 0..3 {
        let dir = if reflection[axis].abs() < 1e-5 {
            if reflection[axis].is_sign_negative() {
                -1e-5
            } else {
                1e-5
            }
        } else {
            reflection[axis]
        };
        let inv = dir.recip();
        let t1 = (box_max[axis] - world_pos[axis]) * inv;
        let t2 = (box_min[axis] - world_pos[axis]) * inv;
        tmax[axis] = t1.max(t2);
    }
    let t_hit = tmax[0].min(tmax[1]).min(tmax[2]);
    let hit = [
        world_pos[0] + reflection[0] * t_hit - probe_center[0],
        world_pos[1] + reflection[1] * t_hit - probe_center[1],
        world_pos[2] + reflection[2] * t_hit - probe_center[2],
    ];
    let len_sq = hit[0] * hit[0] + hit[1] * hit[1] + hit[2] * hit[2];
    if !len_sq.is_finite() || len_sq < 1e-12 {
        return reflection;
    }
    let inv_len = len_sq.sqrt().recip();
    [hit[0] * inv_len, hit[1] * inv_len, hit[2] * inv_len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ibl_uniform_abi_sizes_and_alignment() {
        assert_eq!(core::mem::size_of::<CubeFaceUniform>(), 16);
        assert_eq!(core::mem::size_of::<CubePrefilterUniform>(), 16);
        assert_eq!(core::mem::size_of::<ReflectionProbeUniform>(), 64);
    }

    #[test]
    fn test_cubemap_face_view_proj_maps_face_directions_to_expected_ndc() {
        let eye = [2.0_f32, -1.0, 4.0];
        let bases = [
            (
                [0.0_f32, 0.0, -1.0],
                [0.0_f32, 1.0, 0.0],
                [1.0_f32, 0.0, 0.0],
            ),
            ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
        ];
        for (face, (r, u, f)) in bases.iter().enumerate() {
            let vp = cgmath::Matrix4::from(cubemap_face_view_proj(eye, face, 0.1, 100.0));
            let world_pt = cgmath::Vector4::new(
                eye[0] + f[0] + 0.5 * r[0] + 0.25 * u[0],
                eye[1] + f[1] + 0.5 * r[1] + 0.25 * u[1],
                eye[2] + f[2] + 0.5 * r[2] + 0.25 * u[2],
                1.0,
            );
            let clip = vp * world_pt;
            let ndc_x = clip.x / clip.w;
            let ndc_y = clip.y / clip.w;
            let ndc_z = clip.z / clip.w;
            assert!((ndc_x - 0.5).abs() < 1e-4, "face {face} ndc_x={ndc_x}");
            assert!((ndc_y - 0.25).abs() < 1e-4, "face {face} ndc_y={ndc_y}");
            assert!(ndc_z > 0.0 && ndc_z < 1.0, "face {face} ndc_z={ndc_z}");
        }
    }

    #[test]
    fn test_environment_signature_ignores_time_and_parallax_box_handles_zero_axes() {
        let sky_a = SkyUniform {
            time: 1.0,
            ..SkyUniform::default()
        };
        let mut sky_b = sky_a;
        sky_b.time = 999.0;
        assert_eq!(
            EnvironmentSignature::from_sky(&sky_a, 128),
            EnvironmentSignature::from_sky(&sky_b, 128)
        );
        sky_b.horizon_color[0] += 0.1;
        assert_ne!(
            EnvironmentSignature::from_sky(&sky_a, 128),
            EnvironmentSignature::from_sky(&sky_b, 128)
        );

        // Off-center world position reflecting straight +Y (zero X/Z components) must shift X towards room corner cleanly.
        let corrected = parallax_correct_reflection(
            [4.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [-10.0, -5.0, -10.0],
            [10.0, 5.0, 10.0],
        );
        assert!(corrected.iter().all(|c| c.is_finite()));
        assert!(corrected[0] > 0.5 && corrected[1] > 0.5);
    }
}
