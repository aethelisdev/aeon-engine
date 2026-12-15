// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stage 5 screen-space depth pre-pass helpers, Hi-Z `MIN` pyramid, GTAO, and reprojected SSR.

pub mod config;
pub mod pipeline;
pub mod targets;

pub use config::{
    ScreenSpaceCameraData, ScreenSpaceConfig, ScreenSpaceUniform, compute_hiz_mip_count,
    compute_hiz_mip_size,
};
pub use pipeline::ScreenSpacePass;
pub use targets::{HIZ_DEPTH_FORMAT, ScreenSpaceTargets, estimate_screen_space_vram_bytes};
