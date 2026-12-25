// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent export preset storage (`export_presets.json`), build profile selection,
//! app metadata overrides, and `Intermediate/<target>` cook-cache cleanup helpers.

use crate::budget::BuildSizeBudget;
use crate::cooker::CookCompressionProfile;
use crate::error::{ExportError, ExportResult};
use crate::targets::ExportTarget;
use ae_world::ProjectWorkspaceLayout;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Filename written under `project_root` storing saved export configuration presets.
pub const EXPORT_PRESETS_FILENAME: &str = "export_presets.json";

/// Cargo compilation profile selected for standalone runtime packaging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExportBuildProfile {
    /// Optimized release binary (`cargo build --release`).
    #[default]
    Release,
    /// Unoptimized debug binary (`cargo build`) for faster iteration.
    Debug,
}

impl ExportBuildProfile {
    /// Returns the `target/<triple>/<dir>` subdirectory name produced by Cargo.
    #[must_use]
    pub const fn target_subdir(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Debug => "debug",
        }
    }

    /// Returns a human-readable profile label for UI displays.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Release => "Release (Optimized)",
            Self::Debug => "Debug (Fast Build)",
        }
    }
}

/// Android packaged output artifact format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AndroidOutputFormat {
    /// Installable Android Package (`.apk`).
    #[default]
    Apk,
    /// Android App Bundle (`.aab`) for store distribution.
    Aab,
}

/// Non-secret Android release signing settings safe to persist inside `export_presets.json`.
/// Passwords are never stored in this struct or written to disk.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AndroidSigningConfig {
    /// When `true`, signs the release build with the configured keystore via env vars.
    #[serde(default)]
    pub enabled: bool,
    /// Path to the `.jks`/`.keystore` archive on disk.
    #[serde(default)]
    pub keystore_path: PathBuf,
    /// Signing key alias inside the keystore.
    #[serde(default)]
    pub key_alias: String,
    /// Desired Android package output format (`APK` or `AAB`).
    #[serde(default)]
    pub output_format: AndroidOutputFormat,
}

/// Transient in-memory Android signing passwords (intentionally non-serializable).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidSigningSecrets {
    /// Password protecting the keystore archive (blank falls back to `AEON_ANDROID_STORE_PASSWORD`).
    pub store_password: String,
    /// Password protecting the signing key (blank falls back to `AEON_ANDROID_KEY_PASSWORD` or `store_password`).
    pub key_password: String,
}

/// Optional application identity overrides injected into packaged target metadata
/// (Android manifest/Gradle, Windows PE `VERSIONINFO`/`RT_ICON`, Linux `.desktop`/icon).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExportAppMetadata {
    /// Display name override (blank falls back to `aeon_project.json` name).
    #[serde(default)]
    pub app_name: String,
    /// Publisher/company name embedded in Windows PE `VERSIONINFO`.
    #[serde(default)]
    pub company_name: String,
    /// Reverse-DNS Android/bundle identifier override (blank auto-derives from project name).
    #[serde(default)]
    pub package_id: String,
    /// Human-readable version string (`versionName` / `FileVersion`, blank defaults to `"1.0.0"`).
    #[serde(default)]
    pub version_name: String,
    /// Positive integer version code (`versionCode`, `None` defaults to `1`).
    #[serde(default)]
    pub version_code: Option<u32>,
    /// Optional PNG app icon path relative to `project_root` (or absolute).
    #[serde(default)]
    pub icon_path: Option<PathBuf>,
}

/// Serializable export configuration persisted to `<project_root>/export_presets.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPreset {
    /// Target platform (`Linux`, `Windows GNU`, `Windows MSVC`, `Android`).
    pub target: ExportTarget,
    /// Block compression profile for `game.aepak`.
    pub compression: CookCompressionProfile,
    /// Output destination directory path.
    pub output_dir: PathBuf,
    /// Whether to compile and stage the runtime binary/APK.
    pub build_binary: bool,
    /// Cargo compilation profile (`Release` or `Debug`).
    #[serde(default)]
    pub build_profile: ExportBuildProfile,
    /// Whether to purge `Intermediate/<target>` cook cache before packing.
    #[serde(default)]
    pub clean_before_build: bool,
    /// Explicitly selected `.aeworld` paths relative to `project_root`.
    #[serde(default)]
    pub selected_worlds: Vec<PathBuf>,
    /// Optional 7-category build size budget policy.
    #[serde(default)]
    pub budget: Option<BuildSizeBudget>,
    /// Optional app metadata overrides for packaged bundles.
    #[serde(default)]
    pub app_metadata: ExportAppMetadata,
    /// Non-secret Android release signing config (passwords never persisted).
    #[serde(default)]
    pub android_signing: AndroidSigningConfig,
}

/// Saves `preset` as formatted JSON at `<project_root>/export_presets.json`.
pub fn save_export_preset(project_root: &Path, preset: &ExportPreset) -> ExportResult<PathBuf> {
    std::fs::create_dir_all(project_root)?;
    let path = project_root.join(EXPORT_PRESETS_FILENAME);
    let json = serde_json::to_string_pretty(preset).map_err(|err| {
        ExportError::ProjectNotFound(format!("Failed to serialize export preset: {err}"))
    })?;
    std::fs::write(&path, json)?;
    Ok(path)
}

/// Loads `<project_root>/export_presets.json`, returning `Ok(None)` when absent.
pub fn load_export_preset(project_root: &Path) -> ExportResult<Option<ExportPreset>> {
    let path = project_root.join(EXPORT_PRESETS_FILENAME);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)?;
    let preset = serde_json::from_str::<ExportPreset>(&raw).map_err(|err| {
        ExportError::ProjectNotFound(format!("Invalid {EXPORT_PRESETS_FILENAME}: {err}"))
    })?;
    Ok(Some(preset))
}

/// Deletes the target-specific `Intermediate/<target>` cook cache directory and returns
/// `true` if cached artifacts were removed.
pub fn clean_intermediate_cache(project_root: &Path, target: ExportTarget) -> ExportResult<bool> {
    let layout = ProjectWorkspaceLayout::new(project_root);
    let cache_dir = layout
        .intermediate_dir()
        .join(target.texture_profile().cache_subdir());
    if !cache_dir.exists() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&cache_dir)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_preset_round_trip_and_negative_cases() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_export_preset_{nanos}"));
        std::fs::create_dir_all(&root).expect("mkdir");

        assert_eq!(load_export_preset(&root).expect("missing"), None);

        let preset = ExportPreset {
            target: ExportTarget::AndroidArm64,
            compression: CookCompressionProfile::UncompressedRaw,
            output_dir: PathBuf::from("dist/android"),
            build_binary: true,
            build_profile: ExportBuildProfile::Debug,
            clean_before_build: true,
            selected_worlds: vec![PathBuf::from("Worlds/main.aeworld")],
            budget: Some(BuildSizeBudget {
                max_audio_bytes: Some(2048),
                ..BuildSizeBudget::default()
            }),
            app_metadata: ExportAppMetadata {
                app_name: "Skyline".to_string(),
                company_name: "Aeon Studio".to_string(),
                package_id: "com.aeon.skyline".to_string(),
                version_name: "1.2.3".to_string(),
                version_code: Some(42),
                icon_path: Some(PathBuf::from("Content/icon.png")),
            },
            android_signing: AndroidSigningConfig {
                enabled: true,
                keystore_path: PathBuf::from("signing/release.jks"),
                key_alias: "skyline".to_string(),
                output_format: AndroidOutputFormat::Aab,
            },
        };
        save_export_preset(&root, &preset).expect("save");
        let loaded = load_export_preset(&root).expect("load").expect("some");
        assert_eq!(loaded, preset);

        std::fs::write(root.join(EXPORT_PRESETS_FILENAME), "{bad json").expect("corrupt");
        assert!(load_export_preset(&root).is_err());

        let layout = ProjectWorkspaceLayout::new(&root);
        let cache = layout
            .intermediate_dir()
            .join(ExportTarget::LinuxX86_64.texture_profile().cache_subdir());
        assert!(!clean_intermediate_cache(&root, ExportTarget::LinuxX86_64).expect("clean empty"));
        std::fs::create_dir_all(&cache).expect("mkdir cache");
        std::fs::write(cache.join("abc.cook"), b"123").expect("write cook");
        assert!(clean_intermediate_cache(&root, ExportTarget::LinuxX86_64).expect("clean real"));
        assert!(!cache.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
