// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! VFS-native parallel background scene preload job (`DiskVFS`, `.aepak`, and Android APK).

#[cfg(test)]
mod tests;
pub mod types;
pub mod worker;

pub use types::{
    DecodedModelPayload, DecodedScenePayload, DecodedTexturePayload, DecodedVfsModel,
    DecodedVfsShader, DecodedVfsTexture, MAX_PRELOAD_SHADER_BYTES, PreloadPhase, PreloadProgress,
    ScenePreloadHandle, VfsScenePreloadRequest,
};
pub use worker::{extract_scene_environment_from_records, spawn_vfs_scene_preload};
