// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Physical Hillaire Sky-Atmosphere LUT subsystem (`Transmittance`, `Multi-Scattering`, `Sky-View`).
//!
//! Precomputes single and multiple atmospheric Rayleigh/Mie/Ozone scattering into compact 2D LUTs
//! strictly when sun or atmosphere parameters change (`0.0 ms` steady state).

pub mod system;
pub mod types;

pub use system::SkyAtmosphereSystem;
pub use types::{
    AtmosphereSignature, MULTI_SCATTER_SIZE, SKY_VIEW_HEIGHT, SKY_VIEW_WIDTH, TRANSMITTANCE_HEIGHT,
    TRANSMITTANCE_WIDTH,
};
