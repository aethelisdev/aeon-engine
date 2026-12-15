// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dirty-tracking signature and resolution constants for Hillaire Sky-Atmosphere LUT passes.

use ae_light::SkyUniform;

/// Width in texels of the precomputed atmospheric optical transmittance LUT.
pub const TRANSMITTANCE_WIDTH: u32 = 256;
/// Height in texels of the precomputed atmospheric optical transmittance LUT.
pub const TRANSMITTANCE_HEIGHT: u32 = 64;
/// Edge resolution in texels of the isotropic atmospheric multi-scattering LUT.
pub const MULTI_SCATTER_SIZE: u32 = 32;
/// Width in texels of the azimuthally-wrapped non-linear Sky-View LUT.
pub const SKY_VIEW_WIDTH: u32 = 192;
/// Height in texels of the horizon-concentrated non-linear Sky-View LUT.
pub const SKY_VIEW_HEIGHT: u32 = 108;

/// Bit-exact cache signature covering all [`SkyUniform`] fields driving physical sky LUTs.
///
/// Ignores animated cloud parameters (`time`, `cloud_*`) so cloud drift incurs zero LUT rebuilds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AtmosphereSignature {
    words: [u32; 16],
}

impl AtmosphereSignature {
    /// Captures an [`AtmosphereSignature`] from `sky`.
    #[must_use]
    pub fn from_sky(sky: &SkyUniform) -> Self {
        let f = |v: f32| {
            if v.is_finite() {
                if v == 0.0 { 0 } else { v.to_bits() }
            } else {
                0
            }
        };
        Self {
            words: [
                f(sky.sun_direction[0]),
                f(sky.sun_direction[1]),
                f(sky.sun_direction[2]),
                f(sky.sun_color[0]),
                f(sky.sun_color[1]),
                f(sky.sun_color[2]),
                f(sky.zenith_color[0]),
                f(sky.zenith_color[1]),
                f(sky.zenith_color[2]),
                f(sky.atmosphere_density),
                f(sky.ozone_density),
                f(sky.sun_glow_strength),
                0,
                0,
                0,
                0,
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AtmosphereSignature;
    use ae_light::SkyUniform;

    #[test]
    fn test_atmosphere_signature_ignores_time_and_clouds_tracks_sun() {
        let base = SkyUniform {
            time: 1.0,
            cloud_coverage: 0.25,
            ..SkyUniform::default()
        };
        let animated = SkyUniform {
            time: 120.0,
            cloud_coverage: 0.90,
            cloud_speed: 3.0,
            ..base
        };
        assert_eq!(
            AtmosphereSignature::from_sky(&base),
            AtmosphereSignature::from_sky(&animated)
        );

        let moved_sun = SkyUniform {
            sun_direction: [0.5, 0.2, 0.84, 0.0],
            ..base
        };
        assert_ne!(
            AtmosphereSignature::from_sky(&base),
            AtmosphereSignature::from_sky(&moved_sun)
        );
    }
}
