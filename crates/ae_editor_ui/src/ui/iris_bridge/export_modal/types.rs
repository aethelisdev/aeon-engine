// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! State model, formatting helpers, and budget/request builders for the `Export Project` window.

use ae_export::{
    AndroidOutputFormat, AndroidSigningConfig, AndroidSigningSecrets, BuildSizeBudget,
    BuildSizeReport, CookCompressionProfile, CookSummary, ExportAppMetadata, ExportBuildProfile,
    ExportOutcome, ExportPreset, ExportRequest, ExportTarget, PreflightReport,
};
use irisui::prelude::*;
use irisui::winit::{SecondaryWindowId, SecondaryWindowSpec};
use std::path::{Path, PathBuf};

/// Semantic modal tag reserved for the `File -> Export Project...` dialog trigger.
pub const EXPORT_MODAL_TAG: UiTag = UiTag::from_str("modal.export_project");

/// Stable secondary OS window handle hosting the detached `Export Project` tool window.
pub const EXPORT_WINDOW_ID: SecondaryWindowId = SecondaryWindowId(0xE000_0001);

/// External GPU texture slot bound to the live `App Icon (PNG)` preview thumbnail.
pub const EXPORT_ICON_PREVIEW_TEXTURE_ID: ExternalTextureId = ExternalTextureId(0xE001_0001);

/// Scroll container tag for the export tab content pane.
pub const EXPORT_TAG_CONTENT_VIEW: u64 = UiTag::from_str("export.content_view").raw();
/// Scrollbar track tag for the export tab content pane.
pub const EXPORT_TAG_SCROLLBAR_TRACK: u64 = UiTag::from_str("export.scrollbar_track").raw();
/// Scrollbar thumb tag for the export tab content pane.
pub const EXPORT_TAG_SCROLLBAR_THUMB: u64 = UiTag::from_str("export.scrollbar_thumb").raw();

/// Left sidebar navigation tabs inside the `Export Project` window.
pub const EXPORT_SIDEBAR_TABS: [(&str, u8); 4] = [
    ("Target & Worlds", 0),
    ("Packaging & Budget", 1),
    ("Toolchain & Report", 2),
    ("Scenes & Build Order", 3),
];

/// Display labels matching [`ExportTarget`] discriminant order.
pub const TARGET_LABELS: [&str; 4] = [
    "Linux (x86_64)",
    "Windows (x86_64 MinGW)",
    "Windows (x86_64 MSVC)",
    "Android (ARM64 APK)",
];

/// Display labels matching [`CookCompressionProfile`] discriminant order.
pub const COMPRESSION_LABELS: [&str; 2] = ["Fast LZ4 (64 KiB Blocks)", "Raw (Uncompressed)"];

/// Display labels matching [`ExportBuildProfile`] discriminant order.
pub const BUILD_PROFILE_LABELS: [&str; 2] = ["Release (Optimized)", "Debug (Fast Build)"];

/// Display labels matching [`AndroidOutputFormat`] discriminant order.
pub const ANDROID_FORMAT_LABELS: [&str; 2] = ["APK (Installable Package)", "AAB (App Bundle)"];

/// Builds the OS window creation specification for the detached `Export Project` tool window.
#[must_use]
pub fn export_window_spec() -> SecondaryWindowSpec {
    SecondaryWindowSpec::new(EXPORT_WINDOW_ID, "Export Project", 820.0, 620.0)
        .min_size(700.0, 500.0)
        .resizable(true)
        .chrome(irisui::winit::WindowChromeMode::CustomFrameless)
}

/// Discovered `.aeworld` entry shown inside the `Target & Worlds` checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportWorldOption {
    /// Path relative to `project_root` (or absolute path if outside project root).
    pub path: PathBuf,
    /// Compact display label shown beside the checkbox.
    pub label: String,
    /// Whether this world is included in the exported `game.aepak`.
    pub selected: bool,
    /// Whether `aeon_project.json` marks this world as the startup entry world.
    pub is_entry: bool,
}

/// Cached toolchain preflight snapshot populated on demand (never inside per-frame rendering).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportToolchainSnapshot {
    /// Core `rustup` target and linker report for the selected platform.
    pub preflight: PreflightReport,
    /// Whether Android SDK root was detected (populated for `AndroidArm64`).
    pub android_sdk_ready: bool,
    /// Whether Android NDK LLVM linker tools were detected (populated for `AndroidArm64`).
    pub android_ndk_ready: bool,
    /// Whether a compatible `JAVA_HOME` was detected (populated for `AndroidArm64`).
    pub android_java_ready: bool,
    /// Whether `gradle` CLI is reachable on `PATH` or cached (populated for `AndroidArm64`).
    pub android_gradle_ready: bool,
}

/// Detailed snapshot of the latest finished [`ExportOutcome`] displayed in `Toolchain & Report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReportSummary {
    /// Destination directory written by the export run.
    pub output_dir: PathBuf,
    /// Path to generated `game.aepak`.
    pub pak_path: PathBuf,
    /// Path to staged executable/APK when `build_binary` was enabled.
    pub executable_path: Option<PathBuf>,
    /// Number of worlds bundled into `game.aepak`.
    pub worlds_packed: usize,
    /// Cooking/cache/atlas/font statistics returned by `ae_export`.
    pub summary: CookSummary,
    /// Measured payload byte breakdown across budget categories.
    pub size_report: BuildSizeReport,
    /// Non-fatal dependency or toolchain warnings emitted during export.
    pub warnings: Vec<String>,
}

impl From<&ExportOutcome> for ExportReportSummary {
    fn from(outcome: &ExportOutcome) -> Self {
        Self {
            output_dir: outcome.output_dir.clone(),
            pak_path: outcome.pak_path.clone(),
            executable_path: outcome.executable_path.clone(),
            worlds_packed: outcome.worlds_packed,
            summary: outcome.summary,
            size_report: outcome.summary.size_report,
            warnings: outcome.warnings.clone(),
        }
    }
}

/// Sub-actions emitted by the `Export Project` window onto [`crate::ui::types::EngineUiAction::Export`].
#[derive(Debug, Clone)]
pub enum ExportUiAction {
    /// Launches standalone project export with optional desktop auto-run on completion.
    Start {
        /// Fully populated export request parameters (boxed to keep enum size compact).
        req: Box<ExportRequest>,
        /// Launches the staged desktop executable when export completes cleanly.
        run_after: bool,
    },
    /// Signals cooperative cancellation to the running export worker thread.
    Cancel,
    /// Removes the target-specific `Intermediate/<profile>` cook cache directory.
    CleanCache,
    /// Persists non-secret Export settings into `export_presets.json`.
    SavePreset,
    /// Reloads Export settings from `export_presets.json`.
    LoadPreset,
    /// Opens a native folder picker for the export destination directory.
    PickOutputDir,
    /// Opens a native PNG file picker for the app icon override.
    PickIconPath,
    /// Opens a native file picker for an Android signing keystore.
    PickKeystorePath,
    /// Generates a PKCS12 Android release keystore via JDK `keytool`.
    GenerateKeystore,
    /// Opens the configured export output directory in the OS file explorer.
    OpenOutputDir,
    /// Refreshes preflight toolchain checks and `.aeworld` discovery.
    RefreshEnvironment,
    /// Atomically persists `Scenes & Build Order` into `aeon_project.json`.
    SaveSceneManifest,
    /// Reloads `Scenes & Build Order` from `aeon_project.json`.
    ReloadSceneManifest,
}

/// UI state model backing the declarative `File -> Export Project...` window.
#[derive(Debug, Clone)]
pub struct ExportDialogState {
    /// Active left sidebar tab index (`0`: Target & Worlds, `1`: Packaging & Budget, `2`: Toolchain & Report).
    pub tab: u8,
    /// Selected target platform (`Linux`, `Windows GNU`, `Windows MSVC`, `Android`).
    pub target: ExportTarget,
    /// Block compression strategy for `game.aepak`.
    pub compression: CookCompressionProfile,
    /// Project root directory scanned for `aeon_project.json` and `.aeworld` files.
    pub project_root: PathBuf,
    /// Destination directory path entered or picked by the user.
    pub output_dir: String,
    /// Whether to compile `ae_runtime` alongside `game.aepak`.
    pub build_binary: bool,
    /// Cargo compilation profile (`Release` or `Debug`).
    pub build_profile: ExportBuildProfile,
    /// Whether to delete `Intermediate/<target>` cook cache before packing.
    pub clean_before_build: bool,
    /// When `true`, launches the staged desktop binary automatically after export finishes.
    pub run_after_export: bool,
    /// Optional app display name override (blank uses `aeon_project.json`).
    pub app_name: String,
    /// Optional company/publisher string embedded in Windows PE `VERSIONINFO`.
    pub company_name: String,
    /// Optional reverse-DNS package/bundle ID override.
    pub package_id: String,
    /// Optional human-readable version string (`versionName` / `FileVersion`).
    pub version_name: String,
    /// Optional positive integer version code (`versionCode` / PE build number).
    pub version_code: String,
    /// Optional PNG app icon path override (relative to project root or absolute).
    pub icon_path: String,
    /// Non-secret Android release signing config (persisted in `export_presets.json`).
    pub android_signing_enabled: bool,
    /// Selected Android package output format (`APK` or `AAB`).
    pub android_output_format: AndroidOutputFormat,
    /// Android release keystore path (`.jks` / `.keystore`).
    pub android_keystore_path: String,
    /// Android release signing key alias.
    pub android_key_alias: String,
    /// Transient in-memory keystore password (never serialized to disk).
    pub android_store_password: String,
    /// Transient in-memory key password (blank reuses store password; never serialized).
    pub android_key_password: String,
    /// Tracks whether `export_presets.json` has been auto-loaded once for this session.
    pub preset_autoloaded: bool,
    /// Optional total `.aepak` ceiling in bytes (blank disables limit).
    pub max_total_pak_bytes: String,
    /// Optional cooked texture payload ceiling in bytes (blank disables limit).
    pub max_texture_bytes: String,
    /// Optional static UI atlas payload ceiling in bytes (blank disables limit).
    pub max_ui_atlas_bytes: String,
    /// Optional `.hitmask` payload ceiling in bytes (blank disables limit).
    pub max_hit_mask_bytes: String,
    /// Optional cooked audio payload ceiling in bytes (blank disables limit).
    pub max_audio_bytes: String,
    /// Optional cooked mesh payload ceiling in bytes (blank disables limit).
    pub max_mesh_bytes: String,
    /// Optional single-asset payload ceiling in bytes (blank disables limit).
    pub max_single_asset_bytes: String,
    /// Discovered project `.aeworld` files available for bundling.
    pub available_worlds: Vec<ExportWorldOption>,
    /// Editable project scene manifest (`aeon_project.json::scenes[]` & `transition_scene`).
    pub scene_manifest: ae_export::ProjectSceneManifestState,
    /// Latest cached preflight/toolchain snapshot for [`Self::target`].
    pub toolchain: Option<ExportToolchainSnapshot>,
    /// Latest finished export outcome report shown in `Toolchain & Report`.
    pub last_report: Option<ExportReportSummary>,
    /// Requests host-side refresh of preflight checks and `.aeworld` discovery on next frame.
    pub needs_env_refresh: bool,
    /// Requests one redraw of the detached Export OS window when background updates arrive.
    pub needs_window_redraw: bool,
    /// `true` while the host has bound a decoded RGBA preview texture to [`EXPORT_ICON_PREVIEW_TEXTURE_ID`].
    pub has_icon_preview: bool,
    /// `true` while background export worker is active.
    pub is_running: bool,
    /// Normalized progress `[0.0, 1.0]` displayed by the live progress bar.
    pub progress: f32,
    /// Latest human-readable stage or completion/error diagnostic.
    pub status_message: String,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self {
            tab: 0,
            target: ExportTarget::LinuxX86_64,
            compression: CookCompressionProfile::FastLz4,
            project_root: PathBuf::from("."),
            output_dir: "dist_export/standalone".to_string(),
            build_binary: true,
            build_profile: ExportBuildProfile::Release,
            clean_before_build: false,
            run_after_export: false,
            app_name: String::new(),
            company_name: String::new(),
            package_id: String::new(),
            version_name: String::new(),
            version_code: String::new(),
            icon_path: String::new(),
            android_signing_enabled: false,
            android_output_format: AndroidOutputFormat::Apk,
            android_keystore_path: String::new(),
            android_key_alias: String::new(),
            android_store_password: String::new(),
            android_key_password: String::new(),
            preset_autoloaded: false,
            max_total_pak_bytes: String::new(),
            max_texture_bytes: String::new(),
            max_ui_atlas_bytes: String::new(),
            max_hit_mask_bytes: String::new(),
            max_audio_bytes: String::new(),
            max_mesh_bytes: String::new(),
            max_single_asset_bytes: String::new(),
            available_worlds: Vec::new(),
            scene_manifest: ae_export::ProjectSceneManifestState::default(),
            toolchain: None,
            last_report: None,
            needs_env_refresh: true,
            needs_window_redraw: false,
            has_icon_preview: false,
            is_running: false,
            progress: 0.0,
            status_message: "Ready to package game.aepak and standalone runtime.".to_string(),
        }
    }
}

impl ExportDialogState {
    /// Parses all 7 optional byte ceilings into a [`BuildSizeBudget`].
    ///
    /// Returns `None` when every ceiling input is blank; rejects invalid non-integer entries.
    pub fn parse_budget(&self) -> Result<Option<BuildSizeBudget>, String> {
        Ok(wrap_non_empty_budget(BuildSizeBudget {
            max_total_pak_bytes: parse_optional_budget_field(
                "Max Pak Bytes",
                &self.max_total_pak_bytes,
            )?,
            max_texture_bytes: parse_optional_budget_field(
                "Max Texture Bytes",
                &self.max_texture_bytes,
            )?,
            max_ui_atlas_bytes: parse_optional_budget_field(
                "Max UI Atlas Bytes",
                &self.max_ui_atlas_bytes,
            )?,
            max_hit_mask_bytes: parse_optional_budget_field(
                "Max Hit Mask Bytes",
                &self.max_hit_mask_bytes,
            )?,
            max_audio_bytes: parse_optional_budget_field("Max Audio Bytes", &self.max_audio_bytes)?,
            max_mesh_bytes: parse_optional_budget_field("Max Mesh Bytes", &self.max_mesh_bytes)?,
            max_single_asset_bytes: parse_optional_budget_field(
                "Max Single Asset Bytes",
                &self.max_single_asset_bytes,
            )?,
        }))
    }

    /// Clears every configured build size budget input string.
    pub fn clear_budgets(&mut self) {
        self.max_total_pak_bytes.clear();
        self.max_texture_bytes.clear();
        self.max_ui_atlas_bytes.clear();
        self.max_hit_mask_bytes.clear();
        self.max_audio_bytes.clear();
        self.max_mesh_bytes.clear();
        self.max_single_asset_bytes.clear();
    }

    /// Collects explicitly selected `.aeworld` paths in deterministic checklist order.
    #[must_use]
    pub fn selected_world_paths(&self) -> Vec<PathBuf> {
        self.available_worlds
            .iter()
            .filter(|w| w.selected)
            .map(|w| w.path.clone())
            .collect()
    }

    /// Builds a validated [`ExportRequest`] from current form state.
    pub fn build_request(&self) -> Result<ExportRequest, String> {
        Ok(ExportRequest {
            project_root: self.project_root.clone(),
            selected_worlds: self.selected_world_paths(),
            target: self.target,
            compression: self.compression,
            output_dir: PathBuf::from(self.output_dir.trim()),
            build_binary: self.build_binary,
            workspace_root: None,
            budget: self.parse_budget()?,
            build_profile: self.build_profile,
            clean_before_build: self.clean_before_build,
            app_metadata: self.parse_app_metadata()?,
            android_signing: self.android_signing_config(),
            android_signing_secrets: self.android_signing_secrets(),
        })
    }

    /// Builds non-secret [`AndroidSigningConfig`] safe to persist in `export_presets.json`.
    #[must_use]
    pub fn android_signing_config(&self) -> AndroidSigningConfig {
        AndroidSigningConfig {
            enabled: self.android_signing_enabled,
            keystore_path: PathBuf::from(self.android_keystore_path.trim()),
            key_alias: self.android_key_alias.trim().to_string(),
            output_format: self.android_output_format,
        }
    }

    /// Builds transient in-memory [`AndroidSigningSecrets`] (never written to disk).
    #[must_use]
    pub fn android_signing_secrets(&self) -> AndroidSigningSecrets {
        AndroidSigningSecrets {
            store_password: self.android_store_password.clone(),
            key_password: self.android_key_password.clone(),
        }
    }

    /// Parses optional app identity override fields into [`ExportAppMetadata`].
    pub fn parse_app_metadata(&self) -> Result<ExportAppMetadata, String> {
        Ok(ExportAppMetadata {
            app_name: self.app_name.trim().to_string(),
            company_name: self.company_name.trim().to_string(),
            package_id: self.package_id.trim().to_string(),
            version_name: self.version_name.trim().to_string(),
            version_code: parse_optional_positive_u32("Version Code", &self.version_code)?,
            icon_path: (!self.icon_path.trim().is_empty())
                .then(|| PathBuf::from(self.icon_path.trim())),
        })
    }

    /// Builds a serializable [`ExportPreset`] snapshot from current UI state.
    pub fn to_preset(&self) -> Result<ExportPreset, String> {
        Ok(ExportPreset {
            target: self.target,
            compression: self.compression,
            output_dir: PathBuf::from(self.output_dir.trim()),
            build_binary: self.build_binary,
            build_profile: self.build_profile,
            clean_before_build: self.clean_before_build,
            selected_worlds: self.selected_world_paths(),
            budget: self.parse_budget()?,
            app_metadata: self.parse_app_metadata()?,
            android_signing: self.android_signing_config(),
        })
    }

    /// Applies a loaded [`ExportPreset`] into UI state and schedules a preflight refresh.
    pub fn apply_preset(&mut self, preset: &ExportPreset) {
        self.target = preset.target;
        self.compression = preset.compression;
        self.output_dir = preset.output_dir.to_string_lossy().into_owned();
        self.build_binary = preset.build_binary;
        self.build_profile = preset.build_profile;
        self.clean_before_build = preset.clean_before_build;
        self.app_name.clone_from(&preset.app_metadata.app_name);
        self.company_name
            .clone_from(&preset.app_metadata.company_name);
        self.package_id.clone_from(&preset.app_metadata.package_id);
        self.version_name
            .clone_from(&preset.app_metadata.version_name);
        self.version_code = preset
            .app_metadata
            .version_code
            .map_or_else(String::new, |v| v.to_string());
        self.icon_path = preset
            .app_metadata
            .icon_path
            .as_ref()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        self.android_signing_enabled = preset.android_signing.enabled;
        self.android_output_format = preset.android_signing.output_format;
        self.android_keystore_path = preset
            .android_signing
            .keystore_path
            .to_string_lossy()
            .into_owned();
        self.android_key_alias
            .clone_from(&preset.android_signing.key_alias);
        self.clear_budgets();
        preset.budget.into_iter().for_each(|budget| {
            set_opt_u64(&mut self.max_total_pak_bytes, budget.max_total_pak_bytes);
            set_opt_u64(&mut self.max_texture_bytes, budget.max_texture_bytes);
            set_opt_u64(&mut self.max_ui_atlas_bytes, budget.max_ui_atlas_bytes);
            set_opt_u64(&mut self.max_hit_mask_bytes, budget.max_hit_mask_bytes);
            set_opt_u64(&mut self.max_audio_bytes, budget.max_audio_bytes);
            set_opt_u64(&mut self.max_mesh_bytes, budget.max_mesh_bytes);
            set_opt_u64(
                &mut self.max_single_asset_bytes,
                budget.max_single_asset_bytes,
            );
        });
        for w in &mut self.available_worlds {
            w.selected = preset.selected_worlds.contains(&w.path) || w.is_entry;
        }
        self.needs_env_refresh = true;
        self.needs_window_redraw = true;
    }

    /// Marks project export active for `output_dir` and resets normalized progress.
    pub fn begin(&mut self, output_dir: &Path) {
        self.is_running = true;
        self.progress = 0.0;
        self.status_message = format!("Exporting to {}...", output_dir.display());
        self.needs_window_redraw = true;
    }

    /// Updates progress fraction and diagnostic message while an export job runs.
    pub fn set_progress(&mut self, progress: f32, message: impl Into<String>) {
        self.progress = progress;
        self.status_message = message.into();
        self.needs_window_redraw = true;
    }

    /// Records full [`ExportOutcome`] metrics, byte breakdown, and warnings.
    pub fn finish_outcome(&mut self, outcome: &ExportOutcome) {
        self.last_report = Some(ExportReportSummary::from(outcome));
        self.finish_success(
            outcome.worlds_packed,
            outcome.summary.total_assets,
            &outcome.output_dir,
        );
        if !outcome.warnings.is_empty() {
            self.status_message = format!(
                "{} ({} warning(s) — see Toolchain & Report)",
                self.status_message,
                outcome.warnings.len()
            );
        }
        self.needs_window_redraw = true;
    }

    /// Records successful project export completion metrics and output path.
    pub fn finish_success(&mut self, worlds: usize, assets: usize, output_dir: &Path) {
        self.is_running = false;
        self.progress = 1.0;
        self.status_message = format!(
            "Exported {} worlds ({} assets) to {}",
            worlds,
            assets,
            output_dir.display()
        );
        self.needs_window_redraw = true;
    }

    /// Records export failure diagnostics and clears active running state.
    pub fn finish_error(&mut self, error: &str) {
        self.is_running = false;
        self.status_message = format!("Export failed: {error}");
        self.needs_window_redraw = true;
    }

    /// Consumes and clears the detached export window redraw flag.
    pub fn take_window_redraw(&mut self) -> bool {
        std::mem::take(&mut self.needs_window_redraw)
    }

    /// Replaces `available_worlds` while preserving prior checked selections by path.
    pub fn set_discovered_worlds(&mut self, mut discovered: Vec<ExportWorldOption>) {
        for item in &mut discovered {
            self.available_worlds
                .iter()
                .find(|w| w.path == item.path)
                .map(|prev| item.selected = prev.selected)
                .unwrap_or(());
        }
        self.available_worlds = discovered;
        self.needs_window_redraw = true;
    }
}

/// Converts an [`AndroidOutputFormat`] into its combobox index.
#[must_use]
pub const fn android_format_to_index(fmt: AndroidOutputFormat) -> usize {
    match fmt {
        AndroidOutputFormat::Apk => 0,
        AndroidOutputFormat::Aab => 1,
    }
}

/// Converts a combobox index into its [`AndroidOutputFormat`].
#[must_use]
pub const fn index_to_android_format(idx: usize) -> AndroidOutputFormat {
    match idx {
        1 => AndroidOutputFormat::Aab,
        _ => AndroidOutputFormat::Apk,
    }
}

/// Converts an [`ExportBuildProfile`] into its combobox index.
#[must_use]
pub const fn profile_to_index(profile: ExportBuildProfile) -> usize {
    match profile {
        ExportBuildProfile::Release => 0,
        ExportBuildProfile::Debug => 1,
    }
}

/// Converts a combobox index into its [`ExportBuildProfile`].
#[must_use]
pub const fn index_to_profile(idx: usize) -> ExportBuildProfile {
    match idx {
        1 => ExportBuildProfile::Debug,
        _ => ExportBuildProfile::Release,
    }
}

fn set_opt_u64(dst: &mut String, val: Option<u64>) {
    dst.clear();
    val.into_iter().for_each(|v| {
        use core::fmt::Write as _;
        write!(dst, "{v}").unwrap_or(());
    });
}

/// Converts an [`ExportTarget`] into its combobox index.
#[must_use]
pub const fn target_to_index(target: ExportTarget) -> usize {
    match target {
        ExportTarget::LinuxX86_64 => 0,
        ExportTarget::WindowsX86_64Gnu => 1,
        ExportTarget::WindowsX86_64Msvc => 2,
        ExportTarget::AndroidArm64 => 3,
    }
}

/// Converts a combobox index into its [`ExportTarget`].
#[must_use]
pub const fn index_to_target(idx: usize) -> ExportTarget {
    match idx {
        1 => ExportTarget::WindowsX86_64Gnu,
        2 => ExportTarget::WindowsX86_64Msvc,
        3 => ExportTarget::AndroidArm64,
        _ => ExportTarget::LinuxX86_64,
    }
}

/// Converts a [`CookCompressionProfile`] into its combobox index.
#[must_use]
pub const fn compression_to_index(profile: CookCompressionProfile) -> usize {
    match profile {
        CookCompressionProfile::FastLz4 => 0,
        CookCompressionProfile::UncompressedRaw => 1,
    }
}

/// Converts a combobox index into its [`CookCompressionProfile`].
#[must_use]
pub const fn index_to_compression(idx: usize) -> CookCompressionProfile {
    match idx {
        1 => CookCompressionProfile::UncompressedRaw,
        _ => CookCompressionProfile::FastLz4,
    }
}

/// Returns a compact human-readable label for a target's GPU texture profile.
#[must_use]
pub const fn target_texture_profile_label(target: ExportTarget) -> &'static str {
    match target {
        ExportTarget::AndroidArm64 => "ASTC 4x4 (PNG fallback if astcenc missing)",
        ExportTarget::LinuxX86_64
        | ExportTarget::WindowsX86_64Gnu
        | ExportTarget::WindowsX86_64Msvc => "BC7 (RGBA8 fallback if unaligned)",
    }
}

/// Writes a byte quantity into `out` using human-readable units without heap allocation.
pub fn write_formatted_bytes(out: &mut StackString<64>, bytes: u64) {
    use core::fmt::Write as _;
    if bytes >= 1024 * 1024 {
        write!(out, "{:.2} MB", bytes as f64 / (1024.0 * 1024.0)).unwrap_or(());
    } else if bytes >= 1024 {
        write!(out, "{:.1} KB", bytes as f64 / 1024.0).unwrap_or(());
    } else {
        write!(out, "{bytes} B").unwrap_or(());
    }
}

fn parse_optional_positive_u32(label: &str, raw: &str) -> Result<Option<u32>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    raw.trim()
        .parse::<u32>()
        .ok()
        .filter(|&v| v > 0)
        .map(Some)
        .ok_or_else(|| format!("Invalid positive {label}: '{}'", raw.trim()))
}

fn parse_optional_budget_field(label: &str, raw: &str) -> Result<Option<u64>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    raw.trim()
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("Invalid byte ceiling for {label}: '{}'", raw.trim()))
}

fn wrap_non_empty_budget(budget: BuildSizeBudget) -> Option<BuildSizeBudget> {
    (budget.max_total_pak_bytes.is_some()
        || budget.max_texture_bytes.is_some()
        || budget.max_ui_atlas_bytes.is_some()
        || budget.max_hit_mask_bytes.is_some()
        || budget.max_audio_bytes.is_some()
        || budget.max_mesh_bytes.is_some()
        || budget.max_single_asset_bytes.is_some())
    .then_some(budget)
}
