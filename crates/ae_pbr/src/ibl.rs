// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Real-time Split-Sum Image-Based Lighting (IBL) precomputation and reflection probe utilities.

pub mod brdf_lut;
pub mod convolve;
pub mod environment;
pub mod types;

pub use brdf_lut::precompute_brdf_lut;
pub use convolve::{CubemapTarget, ENV_CUBEMAP_MIPS, IblConvolver};
pub use environment::IblEnvironmentSystem;
pub use types::{
    BRDF_LUT_SIZE, CubeDownsampleUniform, CubeFaceUniform, CubePrefilterUniform,
    DEFAULT_SKY_CUBEMAP_SIZE, EnvironmentSignature, IRRADIANCE_SIZE, IblResolution,
    PREFILTER_MIP_COUNT, PREFILTER_SIZE, ReflectionProbeUniform, cubemap_face_view_proj,
    parallax_correct_reflection,
};
