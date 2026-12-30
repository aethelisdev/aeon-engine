// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! High-level export orchestrator coordinating preflight checks, dependency scanning,
//! parallel cooking/packing, standalone runtime compilation, and live progress streaming.

use crate::budget::BuildSizeBudget;
use crate::cooker::{CookCompressionProfile, CookSummary, cook_and_pack_project};
use crate::dependency_graph::collect_project_dependencies;
use crate::error::{ExportError, ExportResult};
use crate::targets::android::{AndroidBundleRequest, stage_android_bundle};
use crate::targets::linux::{LinuxBundleRequest, stage_linux_bundle};
use crate::targets::windows::{WindowsBundleRequest, stage_windows_bundle};
use crate::targets::{ExportTarget, find_prebuilt_runtime, has_runtime_workspace, preflight_check};
use ae_world::open_pak_file;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Coarse execution stage reported during standalone project export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportStage {
    /// Checking compiler target stdlib and system linker availability.
    Preflight,
    /// Scanning worlds, chunks, `.aemeta` GUIDs, and referenced assets.
    ScanningDependencies,
    /// Cooking raw assets into `Intermediate/` and packing `game.aepak`.
    CookingAndPacking,
    /// Compiling `ae_runtime --release`.
    CompilingRuntime,
    /// Copying executable, `game.aepak`, and launch scripts into output directory.
    StagingOutput,
    /// Export completed and output archive passed verification.
    Completed,
    /// Export aborted with an error diagnostic.
    Failed,
}

/// Real-time progress snapshot emitted to CLI or Editor UI progress bars.
#[derive(Debug, Clone)]
pub struct ExportProgress {
    /// Current pipeline stage.
    pub stage: ExportStage,
    /// Normalized completion ratio in `[0.0, 1.0]`.
    pub fraction: f32,
    /// Human-readable status text describing the current operation.
    pub message: String,
}

/// Asynchronous event streamed by [`spawn_export_pipeline`].
#[derive(Debug, Clone)]
pub enum ExportPipelineEvent {
    /// Incremental progress update.
    Progress(ExportProgress),
    /// Pipeline completed successfully with final bundle summary.
    Finished(Box<ExportOutcome>),
    /// Pipeline failed with a descriptive error message.
    Error(String),
}

/// Input parameters configuring a standalone project export run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRequest {
    /// Project workspace root containing `aeon_project.json`, `Content/`, and `Worlds/`.
    pub project_root: PathBuf,
    /// Additional `.aeworld` paths to bundle alongside the `aeon_project.json` entry world.
    pub selected_worlds: Vec<PathBuf>,
    /// Target desktop platform.
    pub target: ExportTarget,
    /// Block compression profile for `game.aepak`.
    pub compression: CookCompressionProfile,
    /// Destination directory where `game.aepak` and runtime executable are staged.
    pub output_dir: PathBuf,
    /// When `true`, compiles `ae_runtime --release` for `target`.
    pub build_binary: bool,
    /// Optional workspace root containing `Cargo.toml` (defaults to current working directory).
    pub workspace_root: Option<PathBuf>,
    /// Optional build size budget policy failing the export if `game.aepak` exceeds limits.
    pub budget: Option<BuildSizeBudget>,
    /// Cargo compilation profile used when `build_binary` is `true`.
    pub build_profile: crate::preset::ExportBuildProfile,
    /// When `true`, purges target `Intermediate/<profile>` cook cache before packing.
    pub clean_before_build: bool,
    /// Optional app identity overrides (blank fields fall back to `aeon_project.json`).
    pub app_metadata: crate::preset::ExportAppMetadata,
    /// Non-secret Android release signing config (output format, keystore path, alias).
    pub android_signing: crate::preset::AndroidSigningConfig,
    /// Transient in-memory Android signing passwords (never persisted).
    pub android_signing_secrets: crate::preset::AndroidSigningSecrets,
}

/// Final artifact summary produced by a successful [`run_export_pipeline`] execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOutcome {
    /// Destination bundle directory.
    pub output_dir: PathBuf,
    /// Path to generated `game.aepak`.
    pub pak_path: PathBuf,
    /// Path to staged runtime executable when `build_binary` was `true`.
    pub executable_path: Option<PathBuf>,
    /// Cooking and packing statistics.
    pub summary: CookSummary,
    /// Number of worlds bundled into `game.aepak`.
    pub worlds_packed: usize,
    /// Non-fatal dependency warnings encountered during scanning.
    pub warnings: Vec<String>,
}

/// Executes the full export pipeline synchronously, forwarding progress updates to `progress_cb`.
///
/// # Errors
/// Returns [`ExportError`] if preflight checks (when `build_binary` is `true`), dependency
/// scanning, asset cooking, runtime compilation, or output verification fail.
pub fn run_export_pipeline(
    req: &ExportRequest,
    progress_cb: impl FnMut(ExportProgress),
) -> ExportResult<ExportOutcome> {
    let never = std::sync::atomic::AtomicBool::new(false);
    run_export_pipeline_cancellable(req, &never, progress_cb)
}

/// Executes the full export pipeline synchronously, aborting cleanly with [`ExportError::Cancelled`]
/// whenever `cancel` flips to `true` between pipeline stages.
pub fn run_export_pipeline_cancellable(
    req: &ExportRequest,
    cancel: &std::sync::atomic::AtomicBool,
    mut progress_cb: impl FnMut(ExportProgress),
) -> ExportResult<ExportOutcome> {
    let check_cancel = || {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            Err(ExportError::Cancelled)
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    progress_cb(ExportProgress {
        stage: ExportStage::Preflight,
        fraction: 0.05,
        message: format!("Checking toolchain for {}...", req.target.display_name()),
    });

    if req.clean_before_build {
        let _ = crate::preset::clean_intermediate_cache(&req.project_root, req.target)?;
    }

    let workspace_root_owned = resolve_workspace_root(req.workspace_root.as_deref());
    let workspace_root = workspace_root_owned.as_path();
    let uses_prebuilt_desktop = req.build_binary
        && req.target != ExportTarget::AndroidArm64
        && !has_runtime_workspace(workspace_root)
        && find_prebuilt_runtime(workspace_root, req.target).is_some();

    if req.build_binary && !uses_prebuilt_desktop {
        let report = preflight_check(req.target);
        if !report.is_ready() {
            return Err(ExportError::ToolchainMissing(
                report.missing_hints.join("; "),
            ));
        }
    }

    check_cancel()?;
    progress_cb(ExportProgress {
        stage: ExportStage::ScanningDependencies,
        fraction: 0.12,
        message: "Scanning worlds and asset dependencies...".to_string(),
    });
    let graph = collect_project_dependencies(&req.project_root, &req.selected_worlds)?;

    check_cancel()?;
    std::fs::create_dir_all(&req.output_dir)?;
    let pak_path = req.output_dir.join("game.aepak");
    let summary = cook_and_pack_project(
        &graph,
        &pak_path,
        req.target.texture_profile(),
        req.compression,
        req.budget.as_ref(),
        &mut |cook_frac, msg| {
            progress_cb(ExportProgress {
                stage: ExportStage::CookingAndPacking,
                fraction: 0.15 + cook_frac.clamp(0.0, 1.0) * 0.45,
                message: msg.to_string(),
            });
        },
    )?;

    check_cancel()?;
    if req.build_binary {
        progress_cb(ExportProgress {
            stage: ExportStage::CompilingRuntime,
            fraction: 0.65,
            message: if uses_prebuilt_desktop {
                format!(
                    "Staging prebuilt {} for {}...",
                    req.target.binary_filename(),
                    req.target.display_name()
                )
            } else {
                format!(
                    "Compiling ae_runtime ({}, --target {})...",
                    req.build_profile.display_name(),
                    req.target.cargo_triple()
                )
            },
        });
    }

    let fallback_app_name =
        serde_json::from_slice::<crate::dependency_graph::ExportProjectManifest>(
            &graph.project_config_bytes,
        )
        .ok()
        .map(|m| m.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Aeon Game".to_string());

    let mut extra_warnings = Vec::new();
    let executable_path = match req.target {
        ExportTarget::LinuxX86_64 => stage_linux_bundle(&LinuxBundleRequest {
            project_root: &req.project_root,
            workspace_root,
            output_dir: &req.output_dir,
            pak_path: &pak_path,
            build_binary: req.build_binary,
            profile: req.build_profile,
            app_metadata: &req.app_metadata,
            fallback_app_name: &fallback_app_name,
        })?,
        ExportTarget::WindowsX86_64Gnu | ExportTarget::WindowsX86_64Msvc => {
            stage_windows_bundle(&WindowsBundleRequest {
                project_root: &req.project_root,
                workspace_root,
                output_dir: &req.output_dir,
                pak_path: &pak_path,
                target: req.target,
                build_binary: req.build_binary,
                profile: req.build_profile,
                app_metadata: &req.app_metadata,
                fallback_app_name: &fallback_app_name,
            })?
        }
        ExportTarget::AndroidArm64 => {
            let android_outcome = stage_android_bundle(&AndroidBundleRequest {
                project_root: &req.project_root,
                workspace_root,
                project_config_bytes: &graph.project_config_bytes,
                output_dir: &req.output_dir,
                pak_path: &pak_path,
                build_binary: req.build_binary,
                build_profile: req.build_profile,
                app_metadata: &req.app_metadata,
                signing: &req.android_signing,
                signing_secrets: &req.android_signing_secrets,
            })?;
            extra_warnings.extend(android_outcome.warnings);
            android_outcome.primary_artifact
        }
    };

    check_cancel()?;

    progress_cb(ExportProgress {
        stage: ExportStage::StagingOutput,
        fraction: 0.92,
        message: "Verifying exported game.aepak archive...".to_string(),
    });

    let reader = open_pak_file(&pak_path)?;
    if reader.index().entries.is_empty() {
        return Err(ExportError::ProjectNotFound(
            "Exported game.aepak contains zero entries".to_string(),
        ));
    }

    let mut warnings = graph.warnings;
    warnings.extend(extra_warnings);

    let outcome = ExportOutcome {
        output_dir: req.output_dir.clone(),
        pak_path,
        executable_path,
        summary,
        worlds_packed: graph.worlds.len(),
        warnings,
    };

    progress_cb(ExportProgress {
        stage: ExportStage::Completed,
        fraction: 1.0,
        message: format!(
            "Export complete ({} worlds, {} assets, {:.1} KB).",
            outcome.worlds_packed,
            outcome.summary.total_assets,
            outcome.summary.pak_bytes as f64 / 1024.0
        ),
    });

    Ok(outcome)
}

fn resolve_workspace_root(explicit: Option<&Path>) -> PathBuf {
    if let Some(root) = explicit {
        return root.to_path_buf();
    }
    if Path::new("crates/ae_runtime/Cargo.toml").is_file() {
        return PathBuf::from(".");
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Launches [`run_export_pipeline`] on a background worker thread and streams [`ExportPipelineEvent`]
/// updates over a non-blocking `mpsc::Receiver`.
#[must_use]
pub fn spawn_export_pipeline(req: ExportRequest) -> mpsc::Receiver<ExportPipelineEvent> {
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    spawn_export_pipeline_cancellable(req, cancel)
}

/// Launches [`run_export_pipeline_cancellable`] on a background thread using `cancel` to abort
/// cleanly between pipeline stages.
#[must_use]
pub fn spawn_export_pipeline_cancellable(
    req: ExportRequest,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> mpsc::Receiver<ExportPipelineEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = run_export_pipeline_cancellable(&req, &cancel, |prog| {
            let _ = tx.send(ExportPipelineEvent::Progress(prog));
        });
        match result {
            Ok(outcome) => {
                let _ = tx.send(ExportPipelineEvent::Finished(Box::new(outcome)));
            }
            Err(err) => {
                let _ = tx.send(ExportPipelineEvent::Error(err.to_string()));
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::{EntityRecord, GuidGenerator, ProjectWorkspaceLayout, WorldDocument};

    #[test]
    fn test_export_pipeline_stages_linux_and_windows_bundles_without_cargo_build() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_export_pipe_{nanos}"));
        let layout = ProjectWorkspaceLayout::new(&root);
        layout.ensure_directories().expect("ensure dirs");

        std::fs::write(
            root.join("aeon_project.json"),
            br#"{"name":"PipeTest","entry_scene":"Worlds/MainWorld/world.aeworld","is_2d":false}"#,
        )
        .expect("write project json");

        let mut ids = GuidGenerator::from_seed(99);
        let mut doc = WorldDocument::new(ids.next_entity_guid(), false, 128.0);
        doc.insert_entity_at(
            [0.0, 0.0, 0.0],
            EntityRecord::new(ids.next_entity_guid(), None),
        );
        doc.save_partitioned_dir(&layout.worlds_dir().join("MainWorld"), None)
            .expect("save world");

        let linux_out = root.join("dist_linux");
        let linux_req = ExportRequest {
            project_root: root.clone(),
            selected_worlds: Vec::new(),
            target: ExportTarget::LinuxX86_64,
            compression: CookCompressionProfile::FastLz4,
            output_dir: linux_out.clone(),
            build_binary: false,
            workspace_root: None,
            budget: None,
            build_profile: crate::preset::ExportBuildProfile::Release,
            clean_before_build: false,
            app_metadata: crate::preset::ExportAppMetadata::default(),
            android_signing: crate::preset::AndroidSigningConfig::default(),
            android_signing_secrets: crate::preset::AndroidSigningSecrets::default(),
        };
        let mut stages = Vec::new();
        let outcome = run_export_pipeline(&linux_req, |p| stages.push(p.stage))
            .expect("linux package export must succeed");
        assert!(outcome.pak_path.is_file());
        assert!(linux_out.join("run_game.sh").is_file());
        assert!(linux_out.join("icon.png").is_file());
        assert!(linux_out.join("pipetest.desktop").is_file());
        assert_eq!(stages.first().copied(), Some(ExportStage::Preflight));
        assert_eq!(stages.last().copied(), Some(ExportStage::Completed));

        let win_out = root.join("dist_win");
        let win_req = ExportRequest {
            target: ExportTarget::WindowsX86_64Gnu,
            output_dir: win_out.clone(),
            ..linux_req
        };
        let win_outcome =
            run_export_pipeline(&win_req, |_| {}).expect("windows package export must succeed");
        assert!(win_outcome.pak_path.is_file());
        assert!(win_out.join("run_game.bat").is_file());

        let android_out = root.join("dist_android");
        let android_req = ExportRequest {
            target: ExportTarget::AndroidArm64,
            output_dir: android_out.clone(),
            ..win_req
        };
        let android_outcome =
            run_export_pipeline(&android_req, |_| {}).expect("android package export must succeed");
        assert!(android_outcome.pak_path.is_file());
        assert!(
            android_out
                .join("android_project/app/src/main/assets/game.aepak")
                .is_file()
        );
        assert!(
            android_out
                .join("android_project/app/src/main/AndroidManifest.xml")
                .is_file()
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_export_pipeline_packs_wasm_rhai_and_cooked_aedata_and_skips_build_dirs() {
        use ae_plugin_api::{
            ScriptAttachment, ScriptDataAsset, ScriptDataValue, ScriptLanguageKind,
            ScriptPropertyValue, ScriptStack,
        };
        use ae_world::{
            ComponentRecord, PakFileVfsProvider, SCRIPT_DATA_MAGIC, ScriptDataCache, WorldDocument,
            encode_script_data_json_pretty,
        };

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_export_scripts_{nanos}"));
        let layout = ProjectWorkspaceLayout::new(&root);
        layout.ensure_directories().expect("ensure dirs");

        std::fs::write(
            root.join("aeon_project.json"),
            br#"{"name":"ScriptPack","entry_scene":"Worlds/MainWorld/world.aeworld","is_2d":false}"#,
        )
        .expect("write project json");

        // Author .wasm, .rhai, and JSON .aedata (including nested .aedata ref) + excluded dirs.
        std::fs::create_dir_all(layout.content_dir().join("Data")).expect("mkdir data");
        let nested_data = encode_script_data_json_pretty(
            &ScriptDataAsset::new("AmmoType").with_field("caliber", ScriptDataValue::Int(9)),
        )
        .expect("encode ammo");
        std::fs::write(layout.content_dir().join("Data/ammo.aedata"), nested_data)
            .expect("write ammo");

        let weapon_data = encode_script_data_json_pretty(
            &ScriptDataAsset::new("WeaponStats")
                .with_field("damage", ScriptDataValue::Float(55.0))
                .with_field(
                    "ammo_ref",
                    ScriptDataValue::AssetPath("Content/Data/ammo.aedata".to_string()),
                ),
        )
        .expect("encode weapon");
        std::fs::write(layout.content_dir().join("Data/rifle.aedata"), weapon_data)
            .expect("write rifle");

        std::fs::write(layout.scripts_dir().join("mover.wasm"), b"\0asm\x01\0\0\0")
            .expect("write wasm");
        std::fs::write(
            layout.scripts_dir().join("enemy_ai.rhai"),
            b"fn ae_update(dt) {}",
        )
        .expect("write rhai");

        let excluded_target = layout.script_target_dir().join("debug");
        std::fs::create_dir_all(&excluded_target).expect("mkdir excluded target");
        std::fs::write(excluded_target.join("noise.wasm"), b"\0asm").expect("write noise wasm");

        let mut stack = ScriptStack::new();
        let mut att = ScriptAttachment::new(1, "Scripts/mover.wasm", ScriptLanguageKind::Wasm);
        att.overrides.insert(
            "stats".to_string(),
            ScriptPropertyValue::AssetPath("Content/Data/rifle.aedata".to_string()),
        );
        stack.push(att);
        stack.push(ScriptAttachment::new(
            2,
            "Scripts/enemy_ai.rhai",
            ScriptLanguageKind::Rhai,
        ));

        let mut ids = GuidGenerator::from_seed(303);
        let mut doc = WorldDocument::new(ids.next_entity_guid(), false, 128.0);
        let mut ent = EntityRecord::new(ids.next_entity_guid(), None);
        ent.components
            .push(ComponentRecord::from_value("ScriptStack", 1, &stack).expect("encode stack"));
        doc.insert_entity_at([0.0, 0.0, 0.0], ent);
        doc.save_partitioned_dir(&layout.worlds_dir().join("MainWorld"), None)
            .expect("save world");

        let out_dir = root.join("dist_scripts");
        let outcome = run_export_pipeline(
            &ExportRequest {
                project_root: root.clone(),
                selected_worlds: Vec::new(),
                target: ExportTarget::LinuxX86_64,
                compression: CookCompressionProfile::FastLz4,
                output_dir: out_dir,
                build_binary: false,
                workspace_root: None,
                budget: None,
                build_profile: crate::preset::ExportBuildProfile::Release,
                clean_before_build: false,
                app_metadata: crate::preset::ExportAppMetadata::default(),
                android_signing: crate::preset::AndroidSigningConfig::default(),
                android_signing_secrets: crate::preset::AndroidSigningSecrets::default(),
            },
            |_| {},
        )
        .expect("export scripts and data");

        assert_eq!(outcome.summary.total_assets, 4);
        assert!(outcome.warnings.is_empty());

        let pak_reader = open_pak_file(&outcome.pak_path).expect("open game.aepak");
        let entries: Vec<String> = pak_reader
            .index()
            .entries
            .iter()
            .map(|e| e.virtual_path.clone())
            .collect();
        assert!(entries.contains(&"Scripts/mover.wasm".to_string()));
        assert!(entries.contains(&"Scripts/enemy_ai.rhai".to_string()));
        assert!(entries.contains(&"Content/Data/rifle.aedata".to_string()));
        assert!(entries.contains(&"Content/Data/ammo.aedata".to_string()));

        // Cooperative cancellation must abort cleanly before touching output artifacts.
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        let cancel_res = run_export_pipeline_cancellable(
            &ExportRequest {
                project_root: root.clone(),
                selected_worlds: Vec::new(),
                target: ExportTarget::LinuxX86_64,
                compression: CookCompressionProfile::FastLz4,
                output_dir: root.join("dist_cancelled"),
                build_binary: false,
                workspace_root: None,
                budget: None,
                build_profile: crate::preset::ExportBuildProfile::Release,
                clean_before_build: false,
                app_metadata: crate::preset::ExportAppMetadata::default(),
                android_signing: crate::preset::AndroidSigningConfig::default(),
                android_signing_secrets: crate::preset::AndroidSigningSecrets::default(),
            },
            &cancelled,
            |_| {},
        );
        assert!(matches!(cancel_res, Err(ExportError::Cancelled)));
        assert!(!entries.iter().any(|p| p.contains("noise.wasm")));

        let vfs = PakFileVfsProvider::open(&outcome.pak_path).expect("mount pak vfs");
        let raw_rifle = ae_world::VfsProvider::read_bytes(&vfs, "Content/Data/rifle.aedata")
            .expect("read cooked rifle.aedata");
        assert!(raw_rifle.starts_with(&SCRIPT_DATA_MAGIC));

        let mut cache = ScriptDataCache::new();
        let cached_rifle = cache
            .load_from_vfs(&vfs, "Content/Data/rifle.aedata")
            .expect("decode rifle via ScriptDataCache");
        let cached_ammo = cache
            .load_from_vfs(&vfs, "Content/Data/ammo.aedata")
            .expect("decode ammo via ScriptDataCache");
        assert_eq!(cached_rifle.get_f32("damage"), Some(55.0));
        assert_eq!(cached_ammo.get_i64("caliber"), Some(9));

        let _ = std::fs::remove_dir_all(&root);
    }
}
