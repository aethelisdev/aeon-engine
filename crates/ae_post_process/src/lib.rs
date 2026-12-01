// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU post-processing passes, intermediate render target management, bloom/tonemapping,
//! and screen-space selection silhouette outlining for Aeon Engine.

pub mod bloom;
pub mod outline;
pub mod overlay_composite;
pub mod screen_space;
pub mod system;
pub mod targets;
pub mod volumetric;

pub use bloom::{
    BloomBlendMode, BloomParams, DEFAULT_BLOOM_CLAMP_MAX, DEFAULT_BLOOM_FILTER_RADIUS,
    DEFAULT_BLOOM_KNEE, DEFAULT_BLOOM_SCATTER, DEFAULT_BLOOM_THRESHOLD, TonemapMode,
    compute_mip_energy_norm,
};
pub use outline::{OutlineMaskPassRecorder, OutlineUniforms, SelectionOutlinePass};
pub use overlay_composite::MsaaOverlayPass;
pub use screen_space::{
    HIZ_DEPTH_FORMAT, ScreenSpaceCameraData, ScreenSpaceConfig, ScreenSpacePass,
    ScreenSpaceTargets, ScreenSpaceUniform, compute_hiz_mip_count, compute_hiz_mip_size,
    estimate_screen_space_vram_bytes,
};
pub use system::PostProcessSystem;
pub use targets::{
    MAX_BLOOM_MIPS, POST_PROCESS_DEPTH_FORMAT, SCENE_HDR_FORMAT, choose_supported_overlay_msaa,
    clamp_msaa_samples, compute_bloom_mip_dimensions, estimate_post_process_vram_bytes,
    format_bytes_per_pixel, sanitize_bloom_intensity, sanitize_msaa_samples,
    select_overlay_msaa_samples, select_scene_hdr_format, supports_hdr_scene_format,
};
pub use volumetric::{
    DEFAULT_VOLUMETRIC_ANISOTROPY, DEFAULT_VOLUMETRIC_DENSITY, DEFAULT_VOLUMETRIC_GOD_RAYS,
    DEFAULT_VOLUMETRIC_STEPS, VolumetricConfig, VolumetricFogPass, VolumetricLightInputs,
    VolumetricSyncParams, VolumetricUniform, compute_volumetric_extent,
    estimate_volumetric_vram_bytes,
};