// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stage 7 compute histogram luminance analysis and temporal eye-adaptation (auto-exposure).

pub mod config;
pub mod pipeline;

pub use config::{
    AutoExposureConfig, AutoExposureUniform, DEFAULT_ADAPTATION_SPEED_DOWN,
    DEFAULT_ADAPTATION_SPEED_UP, DEFAULT_AUTO_EXPOSURE_HIGH_PERCENT,
    DEFAULT_AUTO_EXPOSURE_LOW_PERCENT, DEFAULT_AUTO_EXPOSURE_MAX_EV, DEFAULT_AUTO_EXPOSURE_MIN_EV,
    GpuExposureState, HISTOGRAM_BIN_COUNT, MIDDLE_GRAY_KEY, estimate_auto_exposure_vram_bytes,
};
pub use pipeline::AutoExposurePass;
