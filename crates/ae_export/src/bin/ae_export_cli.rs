// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Command-line interface for exporting standalone Aeon Engine projects (`game.aepak` +
//! `ae_runtime` executable) with optional [`BuildSizeBudget`] ceiling enforcement.

use ae_export::{
    BuildSizeBudget, CookCompressionProfile, ExportRequest, ExportTarget, run_export_pipeline,
};
use std::path::PathBuf;

fn parse_optional_u64(flag: &str, raw: Option<String>) -> Result<u64, String> {
    let val = raw.ok_or_else(|| format!("Missing value for {flag}"))?;
    val.parse::<u64>()
        .map_err(|_| format!("Invalid non-negative integer for {flag}: '{val}'"))
}

fn has_any_budget(budget: &BuildSizeBudget) -> bool {
    budget.max_total_pak_bytes.is_some()
        || budget.max_texture_bytes.is_some()
        || budget.max_ui_atlas_bytes.is_some()
        || budget.max_hit_mask_bytes.is_some()
        || budget.max_audio_bytes.is_some()
        || budget.max_mesh_bytes.is_some()
        || budget.max_single_asset_bytes.is_some()
}

fn parse_export_cli_args(
    raw_args: impl IntoIterator<Item = String>,
) -> Result<ExportRequest, String> {
    let mut project_root = PathBuf::from(".");
    let mut output_dir = PathBuf::from("dist_export/standalone");
    let mut target = ExportTarget::LinuxX86_64;
    let mut compression = CookCompressionProfile::FastLz4;
    let mut build_binary = true;
    let mut selected_worlds = Vec::new();
    let mut budget = BuildSizeBudget::default();

    let mut args = raw_args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project" => {
                if let Some(val) = args.next() {
                    project_root = PathBuf::from(val);
                }
            }
            "--out" => {
                if let Some(val) = args.next() {
                    output_dir = PathBuf::from(val);
                }
            }
            "--target" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Missing value for --target".to_string())?;
                target = match val.to_ascii_lowercase().as_str() {
                    "linux" => ExportTarget::LinuxX86_64,
                    "windows" | "windows-gnu" => ExportTarget::WindowsX86_64Gnu,
                    "windows-msvc" => ExportTarget::WindowsX86_64Msvc,
                    "android" | "android-arm64" => ExportTarget::AndroidArm64,
                    other => {
                        return Err(format!(
                            "Unsupported --target '{other}' (expected linux, windows-gnu, windows-msvc, android)"
                        ));
                    }
                };
            }
            "--compression" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Missing value for --compression".to_string())?;
                compression = match val.to_ascii_lowercase().as_str() {
                    "lz4" | "fast" => CookCompressionProfile::FastLz4,
                    "raw" | "none" => CookCompressionProfile::UncompressedRaw,
                    other => {
                        return Err(format!(
                            "Unsupported --compression '{other}' (expected lz4 or raw)"
                        ));
                    }
                };
            }
            "--world" => {
                if let Some(val) = args.next() {
                    selected_worlds.push(PathBuf::from(val));
                }
            }
            "--max-pak-bytes" => {
                budget.max_total_pak_bytes =
                    Some(parse_optional_u64("--max-pak-bytes", args.next())?);
            }
            "--max-texture-bytes" => {
                budget.max_texture_bytes =
                    Some(parse_optional_u64("--max-texture-bytes", args.next())?);
            }
            "--max-ui-atlas-bytes" => {
                budget.max_ui_atlas_bytes =
                    Some(parse_optional_u64("--max-ui-atlas-bytes", args.next())?);
            }
            "--max-hit-mask-bytes" => {
                budget.max_hit_mask_bytes =
                    Some(parse_optional_u64("--max-hit-mask-bytes", args.next())?);
            }
            "--max-audio-bytes" => {
                budget.max_audio_bytes =
                    Some(parse_optional_u64("--max-audio-bytes", args.next())?);
            }
            "--max-mesh-bytes" => {
                budget.max_mesh_bytes = Some(parse_optional_u64("--max-mesh-bytes", args.next())?);
            }
            "--max-single-asset-bytes" => {
                budget.max_single_asset_bytes =
                    Some(parse_optional_u64("--max-single-asset-bytes", args.next())?);
            }
            "--no-build" => build_binary = false,
            other => {
                return Err(format!("Unknown argument: {other}"));
            }
        }
    }

    Ok(ExportRequest {
        project_root,
        selected_worlds,
        target,
        compression,
        output_dir,
        build_binary,
        workspace_root: None,
        budget: has_any_budget(&budget).then_some(budget),
        build_profile: ae_export::ExportBuildProfile::Release,
        clean_before_build: false,
        app_metadata: ae_export::ExportAppMetadata::default(),
        android_signing: ae_export::AndroidSigningConfig::default(),
        android_signing_secrets: ae_export::AndroidSigningSecrets::default(),
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let req = parse_export_cli_args(std::env::args().skip(1))?;
    let outcome = run_export_pipeline(&req, |prog| {
        log::info!("[{:>3.0}%] {}", prog.fraction * 100.0, prog.message);
    })?;
    log::info!(
        "Exported {} worlds ({} assets) to {}",
        outcome.worlds_packed,
        outcome.summary.total_assets,
        outcome.output_dir.display()
    );
    for warn in &outcome.warnings {
        log::warn!("{warn}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_budget_flags_parse_and_reject_invalid_values() {
        let req = parse_export_cli_args([
            "--no-build".to_string(),
            "--target".to_string(),
            "linux".to_string(),
            "--max-pak-bytes".to_string(),
            "4096".to_string(),
            "--max-ui-atlas-bytes".to_string(),
            "1024".to_string(),
        ])
        .expect("parse valid args");
        assert!(!req.build_binary);
        let budget = req.budget.expect("budget enabled");
        assert_eq!(budget.max_total_pak_bytes, Some(4096));
        assert_eq!(budget.max_ui_atlas_bytes, Some(1024));
        assert_eq!(budget.max_texture_bytes, None);

        // Negative cases: missing value, non-numeric ceiling, unknown flag.
        assert!(parse_export_cli_args(["--max-pak-bytes".to_string()]).is_err());
        assert!(parse_export_cli_args(["--max-pak-bytes".to_string(), "abc".to_string()]).is_err());
        assert!(parse_export_cli_args(["--bogus".to_string()]).is_err());
    }
}
