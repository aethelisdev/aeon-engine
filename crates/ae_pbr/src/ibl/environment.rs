// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dirty-tracked global procedural sky IBL orchestrator (`BRDF LUT` + `Irradiance` + `Prefilter`).

use super::brdf_lut::precompute_brdf_lut;
use super::convolve::{CubemapTarget, IblConvolver};
use super::types::{EnvironmentSignature, IblResolution};
use ae_light::SkyUniform;

/// Owns the global Split-Sum IBL GPU textures (`brdf_lut`, `irradiance`, `prefiltered`) and shared
/// [`IblConvolver`]. Re-bakes sky cubemaps strictly when environment parameters change (`0.0 ms` steady state).
pub struct IblEnvironmentSystem {
    /// Reusable convolution pipelines shared with local reflection probes.
    pub convolver: IblConvolver,
    /// Precomputed 2D GGX BRDF integration lookup table (`128x128 Rgba16Float`).
    pub brdf_lut_view: wgpu::TextureView,
    env_target: CubemapTarget,
    irradiance_target: CubemapTarget,
    prefilter_target: CubemapTarget,
    last_signature: Option<EnvironmentSignature>,
    capture_resolution: IblResolution,
}

impl IblEnvironmentSystem {
    /// Creates pipelines, bakes the one-time BRDF LUT, and performs initial procedural sky IBL baking.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sky_bgl: &wgpu::BindGroupLayout,
        sky_bind_group: &wgpu::BindGroup,
        initial_sky: &SkyUniform,
        resolution: IblResolution,
    ) -> Self {
        let convolver = IblConvolver::new(device, sky_bgl);
        let brdf_lut_view = precompute_brdf_lut(device, queue);
        let (env_target, irradiance_target, prefilter_target) =
            IblConvolver::allocate_probe_targets(device, resolution.pixels(), "Global Sky IBL");

        let mut system = Self {
            convolver,
            brdf_lut_view,
            env_target,
            irradiance_target,
            prefilter_target,
            last_signature: None,
            capture_resolution: resolution,
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Initial Global Sky IBL Encoder"),
        });
        system.sync_if_dirty(device, &mut encoder, sky_bind_group, initial_sky);
        queue.submit(std::iter::once(encoder.finish()));

        system
    }

    /// Re-captures and re-convolves global sky IBL cubemaps when `sky` or resolution changed.
    ///
    /// Returns `true` when GPU commands were encoded (`false` incurs zero GPU work).
    pub fn sync_if_dirty(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        sky_bind_group: &wgpu::BindGroup,
        sky: &SkyUniform,
    ) -> bool {
        let sig = EnvironmentSignature::from_sky(sky, self.capture_resolution.pixels());
        if self.last_signature == Some(sig) {
            return false;
        }
        if self.env_target.size != self.capture_resolution.pixels() {
            let (env, irr, pre) = IblConvolver::allocate_probe_targets(
                device,
                self.capture_resolution.pixels(),
                "Global Sky IBL",
            );
            self.env_target = env;
            self.irradiance_target = irr;
            self.prefilter_target = pre;
        }
        self.convolver
            .capture_sky_cubemap(encoder, sky_bind_group, &self.env_target);
        self.convolver.convolve_cubemap(
            device,
            encoder,
            &self.env_target,
            &self.irradiance_target,
            &self.prefilter_target,
        );
        self.last_signature = Some(sig);
        true
    }

    /// Updates target sky cubemap capture resolution (`64`, `128`, or `256`), invalidating cache.
    pub fn set_resolution(&mut self, resolution: IblResolution) {
        if self.capture_resolution != resolution {
            self.capture_resolution = resolution;
            self.last_signature = None;
        }
    }

    /// Returns the diffuse irradiance cubemap view (`32x32x6 Rgba16Float`).
    #[inline]
    #[must_use]
    pub fn irradiance_view(&self) -> &wgpu::TextureView {
        &self.irradiance_target.cube_view
    }

    /// Returns the 5-mip prefiltered specular cubemap view (`128x128x6x5 Rgba16Float`).
    #[inline]
    #[must_use]
    pub fn prefiltered_view(&self) -> &wgpu::TextureView {
        &self.prefilter_target.cube_view
    }
}
