// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae_texture` - Decoupled CPU-side Texture Processing and Asset Subsystem for Aeon Engine.
//!
//! Provides uncompressed texture pixel storage (`CpuTextureData`), CPU mipmap chain generation
//! (`CpuMipmapLevel`, `generate_mipmap_chain`), procedural fallback generation (`FallbackTextureGenerator`),
//! semantic texture map types (`TextureMapType`), live file modification watching (`TextureFileWatcher`),
//! path sanitization (`is_safe_path`), image file loading (`parse_texture_file`), sampler configurations (`SamplerConfig`),
//! and generational asset handle storage (`TextureStorage`).

pub mod asset;
pub mod bc7;
pub mod data;
pub mod etc2;
pub mod fallback;
pub mod loader;
pub mod mipmap;
pub mod watcher;

#[cfg(test)]
mod tests;

pub use asset::{AssetHandle, TextureAssetData, TexturePathMap, TextureStorage};
pub use bc7::{decode_bc7_rgba8_block, encode_bc7_rgba8};
pub use data::{
    ColorSpace, CompressedTextureData, CompressedTextureFormat, CpuTextureData, FilterMode,
    PbrMaterialTextures, SamplerConfig, TextureMapType, WrapMode,
};
pub use etc2::{
    decode_etc2_rgba8_block, encode_etc2_rgba8, find_astcenc_executable, try_encode_astc4x4_via_cli,
};
pub use fallback::FallbackTextureGenerator;
pub use loader::{
    MAX_TEXTURE_DIMENSION, cooked_to_cpu_texture, cpu_texture_to_cooked, is_safe_path,
    load_texture_by_guid_from_vfs, load_texture_from_vfs, parse_texture_bytes, parse_texture_file,
};
pub use mipmap::{CpuMipmapLevel, generate_mipmap_chain};
pub use watcher::{BackgroundTextureWatcher, TextureFileWatcher};
