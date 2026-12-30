// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Linux (`x86_64-unknown-linux-gnu`) standalone bundle staging and launcher script generator.

use super::icon::resolve_app_icon_image;
use super::{ExportTarget, resolve_or_build_runtime_binary};
use crate::error::{ExportError, ExportResult};
use crate::preset::{ExportAppMetadata, ExportBuildProfile};
use std::path::{Path, PathBuf};

/// Inputs configuring Linux standalone bundle staging, icon copy, and `.desktop` launcher metadata.
pub struct LinuxBundleRequest<'a> {
    /// Project root containing optional icon overrides.
    pub project_root: &'a Path,
    /// Workspace root containing `Cargo.toml`.
    pub workspace_root: &'a Path,
    /// Destination directory where `ae_runtime`, `game.aepak`, `icon.png`, and launcher scripts are staged.
    pub output_dir: &'a Path,
    /// Path to cooked/packed `game.aepak`.
    pub pak_path: &'a Path,
    /// Whether to compile `ae_runtime`.
    pub build_binary: bool,
    /// Cargo compilation profile (`Release` or `Debug`).
    pub profile: ExportBuildProfile,
    /// App identity overrides written into the generated `.desktop` file.
    pub app_metadata: &'a ExportAppMetadata,
    /// Default display name derived from `aeon_project.json` when override is blank.
    pub fallback_app_name: &'a str,
}

/// Stages a standalone Linux bundle (`ae_runtime`, `game.aepak`, `run_game.sh`, `icon.png`,
/// and `<slug>.desktop`) into `output_dir`.
pub fn stage_linux_bundle(req: &LinuxBundleRequest<'_>) -> ExportResult<Option<PathBuf>> {
    std::fs::create_dir_all(req.output_dir)?;

    let staged_pak = req.output_dir.join("game.aepak");
    if req.pak_path != staged_pak {
        std::fs::copy(req.pak_path, &staged_pak)?;
    }

    let app_name = if req.app_metadata.app_name.trim().is_empty() {
        req.fallback_app_name
    } else {
        req.app_metadata.app_name.trim()
    };
    let version = if req.app_metadata.version_name.trim().is_empty() {
        "1.0.0"
    } else {
        req.app_metadata.version_name.trim()
    };
    let slug: String = app_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_owned();
    let desktop_stem = if slug.is_empty() { "aeon_game" } else { &slug };

    let icon = resolve_app_icon_image(req.project_root, req.app_metadata.icon_path.as_deref())?;
    let icon_path = req.output_dir.join("icon.png");
    icon.save(&icon_path)
        .map_err(|e| ExportError::Io(std::io::Error::other(format!("Icon encode failed: {e}"))))?;

    let launcher_script = req.output_dir.join("run_game.sh");
    std::fs::write(
        &launcher_script,
        "#!/usr/bin/env bash\nset -euo pipefail\nDIR=\"$(cd \"$(dirname \"${BASH_SOURCE[0]}\")\" && pwd)\"\nexec \"$DIR/ae_runtime\" --pak \"$DIR/game.aepak\" \"$@\"\n",
    )?;
    let desktop_file = req.output_dir.join(format!("{desktop_stem}.desktop"));
    std::fs::write(
        &desktop_file,
        format!(
            "[Desktop Entry]\nType=Application\nName={app_name}\nVersion={version}\nExec=./run_game.sh\nIcon=icon\nCategories=Game;\nTerminal=false\n"
        ),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for exec_file in [&launcher_script, &desktop_file] {
            let mut perms = std::fs::metadata(exec_file)?.permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(exec_file, perms)?;
        }
    }

    if !req.build_binary {
        return Ok(None);
    }

    let (built, _used_prebuilt) = resolve_or_build_runtime_binary(
        req.workspace_root,
        ExportTarget::LinuxX86_64,
        req.profile,
    )?;
    let dest_bin = req
        .output_dir
        .join(ExportTarget::LinuxX86_64.binary_filename());
    std::fs::copy(built, &dest_bin)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&dest_bin)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&dest_bin, perms)?;
    }

    Ok(Some(dest_bin))
}
