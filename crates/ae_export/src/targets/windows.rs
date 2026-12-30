// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Windows (`x86_64-pc-windows-gnu` / `x86_64-pc-windows-msvc`) standalone bundle staging.

use super::icon::resolve_app_icon_image;
use super::pe_resources::{PeVersionMetadata, embed_pe_icon_and_version};
use super::{ExportTarget, resolve_or_build_runtime_binary};
use crate::error::ExportResult;
use crate::preset::{ExportAppMetadata, ExportBuildProfile};
use std::path::{Path, PathBuf};

/// Inputs configuring Windows PE64 bundle staging and post-build resource injection.
pub struct WindowsBundleRequest<'a> {
    /// Project root containing optional icon overrides.
    pub project_root: &'a Path,
    /// Workspace root containing `Cargo.toml`.
    pub workspace_root: &'a Path,
    /// Destination directory where `ae_runtime.exe`, `game.aepak`, and `run_game.bat` are staged.
    pub output_dir: &'a Path,
    /// Path to cooked/packed `game.aepak`.
    pub pak_path: &'a Path,
    /// Target Windows triple (`WindowsX86_64Gnu` or `WindowsX86_64Msvc`).
    pub target: ExportTarget,
    /// Whether to compile `ae_runtime.exe`.
    pub build_binary: bool,
    /// Cargo compilation profile (`Release` or `Debug`).
    pub profile: ExportBuildProfile,
    /// App identity overrides embedded into PE `RT_ICON` and `RT_VERSION`.
    pub app_metadata: &'a ExportAppMetadata,
    /// Default display name derived from `aeon_project.json` when override is blank.
    pub fallback_app_name: &'a str,
}

/// Stages a standalone Windows bundle (`ae_runtime.exe`, `game.aepak`, and `run_game.bat`)
/// and embeds icon + `VS_VERSIONINFO` resources in pure Rust when a binary is staged.
pub fn stage_windows_bundle(req: &WindowsBundleRequest<'_>) -> ExportResult<Option<PathBuf>> {
    std::fs::create_dir_all(req.output_dir)?;

    let staged_pak = req.output_dir.join("game.aepak");
    if req.pak_path != staged_pak {
        std::fs::copy(req.pak_path, &staged_pak)?;
    }

    let launcher_bat = req.output_dir.join("run_game.bat");
    std::fs::write(
        &launcher_bat,
        "@echo off\r\n\"%~dp0ae_runtime.exe\" --pak \"%~dp0game.aepak\" %*\r\n",
    )?;

    if !req.build_binary {
        return Ok(None);
    }

    let (built, _used_prebuilt) =
        resolve_or_build_runtime_binary(req.workspace_root, req.target, req.profile)?;
    let dest_bin = req.output_dir.join(req.target.binary_filename());
    std::fs::copy(built, &dest_bin)?;

    let icon = resolve_app_icon_image(req.project_root, req.app_metadata.icon_path.as_deref())?;
    let product_name = if req.app_metadata.app_name.trim().is_empty() {
        req.fallback_app_name
    } else {
        req.app_metadata.app_name.trim()
    };
    let version_name = if req.app_metadata.version_name.trim().is_empty() {
        "1.0.0"
    } else {
        req.app_metadata.version_name.trim()
    };
    embed_pe_icon_and_version(
        &dest_bin,
        &icon,
        &PeVersionMetadata {
            product_name,
            company_name: req.app_metadata.company_name.trim(),
            version_name,
            build_number: req
                .app_metadata
                .version_code
                .unwrap_or(1)
                .min(u16::MAX as u32) as u16,
            original_filename: req.target.binary_filename(),
        },
    )?;

    let icon = resolve_app_icon_image(req.project_root, req.app_metadata.icon_path.as_deref())?;
    let product_name = if req.app_metadata.app_name.trim().is_empty() {
        req.fallback_app_name
    } else {
        req.app_metadata.app_name.trim()
    };
    let version_name = if req.app_metadata.version_name.trim().is_empty() {
        "1.0.0"
    } else {
        req.app_metadata.version_name.trim()
    };
    embed_pe_icon_and_version(
        &dest_bin,
        &icon,
        &PeVersionMetadata {
            product_name,
            company_name: req.app_metadata.company_name.trim(),
            version_name,
            build_number: req
                .app_metadata
                .version_code
                .unwrap_or(1)
                .min(u16::MAX as u32) as u16,
            original_filename: req.target.binary_filename(),
        },
    )?;

    Ok(Some(dest_bin))
}
