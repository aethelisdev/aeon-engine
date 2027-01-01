// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests for VFS UI asset bundle loading, atlas decoding, font subsets, and subtitles.

use ae_app::simulation_host::ui::UiRuntimeState;
use ae_app::{
    BAKED_FONT_SUBSET_VFS_PATH, STATIC_UI_ATLAS_BC7_VFS_PATH, StaticUiAtlasFormat,
    load_runtime_ui_vfs_bundle,
};
use ae_ecs::World;
use ae_plugin_api::{AssetGuid, EntityGuid, Name, UiAssetKind, UiCanvas, UiElement, UiText};
use ae_ui::reactive::{
    UiAnimClipAsset, UiAssetMigrator, UiLocaleAsset, UiStyleSheetAsset, UiThemeAsset,
};

const ACCESSIBILITY_CONFIG_VFS_PATH: &str = "Config/accessibility.json";
use ae_ui::reactive::style::{UiStyleDeclValue, UiStyleRef, UiStyleRuleDecl, UiTokenValue};
use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};

#[test]
fn loads_declarative_ui_assets_atlas_and_font_subset_from_vfs() {
    let mut sheet = UiStyleSheetAsset::new("hud_sheet");
    sheet.rules.push(ae_ui::reactive::UiStyleRule {
        selector: "UiText".to_owned(),
        declarations: vec![UiStyleRuleDecl {
            property: ae_ui::reactive::UiStyleProperty::FontSize,
            value: UiStyleDeclValue::Literal(UiTokenValue::Float(24.0)),
        }],
    });
    let sheet_json = sheet.to_pretty_json().expect("sheet json");

    let mut loc = UiLocaleAsset::new("en-US");
    loc.entries.insert("title".to_owned(), "Welcome".to_owned());
    let loc_json = loc.to_pretty_json().expect("loc json");

    let mut clip = UiAnimClipAsset::new("fade_in", 0.5);
    let clip_json = clip.to_pretty_json().expect("clip json");

    let subset_json = r#"{"glyph_count":2,"unicode_ranges":"U+0041-0042","codepoints":[65,66]}"#;
    let atlas_json = r#"{"width":64,"height":64,"regions":[{"id":"btn","x":0,"y":0,"width":32,"height":16,"uv_min":[0.0,0.0],"uv_max":[0.5,0.25]}]}"#;

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/hud.aeuistyle",
        AssetKind::Unknown,
        PakCodec::Raw,
        sheet_json.into_bytes(),
    );
    builder.add_asset(
        "Content/ui/en.aeuiloc",
        AssetKind::Unknown,
        PakCodec::Raw,
        loc_json.into_bytes(),
    );
    builder.add_asset(
        "Content/ui/fade.aeuianim",
        AssetKind::Unknown,
        PakCodec::Raw,
        clip_json.into_bytes(),
    );
    builder.add_asset(
        BAKED_FONT_SUBSET_VFS_PATH,
        AssetKind::Unknown,
        PakCodec::Raw,
        subset_json.as_bytes().to_vec(),
    );
    builder.add_asset(
        ae_app::ui_hit_masks::STATIC_UI_ATLAS_MANIFEST_PATH,
        AssetKind::Unknown,
        PakCodec::Raw,
        atlas_json.as_bytes().to_vec(),
    );
    builder.add_asset_with_guid(
        AssetGuid::from_raw(0x99),
        "Content/ui/badge.png",
        AssetKind::Texture,
        PakCodec::Raw,
        vec![255, 0, 0, 255],
    );
    builder.add_asset(
        ACCESSIBILITY_CONFIG_VFS_PATH,
        AssetKind::Unknown,
        PakCodec::Raw,
        br#"{"settings":{"high_contrast":true},"dyslexia_profile":{"enabled":true},"switch_access_enabled":true}"#.to_vec(),
    );

    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let lbl = world.spawn((
        ae_plugin_api::Parent(canvas),
        EntityGuid(1),
        Name("Lbl".to_owned()),
        UiElement::default(),
        UiText::new("@title", 14.0),
        UiStyleRef::new("UiText"),
    ));
    let mut runtime = UiRuntimeState::new();
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);

    assert_eq!(report.stylesheets, 1);
    assert_eq!(report.locales, 1);
    assert_eq!(report.anim_clips, 1);
    assert_eq!(report.font_subset_glyphs, 2);
    assert!(report.atlas_manifest.is_some());
    assert!(runtime.assets_meta.static_atlas.is_some());
    assert!(runtime.assets_meta.baked_font_subset.is_some());
    assert!(runtime.anim_clips.contains_key("fade_in"));
    let a11y_cfg = runtime
        .assets_meta
        .accessibility_config
        .as_ref()
        .expect("accessibility config");
    assert!(a11y_cfg.settings.high_contrast);
    assert!(a11y_cfg.dyslexia_profile.enabled);
    assert!(a11y_cfg.switch_access_enabled);
    assert!((world.get_cloned::<UiText>(lbl).expect("txt").font_size - 24.0).abs() < 1e-4);
}

#[test]
fn vfs_bundle_migrates_v1_ui_assets_tracks_preload_bytes_and_rejects_malformed_json() {
    use ae_plugin_api::{UiAssetKind, UiCanvas};
    use ae_ui::flow::UiScreenLifecycleEvent;
    use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};

    let mut theme_src = UiThemeAsset::dark_default();
    theme_src.theme_id = "legacy_dark".to_owned();
    let v1_theme = theme_src.to_pretty_json().expect("theme json").replacen(
        "\"format_version\": 2",
        "\"format_version\": 1",
        1,
    );
    let v1_template = r#"{
        "header": { "format_version": 1, "kind": "Template", "asset_guid": 22 },
        "asset_guid": 22,
        "name": "MigratedBtn",
        "nodes": [],
        "variant_axes": [],
        "exposed_props": []
    }"#;
    let malformed_theme = r#"{ "header": { "format_version": 999, "kind": "Theme" } }"#;

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/legacy.aeuitheme",
        AssetKind::Unknown,
        PakCodec::Raw,
        v1_theme.as_bytes().to_vec(),
    );
    builder.add_asset(
        "Content/ui/migrated_btn.aeuitemplate",
        AssetKind::Unknown,
        PakCodec::Raw,
        v1_template.as_bytes().to_vec(),
    );
    builder.add_asset(
        "Content/ui/bad_future.aeuitheme",
        AssetKind::Unknown,
        PakCodec::Raw,
        malformed_theme.as_bytes().to_vec(),
    );
    let tex_guid = AssetGuid::from_raw(0xABCD);
    builder.add_asset_with_guid(
        tex_guid,
        "Content/ui/preload_panel.png",
        AssetKind::Texture,
        PakCodec::Raw,
        vec![7u8; 512],
    );

    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let mut world = World::new();
    let _canvas = world.spawn((UiCanvas::default(),));
    let mut runtime = UiRuntimeState::new();
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);

    assert_eq!(report.themes, 1);
    assert!(runtime.themes.contains_key("legacy_dark"));
    assert!(
        UiAssetMigrator::upgrade_json_str_if_header_present(
            malformed_theme,
            Some(UiAssetKind::Theme),
        )
        .is_err()
    );
    assert_eq!(runtime.assets_meta.total_preloaded_bytes(), 0);
    runtime.push_screen_lifecycle_events(
        &world,
        vec![UiScreenLifecycleEvent::PreloadRequested {
            screen_id: "inventory".to_owned(),
            assets: vec![tex_guid, tex_guid],
        }],
    );
    // Shared duplicate GUID in preload list counts once cleanly (512 bytes).
    assert_eq!(runtime.assets_meta.total_preloaded_bytes(), 512);
    runtime.push_screen_lifecycle_events(
        &world,
        vec![UiScreenLifecycleEvent::UnloadRequested {
            screen_id: "inventory".to_owned(),
            assets: vec![tex_guid],
        }],
    );
    assert_eq!(runtime.assets_meta.total_preloaded_bytes(), 0);
}

#[test]
fn vfs_bundle_loads_flows_and_action_graphs_with_invalid_json_rejection() {
    let flow_asset = ae_ui::flow::UiFlowAsset::new(
        "main_menu",
        vec![ae_ui::flow::UiScreenDescriptor::new(
            "main_menu",
            ae_ui::flow::UiLayerKind::Menu,
        )],
        Vec::new(),
    );
    let flow_json = flow_asset.to_json().expect("flow json");
    let action_asset = ae_ui::flow::UiActionGraphAsset::new("HudActions");
    let action_json = action_asset.to_json().expect("action json");

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/menu.aeuiflow",
        AssetKind::Unknown,
        PakCodec::Raw,
        flow_json.as_bytes().to_vec(),
    );
    builder.add_asset(
        "Content/ui/hud.aeuiaction",
        AssetKind::Unknown,
        PakCodec::Raw,
        action_json.as_bytes().to_vec(),
    );
    builder.add_asset(
        "Content/ui/broken.aeuiflow",
        AssetKind::Unknown,
        PakCodec::Raw,
        b"{invalid json".to_vec(),
    );
    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let mut world = World::new();
    let _canvas = world.spawn((UiCanvas::default(),));
    let mut runtime = UiRuntimeState::new();
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);

    assert_eq!(report.flows, 1);
    assert_eq!(report.action_graphs, 1);
    assert!(runtime.screen_flow.is_some());
}

#[test]
fn vfs_bundle_loads_and_evaluates_aeuibind_and_skips_corrupt_entries() {
    let mut world = World::new();
    let _canvas = world.spawn((UiCanvas::default(),));
    let lbl = world.spawn((
        ae_plugin_api::UiElement::default(),
        ae_plugin_api::UiText::new("Old", 14.0),
    ));

    let bind_asset = ae_ui::reactive::binding::UiBindingAsset {
        header: ae_plugin_api::UiAssetHeader::new(UiAssetKind::Binding),
        bindings: vec![ae_ui::reactive::binding::UiBindingAssetRow {
            view_model: "HudVM".to_owned(),
            source_path: "title".to_owned(),
            mode: "OneWay".to_owned(),
            converters: ae_ui::reactive::binding::UiConverterChain::empty(),
            target_entity_bits: lbl.to_bits().get(),
            widget_type: "UiText".to_owned(),
            property: "text".to_owned(),
            enabled: true,
        }],
    };
    let bind_json = bind_asset.to_pretty_json().expect("bind json");
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/hud.aeuibind",
        AssetKind::Unknown,
        PakCodec::Raw,
        bind_json.into_bytes(),
    );
    builder.add_asset(
        "Content/ui/corrupt.aeuibind",
        AssetKind::Unknown,
        PakCodec::Raw,
        b"{ broken".to_vec(),
    );
    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let mut runtime = UiRuntimeState::new();
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);
    assert_eq!(report.bindings, 1);
    assert!(runtime.bindings.view_model("HudVM").is_some());

    let _ = runtime.bindings.get_or_create_view_model_mut("HudVM").set(
        "title",
        ae_ui::core::reflection::UiPropertyValue::Text("Ready".to_owned()),
    );
    let _ = runtime
        .bindings
        .evaluate(&mut world, &runtime.widget_registry, None);
    assert_eq!(
        world
            .get_cloned::<ae_plugin_api::UiText>(lbl)
            .expect("txt")
            .text,
        "Ready"
    );
}

#[test]
fn step_frame_synchronizes_screen_flow_visibility_and_ignores_dead_roots() {
    let mut world = World::new();
    let hud_root = world.spawn((ae_plugin_api::UiElement::default(),));
    let menu_root = world.spawn((ae_plugin_api::UiElement::default(),));
    let dead_root = world.spawn((ae_plugin_api::UiElement::default(),));
    let _ = world.despawn(dead_root);

    let flow_asset = ae_ui::flow::UiFlowAsset::new(
        "hud",
        vec![
            ae_ui::flow::UiScreenDescriptor::new("hud", ae_ui::flow::UiLayerKind::Game),
            ae_ui::flow::UiScreenDescriptor::new("menu", ae_ui::flow::UiLayerKind::Menu),
        ],
        Vec::new(),
    );
    let mut runtime = UiRuntimeState::new();
    runtime.screen_flow =
        Some(ae_ui::flow::UiScreenFlowController::from_asset(flow_asset).expect("valid flow"));
    runtime.screen_roots.insert("hud".to_owned(), hud_root);
    runtime.screen_roots.insert("menu".to_owned(), menu_root);
    runtime.screen_roots.insert("ghost".to_owned(), dead_root);

    runtime.step_frame(&mut world, 0.016);
    assert!(
        world
            .get_copied::<ae_plugin_api::UiElement>(hud_root)
            .expect("hud")
            .visible
    );
    assert!(
        !world
            .get_copied::<ae_plugin_api::UiElement>(menu_root)
            .expect("menu")
            .visible
    );

    // Push menu onto the stack and confirm menu becomes visible cleanly.
    runtime.reduce_motion = true;
    let _ = runtime
        .screen_flow
        .as_mut()
        .expect("flow")
        .push("menu", None);
    runtime.step_frame(&mut world, 0.016);
    assert!(
        world
            .get_copied::<ae_plugin_api::UiElement>(menu_root)
            .expect("menu")
            .visible
    );
}

#[test]
fn loads_bc7_atlas_font_subset_srt_and_typography_config_from_vfs() {
    let mut world = World::new();
    let mut runtime = UiRuntimeState::new();
    let atlas_json = r#"{"width":4,"height":4,"regions":[{"id":"chip","x":0,"y":0,"width":4,"height":4,"uv_min":[0.0,0.0],"uv_max":[1.0,1.0]}]}"#;
    let fake_bc7 = vec![0xAAu8; 16];
    let fake_font = vec![0x00u8, 0x01, 0x00, 0x00];
    let srt = "1\n00:00:00,000 --> 00:00:02,000\nHello world\n";
    let a11y_json = r#"{"writing_mode":"VerticalRl","inline_widgets":[{"widget_id":"badge","char_index":0,"width":16.0,"height":16.0,"baseline_offset":0.0}]}"#;

    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/static_ui_atlas.uiatlas",
        AssetKind::Unknown,
        PakCodec::Raw,
        atlas_json.as_bytes().to_vec(),
    );
    builder.add_asset(
        STATIC_UI_ATLAS_BC7_VFS_PATH,
        AssetKind::Unknown,
        PakCodec::Raw,
        fake_bc7.clone(),
    );
    builder.add_asset(
        "Content/ui/fonts/ui.subset.ttf",
        AssetKind::Unknown,
        PakCodec::Raw,
        fake_font.clone(),
    );
    builder.add_asset(
        "Content/audio/en-US.srt",
        AssetKind::Unknown,
        PakCodec::Raw,
        srt.as_bytes().to_vec(),
    );
    builder.add_asset(
        "Config/accessibility.json",
        AssetKind::Unknown,
        PakCodec::Raw,
        a11y_json.as_bytes().to_vec(),
    );
    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);

    assert_eq!(report.atlas_format, StaticUiAtlasFormat::Bc7);
    assert_eq!(report.atlas_bytes.as_deref(), Some(fake_bc7.as_slice()));
    assert_eq!(report.subset_fonts.len(), 1);
    assert_eq!(report.subset_fonts[0].2, fake_font);
    assert_eq!(report.subtitle_tracks.len(), 1);
    let cfg = runtime
        .assets_meta
        .accessibility_config
        .as_ref()
        .expect("a11y cfg");
    assert_eq!(cfg.writing_mode, ae_ui::core::UiWritingMode::VerticalRl);
    assert_eq!(cfg.inline_widgets.len(), 1);

    let mut audio = ae_audio::AudioManager::new();
    assert_eq!(
        ae_app::load_vfs_subtitles_into_audio(&report, &mut audio),
        1
    );
}

#[test]
fn loads_aeuism_state_machine_and_tracks_preload_budget_from_vfs() {
    let mut world = World::new();
    let mut runtime = UiRuntimeState::new();
    let sm_json = r#"{
        "header": { "asset_kind": "StateMachine", "format_version": 2 },
        "nodes": [
            { "state": "Normal", "snapshot": { "translation": [0.0, 0.0], "scale": [1.0, 1.0], "rotation_deg": 0.0, "alpha": 1.0, "color": [1.0, 1.0, 1.0, 1.0] } },
            { "state": "Hover", "snapshot": { "translation": [0.0, -2.0], "scale": [1.05, 1.05], "rotation_deg": 0.0, "alpha": 1.0, "color": [1.0, 1.0, 1.0, 1.0] } }
        ],
        "transitions": [
            { "from": "Normal", "to": "Hover", "duration_sec": 0.1, "easing": "CubicOut" }
        ]
    }"#;
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Content/ui/button.aeuism",
        AssetKind::Unknown,
        PakCodec::Raw,
        sm_json.as_bytes().to_vec(),
    );
    let vfs = PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
    let report = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);
    assert_eq!(report.state_machines, 1);
    assert!(runtime.motion_fx.state_machines.contains_key("button"));
}

#[test]
fn vfs_bundle_skips_reading_non_ui_binary_assets() {
    use std::sync::{Arc, Mutex};

    struct RecordingVfs {
        entries: Vec<String>,
        reads: Arc<Mutex<Vec<String>>>,
    }
    impl ae_world::VfsProvider for RecordingVfs {
        fn read_bytes(&self, virtual_path: &str) -> ae_world::WorldResult<Vec<u8>> {
            self.reads
                .lock()
                .expect("reads lock")
                .push(virtual_path.to_owned());
            Err(ae_world::WorldIoError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                virtual_path,
            )))
        }
        fn exists(&self, virtual_path: &str) -> bool {
            self.entries.iter().any(|e| e == virtual_path)
        }
        fn read_aligned_bytes(
            &self,
            virtual_path: &str,
        ) -> ae_world::WorldResult<ae_world::AlignedBuffer> {
            self.read_bytes(virtual_path)
                .map(|b| ae_world::AlignedBuffer::from_slice(&b))
        }
        fn list_entries(&self) -> Vec<String> {
            self.entries.clone()
        }
    }

    let reads = Arc::new(Mutex::new(Vec::new()));
    let vfs = RecordingVfs {
        entries: vec![
            "Content/Sprites/idlemonster.png".to_owned(),
            "Content/Audio/Music/part2_winter.mp3".to_owned(),
            "Worlds/Part1/cells/0_0_0.aechunk".to_owned(),
            "Content/ui/panel.png".to_owned(),
            "Content/ui/theme.aeuitheme".to_owned(),
        ],
        reads: Arc::clone(&reads),
    };
    let mut world = World::new();
    let mut runtime = UiRuntimeState::new();
    let _ = load_runtime_ui_vfs_bundle(&vfs, &mut world, &mut runtime);

    let recorded = reads.lock().expect("reads lock");
    assert!(
        !recorded.iter().any(|p| p.contains("idlemonster")
            || p.contains("part2_winter")
            || p.contains(".aechunk")),
        "non-UI binary assets must not be read during Play-mode UI bundle load: {recorded:?}"
    );
    assert!(recorded.iter().any(|p| p == "Content/ui/panel.png"));
    assert!(recorded.iter().any(|p| p == "Content/ui/theme.aeuitheme"));
}
