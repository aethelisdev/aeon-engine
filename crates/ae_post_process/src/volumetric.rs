// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stage 6 half-resolution CSM-shadowed volumetric fog & MSAA-safe bilateral upsampling passes.

pub mod config;
pub mod pipeline;

pub use config::{
    DEFAULT_VOLUMETRIC_ANISOTROPY, DEFAULT_VOLUMETRIC_DENSITY, DEFAULT_VOLUMETRIC_GOD_RAYS,
    DEFAULT_VOLUMETRIC_STEPS, VolumetricConfig, VolumetricLightInputs, VolumetricUniform,
    compute_volumetric_extent, estimate_volumetric_vram_bytes,
};
pub use pipeline::{VolumetricFogPass, VolumetricSyncParams};
