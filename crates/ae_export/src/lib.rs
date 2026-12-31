// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone project export pipeline: dependency graph scanning, incremental parallel
//! `Intermediate/` asset cooking, `16`-byte aligned `.aepak` packaging, and Linux/Windows
//! `ae_runtime` bundle generation.

pub mod budget;
pub mod cooker;
pub mod dependency_graph;
pub mod error;
pub mod pipeline;
pub mod preset;
pub mod scene_manifest_state;
pub mod targets;
pub mod ui_bake;
pub mod ui_font_subset;

pub use ae_ui_core::{UI_ATLAS_MANIFEST_EXTENSION, UiAtlasManifest, UiAtlasRegion};
pub use budget::{BuildSizeBudget, BuildSizeReport, PakEntryBudgetRole};
pub use cooker::{CookCompressionProfile, CookSummary, cook_and_pack_project};
pub use dependency_graph::{
    DependencyGraph, DiscoveredAsset, DiscoveredWorld, ExportProjectManifest,
    collect_project_dependencies,
};
pub use error::{ExportError, ExportResult};
pub use pipeline::{
    ExportOutcome, ExportPipelineEvent, ExportProgress, ExportRequest, ExportStage,
    run_export_pipeline, run_export_pipeline_cancellable, spawn_export_pipeline,
    spawn_export_pipeline_cancellable,
};
pub use preset::{
    AndroidOutputFormat, AndroidSigningConfig, AndroidSigningSecrets, EXPORT_PRESETS_FILENAME,
    ExportAppMetadata, ExportBuildProfile, ExportPreset, clean_intermediate_cache,
    load_export_preset, save_export_preset,
};
pub use scene_manifest_state::{ProjectSceneManifestState, SceneManifestEntryDraft};
pub use targets::android_signing::{
    ENV_KEY_ALIAS, ENV_KEY_PASSWORD, ENV_KEYSTORE_PATH, ENV_STORE_PASSWORD, KeystoreGenRequest,
    generate_android_keystore,
};
pub use targets::pe_resources::{
    PeVersionMetadata, embed_pe_icon_and_version, patch_pe32_plus_resources,
};
pub use targets::{ExportTarget, PreflightReport, preflight_check};
