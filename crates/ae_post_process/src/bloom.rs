// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Physically-based HDR mip-chain bloom parameters, pipelines, and pyramid targets.

pub mod mip_chain;
pub mod params;
pub(crate) mod pipelines;

pub use params::{
    BloomBlendMode, BloomParams, DEFAULT_BLOOM_CLAMP_MAX, DEFAULT_BLOOM_FILTER_RADIUS,
    DEFAULT_BLOOM_KNEE, DEFAULT_BLOOM_SCATTER, DEFAULT_BLOOM_THRESHOLD, TonemapMode,
    compute_mip_energy_norm,
};
