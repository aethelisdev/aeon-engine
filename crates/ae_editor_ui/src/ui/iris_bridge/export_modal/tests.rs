// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::types::{
    EXPORT_MODAL_TAG, ExportDialogState, ExportToolchainSnapshot, ExportWorldOption,
};
use super::view::{render_export_project_body, render_export_project_modal};
use ae_export::{BuildSizeReport, CookSummary, ExportOutcome, ExportTarget, PreflightReport};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::path::PathBuf;

#[test]
fn test_parse_budget_all_seven_fields_and_negative_cases() {
    let mut state = ExportDialogState::default();
    assert_eq!(state.parse_budget(), Ok(None));

    state.max_total_pak_bytes = " 1024 ".to_string();
    state.max_texture_bytes = "512".to_string();
    state.max_ui_atlas_bytes = "256".to_string();
    state.max_hit_mask_bytes = "64".to_string();
    state.max_audio_bytes = "128".to_string();
    state.max_mesh_bytes = "2048".to_string();
    state.max_single_asset_bytes = "512".to_string();

    let parsed = state.parse_budget().expect("valid budget").expect("some");
    assert_eq!(parsed.max_total_pak_bytes, Some(1024));
    assert_eq!(parsed.max_texture_bytes, Some(512));
    assert_eq!(parsed.max_ui_atlas_bytes, Some(256));
    assert_eq!(parsed.max_hit_mask_bytes, Some(64));
    assert_eq!(parsed.max_audio_bytes, Some(128));
    assert_eq!(parsed.max_mesh_bytes, Some(2048));
    assert_eq!(parsed.max_single_asset_bytes, Some(512));

    state.max_audio_bytes = "not-a-number".to_string();
    assert!(state.parse_budget().is_err());

    state.clear_budgets();
    assert_eq!(state.parse_budget(), Ok(None));
}

#[test]
fn test_selected_worlds_and_request_preserve_user_selection() {
    let mut state = ExportDialogState {
        project_root: PathBuf::from("my_game"),
        output_dir: "  dist/out  ".to_string(),
        ..Default::default()
    };
    state.set_discovered_worlds(vec![
        ExportWorldOption {
            path: PathBuf::from("Worlds/main.aeworld"),
            label: "Worlds/main.aeworld (Entry)".to_string(),
            selected: true,
            is_entry: true,
        },
        ExportWorldOption {
            path: PathBuf::from("Worlds/level2.aeworld"),
            label: "Worlds/level2.aeworld".to_string(),
            selected: true,
            is_entry: false,
        },
    ]);
    state.available_worlds[1].selected = false;

    // Refresh preserves prior unchecked state for level2.
    state.set_discovered_worlds(vec![
        ExportWorldOption {
            path: PathBuf::from("Worlds/main.aeworld"),
            label: "Worlds/main.aeworld (Entry)".to_string(),
            selected: true,
            is_entry: true,
        },
        ExportWorldOption {
            path: PathBuf::from("Worlds/level2.aeworld"),
            label: "Worlds/level2.aeworld".to_string(),
            selected: true,
            is_entry: false,
        },
    ]);

    let req = state.build_request().expect("valid request");
    assert_eq!(req.project_root, PathBuf::from("my_game"));
    assert_eq!(req.output_dir, PathBuf::from("dist/out"));
    assert_eq!(
        req.selected_worlds,
        vec![PathBuf::from("Worlds/main.aeworld")]
    );
}

#[test]
fn test_finish_outcome_stores_full_summary_and_warnings() {
    let mut state = ExportDialogState::default();
    let outcome = ExportOutcome {
        output_dir: PathBuf::from("dist/linux"),
        pak_path: PathBuf::from("dist/linux/game.aepak"),
        executable_path: Some(PathBuf::from("dist/linux/ae_runtime")),
        worlds_packed: 2,
        warnings: vec!["Missing texture foo.png".to_string()],
        summary: CookSummary {
            total_assets: 15,
            cache_hits: 10,
            cooked_fresh: 4,
            raw_copied: 1,
            hit_masks_baked: 3,
            ui_atlas_sprites: 8,
            font_subset_glyphs: 120,
            pak_bytes: 65_536,
            size_report: BuildSizeReport {
                total_pak_bytes: 65_536,
                texture_bytes: 30_000,
                ui_atlas_bytes: 4_000,
                hit_mask_bytes: 512,
                audio_bytes: 12_000,
                mesh_bytes: 18_000,
                largest_asset_bytes: 20_000,
            },
        },
    };
    state.finish_outcome(&outcome);
    assert!(!state.is_running);
    assert_eq!(state.progress, 1.0);
    assert!(state.status_message.contains("1 warning(s)"));
    let report = state.last_report.as_ref().expect("report stored");
    assert_eq!(report.summary.cache_hits, 10);
    assert_eq!(report.summary.font_subset_glyphs, 120);
    assert_eq!(report.size_report.audio_bytes, 12_000);
    assert_eq!(report.warnings.len(), 1);
}

#[test]
fn test_export_project_tabs_render_cleanly_including_collapsed_bounds() {
    let mut state = ExportDialogState {
        toolchain: Some(ExportToolchainSnapshot {
            preflight: PreflightReport {
                target: ExportTarget::AndroidArm64,
                rustup_target_installed: false,
                linker_available: false,
                missing_hints: vec!["rustup target add aarch64-linux-android".to_string()],
            },
            android_sdk_ready: true,
            android_ndk_ready: false,
            android_java_ready: true,
            android_gradle_ready: false,
        }),
        target: ExportTarget::AndroidArm64,
        ..Default::default()
    };

    for tab in 0..=2u8 {
        state.tab = tab;
        for (w, h) in [(780.0, 560.0), (0.0, 0.0)] {
            let mut tree = UiTree::new();
            let root = tree.create_root().expect("root");
            let mut bus = ActionBus::new();
            let mut scope = UiScope::new(&mut tree, root);
            render_export_project_body(&mut scope, &mut state, &mut bus, |inner| {
                inner.close_modal(EXPORT_MODAL_TAG.raw());
            });
            scope.finish_layout(Rect::new(0.0, 0.0, w, h));
            assert!(tree.len() > 5);
        }
    }
}

#[test]
fn test_export_project_modal_renders_when_opened() {
    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("root");
    let mut state = ExportDialogState::default();
    let mut bus = ActionBus::new();

    {
        let mut scope = UiScope::new(&mut tree, root_id);
        scope.open_modal(EXPORT_MODAL_TAG.raw());
        render_export_project_modal(&mut scope, &mut state, &mut bus);
        assert!(scope.is_modal_open(EXPORT_MODAL_TAG.raw()));
    }

    assert!(tree.len() > 5);
}

#[test]
fn test_export_preset_and_metadata_round_trip_and_negative_version_code() {
    let mut state = ExportDialogState {
        target: ExportTarget::AndroidArm64,
        build_profile: ae_export::ExportBuildProfile::Debug,
        clean_before_build: true,
        app_name: "Aeon Demo".to_string(),
        company_name: "Aeon Studio".to_string(),
        package_id: "com.aeon.demo".to_string(),
        version_name: "2.1.0".to_string(),
        version_code: "7".to_string(),
        icon_path: "Content/icon.png".to_string(),
        android_signing_enabled: true,
        android_output_format: ae_export::AndroidOutputFormat::Aab,
        android_keystore_path: "signing/release.jks".to_string(),
        android_key_alias: "demo".to_string(),
        android_store_password: "super-secret-password".to_string(),
        android_key_password: "key-secret-password".to_string(),
        max_audio_bytes: "4096".to_string(),
        ..Default::default()
    };

    let preset = state.to_preset().expect("valid preset");
    let json = serde_json::to_string(&preset).expect("serialize preset");
    assert!(!json.contains("super-secret-password"));
    assert!(!json.contains("key-secret-password"));

    let mut restored = ExportDialogState::default();
    restored.apply_preset(&preset);
    assert_eq!(restored.target, ExportTarget::AndroidArm64);
    assert_eq!(restored.build_profile, ae_export::ExportBuildProfile::Debug);
    assert!(restored.clean_before_build);
    assert_eq!(restored.app_name, "Aeon Demo");
    assert_eq!(restored.company_name, "Aeon Studio");
    assert_eq!(restored.package_id, "com.aeon.demo");
    assert_eq!(restored.version_name, "2.1.0");
    assert_eq!(restored.version_code, "7");
    assert_eq!(restored.icon_path, "Content/icon.png");
    assert!(restored.android_signing_enabled);
    assert_eq!(
        restored.android_output_format,
        ae_export::AndroidOutputFormat::Aab
    );
    assert_eq!(restored.android_keystore_path, "signing/release.jks");
    assert_eq!(restored.android_key_alias, "demo");
    assert!(restored.android_store_password.is_empty());
    assert!(restored.android_key_password.is_empty());
    assert_eq!(restored.max_audio_bytes, "4096");

    state.version_code = "0".to_string();
    assert!(state.parse_app_metadata().is_err());
    state.version_code = "abc".to_string();
    assert!(state.parse_app_metadata().is_err());
}

#[test]
fn test_export_icon_preview_node_and_password_masking() {
    let mut state = ExportDialogState {
        target: ExportTarget::AndroidArm64,
        android_signing_enabled: true,
        android_store_password: "secret-store-pass".to_string(),
        android_key_password: "secret-key-pass".to_string(),
        has_icon_preview: true,
        ..Default::default()
    };

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        render_export_project_body(&mut scope, &mut state, &mut bus, |inner| {
            inner.close_modal(EXPORT_MODAL_TAG.raw());
        });
    }

    assert!(
        tree.iter()
            .any(|(_, n)| n.external_texture == Some(super::types::EXPORT_ICON_PREVIEW_TEXTURE_ID))
    );
    assert!(!tree.iter().any(|(_, n)| {
        n.text.as_deref() == Some("secret-store-pass")
            || n.text.as_deref() == Some("secret-key-pass")
    }));
    assert!(tree.iter().any(|(_, n)| {
        n.text.as_deref().is_some_and(|t| t == "•••••••••••••••••")
    }));

    // Disabled preview flag omits the external texture node cleanly.
    state.has_icon_preview = false;
    let mut tree_no_icon = UiTree::new();
    let root_no_icon = tree_no_icon.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree_no_icon, root_no_icon);
        render_export_project_body(&mut scope, &mut state, &mut bus, |inner| {
            inner.close_modal(EXPORT_MODAL_TAG.raw());
        });
    }
    assert!(
        !tree_no_icon
            .iter()
            .any(|(_, n)| n.external_texture == Some(super::types::EXPORT_ICON_PREVIEW_TEXTURE_ID))
    );
}
