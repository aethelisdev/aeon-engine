// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end tests verifying offline opt-in 1-bit `.hitmask` baking inside `game.aepak`,
//! runtime VFS mask decoding without GPU readbacks, and atomic build-size budget rejection.

use ae_export::{
    BuildSizeBudget, CookCompressionProfile, ExportError, ExportRequest, ExportTarget,
    run_export_pipeline,
};
use ae_ui_core::alpha_mask::CpuAlphaHitMask;
use ae_world::{
    AssetKind, AssetMeta, ComponentRecord, EntityRecord, GuidGenerator, PakFileVfsProvider,
    ProjectWorkspaceLayout, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding, VfsProvider,
    WorldDocument,
};
use std::path::PathBuf;

fn build_fixture_project(tag: &str, generate_hit_mask: bool) -> (PathBuf, String) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!("ae_export_bake_{tag}_{nanos}"));
    let layout = ProjectWorkspaceLayout::new(&root);
    layout.ensure_directories().expect("ensure dirs");

    std::fs::write(
        root.join("aeon_project.json"),
        br#"{"name":"BakeBudgetTest","entry_scene":"Worlds/MainWorld/world.aeworld","is_2d":true}"#,
    )
    .expect("write project json");

    let tex_rel = "Content/ui/button.png".to_string();
    let tex_path = root.join(&tex_rel);
    std::fs::create_dir_all(tex_path.parent().expect("parent")).expect("mkdir");

    // 2x2 RGBA: top-left transparent, top-right opaque, bottom-left opaque, bottom-right transparent.
    let img = image::RgbaImage::from_fn(2, 2, |x, y| {
        if x != y {
            image::Rgba([255, 200, 100, 255])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    img.save(&tex_path).expect("save png");

    let mut meta =
        AssetMeta::ensure_for_asset_file(&tex_path, AssetKind::Texture, &tex_rel).expect("meta");
    meta.generate_alpha_hit_mask = generate_hit_mask;
    std::fs::write(
        AssetMeta::companion_path(&tex_path),
        meta.encode().expect("encode meta"),
    )
    .expect("write updated meta");

    let mut ids = GuidGenerator::from_seed(404);
    let mut doc = WorldDocument::new(ids.next_entity_guid(), true, 128.0);
    let mut ent = EntityRecord::new(ids.next_entity_guid(), None);
    ent.components.push(
        ComponentRecord::from_value(
            SCENE_ASSET_BINDING_TYPE,
            1,
            &SceneAssetBinding {
                model_path: None,
                sprite_path: Some(tex_rel.clone()),
                line_texture_path: None,
                line_uv1_texture_path: None,
                line_shader_path: None,
                lod_group: None,
            },
        )
        .expect("binding"),
    );
    doc.insert_entity_at([0.0, 0.0, 0.0], ent);
    doc.save_partitioned_dir(&layout.worlds_dir().join("MainWorld"), None)
        .expect("save world");

    (root, tex_rel)
}

#[test]
fn export_pipeline_bakes_opt_in_hit_mask_for_runtime_vfs_sampling() {
    let (root, tex_rel) = build_fixture_project("hitmask", true);
    let out_dir = root.join("dist");

    let req = ExportRequest {
        project_root: root.clone(),
        selected_worlds: Vec::new(),
        target: ExportTarget::LinuxX86_64,
        compression: CookCompressionProfile::FastLz4,
        output_dir: out_dir,
        build_binary: false,
        workspace_root: None,
        budget: None,
        build_profile: ae_export::ExportBuildProfile::Release,
        clean_before_build: false,
        app_metadata: ae_export::ExportAppMetadata::default(),
        android_signing: ae_export::AndroidSigningConfig::default(),
        android_signing_secrets: ae_export::AndroidSigningSecrets::default(),
    };

    let outcome = run_export_pipeline(&req, |_| {}).expect("export with hitmask");
    assert_eq!(outcome.summary.hit_masks_baked, 1);
    assert!(outcome.summary.size_report.hit_mask_bytes > 0);

    let vfs = PakFileVfsProvider::open(&outcome.pak_path).expect("mount pak vfs");
    let mask_path = CpuAlphaHitMask::companion_virtual_path(&tex_rel);
    let raw_mask = vfs
        .read_bytes(&mask_path)
        .expect("read baked .hitmask from .aepak");
    let decoded = CpuAlphaHitMask::decode_binary(&raw_mask).expect("decode offline hitmask");
    assert!(!decoded.sample_uv(0.25, 0.25));
    assert!(decoded.sample_uv(0.75, 0.25));
    assert!(decoded.sample_uv(0.25, 0.75));
    assert!(!decoded.sample_uv(0.75, 0.75));

    // Re-running hits cache for texture and companion .hitmask without failing.
    let second = run_export_pipeline(&req, |_| {}).expect("second export");
    assert_eq!(second.summary.cache_hits, 1);
    assert_eq!(second.summary.hit_masks_baked, 1);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn export_pipeline_rejects_over_budget_pak_without_overwriting_existing_archive() {
    let (root, _tex_rel) = build_fixture_project("budget", true);
    let out_dir = root.join("dist");
    let base_req = ExportRequest {
        project_root: root.clone(),
        selected_worlds: Vec::new(),
        target: ExportTarget::LinuxX86_64,
        compression: CookCompressionProfile::FastLz4,
        output_dir: out_dir,
        build_binary: false,
        workspace_root: None,
        budget: None,
        build_profile: ae_export::ExportBuildProfile::Release,
        clean_before_build: false,
        app_metadata: ae_export::ExportAppMetadata::default(),
        android_signing: ae_export::AndroidSigningConfig::default(),
        android_signing_secrets: ae_export::AndroidSigningSecrets::default(),
    };

    let first = run_export_pipeline(&base_req, |_| {}).expect("baseline export");
    let original_bytes = std::fs::read(&first.pak_path).expect("read original pak");

    let tight_req = ExportRequest {
        budget: Some(BuildSizeBudget {
            max_total_pak_bytes: Some(first.summary.pak_bytes.saturating_sub(1)),
            ..BuildSizeBudget::default()
        }),
        ..base_req
    };
    let err = run_export_pipeline(&tight_req, |_| {}).expect_err("must reject over-budget pak");
    assert!(matches!(
        err,
        ExportError::BudgetExceeded { category, .. } if category == "total_pak"
    ));

    // Existing valid archive stays intact and no stale .tmp file lingers.
    let after_bytes = std::fs::read(&first.pak_path).expect("read preserved pak");
    assert_eq!(after_bytes, original_bytes);
    assert!(!first.pak_path.with_extension("aepak.tmp").exists());

    let _ = std::fs::remove_dir_all(&root);
}
