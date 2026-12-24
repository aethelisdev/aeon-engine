// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive VFS boot loader reading cooked/authored `.aeuitheme`, `.aeuistyle`, `.aeuiloc`,
//! `.aeuitemplate`, `.aeuianim`, `static_ui_atlas.uiatlas`, `baked_font_subset.json`,
//! `Config/locale_overrides.json`, and `Config/wasm_widgets.json` into [`UiRuntimeState`].

use crate::simulation_host::ui::{
    UiRuntimeState, apply_locale_asset_overrides_to_world, apply_stale_world_template_instances,
};
use crate::ui_hit_masks::{
    load_locale_asset_overrides_from_vfs, load_runtime_wasm_widgets_from_vfs,
    load_static_ui_atlas_manifest_from_vfs,
};
use ae_ecs::World;
use ae_plugin_api::UiAssetKind;
use ae_ui::core::bake::{FontSubsetSpec, UiAtlasManifest};
use ae_ui::core::layout_solver::resolve_primary_canvas_direction;
use ae_ui::reactive::{
    UiAnimClipAsset, UiAssetMigrator, UiLocaleAsset, UiStyleSheetAsset, UiTemplateAsset,
    UiThemeAsset,
};
use ae_world::{VfsProvider, asset_guid_from_virtual_path};
use std::collections::BTreeMap;
use std::time::Instant;

/// Default VFS path storing baked `.aeuiloc` Unicode subset metadata.
pub const BAKED_FONT_SUBSET_VFS_PATH: &str = "Content/ui/baked_font_subset.json";

/// Default VFS path storing the cooked static UI atlas image referenced by `static_ui_atlas.uiatlas`.
pub const STATIC_UI_ATLAS_PNG_VFS_PATH: &str = "Content/ui/static_ui_atlas.png";

/// Default VFS path storing optional runtime accessibility profile overrides.
pub const ACCESSIBILITY_CONFIG_VFS_PATH: &str = "Config/accessibility.json";

/// Optional JSON-serialized Ruby/furigana annotation entry inside [`RuntimeUiAccessibilityConfig`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeRubyAnnotationConfig {
    /// Primary base substring matched against rendered text runs.
    pub base_text: String,
    /// Secondary annotation label rendered above `base_text`.
    pub ruby_text: String,
    /// Relative scale of the annotation (`0.25..=1.0`).
    #[serde(default = "default_ruby_scale")]
    pub ruby_scale: f32,
    /// Vertical gap in logical pixels separating base text and annotation.
    #[serde(default = "default_ruby_gap")]
    pub gap_px: f32,
}

const fn default_ruby_scale() -> f32 {
    0.5
}

const fn default_ruby_gap() -> f32 {
    2.0
}

/// Optional JSON-serialized accessibility and typography overrides loaded from `Config/accessibility.json`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RuntimeUiAccessibilityConfig {
    /// Global readability and color-blindness settings.
    #[serde(default)]
    pub settings: ae_ui::core::UiAccessibilitySettings,
    /// Dyslexia-friendly spacing and optional font slot override.
    #[serde(default)]
    pub dyslexia_profile: ae_ui::core::UiDyslexiaFontProfile,
    /// Enables step-based Switch-Access focus scanning across interactive nodes.
    #[serde(default)]
    pub switch_access_enabled: bool,
    /// Optional 4-byte OpenType feature tags enabled on UI shaping (e.g. `["liga", "tnum", "smcp"]`).
    #[serde(default)]
    pub opentype_features: Vec<String>,
    /// Optional default variable-font weight axis (`100..=900`).
    #[serde(default)]
    pub default_font_weight: Option<u16>,
    /// Optional Ruby/furigana annotations paired onto matching base text runs.
    #[serde(default)]
    pub ruby_annotations: Vec<RuntimeRubyAnnotationConfig>,
    /// Optional polyline vertices driving `Text-on-Path` placement.
    #[serde(default)]
    pub text_path_points: Option<Vec<[f32; 2]>>,
    /// Starting arc-length offset along [`Self::text_path_points`].
    #[serde(default)]
    pub text_path_start_distance: f32,
}

/// Runtime metadata stored on [`UiRuntimeState`] for baked assets, screen preloads, and phase timings.
#[derive(Debug, Clone, Default)]
pub struct RuntimeUiAssetMeta {
    /// Loaded static UI sprite atlas manifest, if present in VFS.
    pub static_atlas: Option<UiAtlasManifest>,
    /// Loaded offline baked font subset specification, if present in VFS.
    pub baked_font_subset: Option<FontSubsetSpec>,
    /// Screen routes and asset GUIDs preloaded via `UiScreenLifecycleEvent::PreloadRequested`.
    pub preloaded_screens: BTreeMap<String, Vec<ae_plugin_api::AssetGuid>>,
    /// Optional runtime accessibility profile parsed from `Config/accessibility.json`.
    pub accessibility_config: Option<RuntimeUiAccessibilityConfig>,
    /// Last measured stylesheet cascade execution duration in microseconds.
    pub last_style_cascade_us: f64,
    /// Last measured reactive binding evaluation duration in microseconds.
    pub last_binding_eval_us: f64,
    /// Fingerprint of the most recent interaction `(hovered, pressed, focused)` tuple.
    pub last_interaction_cascade_bits: [u64; 3],
    /// Byte sizes of VFS UI assets indexed by [`ae_plugin_api::AssetGuid`] for preload VRAM budgets.
    pub vfs_asset_byte_sizes: BTreeMap<ae_plugin_api::AssetGuid, u64>,
    /// Last emitted `UiVirtualListSubtree::bound_item_indices` per list for `VirtualListBindItem`.
    pub virtual_list_slot_bindings: BTreeMap<ae_ecs::Entity, Vec<Option<usize>>>,
}

impl RuntimeUiAssetMeta {
    /// Returns total summed byte size across all currently preloaded screen asset GUIDs.
    #[must_use]
    pub fn total_preloaded_bytes(&self) -> u64 {
        let mut seen = std::collections::BTreeSet::new();
        let mut total = 0u64;
        for guids in self.preloaded_screens.values() {
            for guid in guids {
                if seen.insert(*guid) {
                    total = total
                        .saturating_add(self.vfs_asset_byte_sizes.get(guid).copied().unwrap_or(0));
                }
            }
        }
        total
    }
}

/// Summary emitted by [`load_runtime_ui_vfs_bundle`].
#[derive(Debug, Clone, Default)]
pub struct UiVfsLoadReport {
    pub themes: usize,
    pub stylesheets: usize,
    pub locales: usize,
    pub templates: usize,
    pub anim_clips: usize,
    pub flows: usize,
    pub action_graphs: usize,
    pub bindings: usize,
    pub locale_overrides: usize,
    pub font_subset_glyphs: usize,
    pub wasm_widgets_loaded: usize,
    pub wasm_widgets_failed: usize,
    pub atlas_manifest: Option<UiAtlasManifest>,
    pub atlas_sprite_id: u64,
    /// Encoded bytes of `Content/ui/static_ui_atlas.png` for GPU upload when `atlas_manifest` is present.
    pub atlas_png_bytes: Option<Vec<u8>>,
    /// Derived `(region.id, sprite_id)` pairs linking `UiImage::sprite_id` into packed atlas UVs.
    pub atlas_region_sprite_ids: Vec<(String, u64)>,
}

fn read_utf8(vfs: &dyn VfsProvider, path: &str) -> Option<String> {
    let raw = vfs.read_bytes(path).ok()?;
    String::from_utf8(raw).ok()
}

fn read_migrated_utf8(
    vfs: &dyn VfsProvider,
    path: &str,
    expected_kind: Option<UiAssetKind>,
) -> Option<String> {
    let text = read_utf8(vfs, path)?;
    UiAssetMigrator::upgrade_json_str_if_header_present(&text, expected_kind).ok()
}

/// Loads all declarative UI assets, manifests, overrides, and WASM widgets from `vfs` into
/// `runtime` and `world`, applying cascade styles, localization strings, and asset overrides.
pub fn load_runtime_ui_vfs_bundle(
    vfs: &dyn VfsProvider,
    world: &mut World,
    runtime: &mut UiRuntimeState,
) -> UiVfsLoadReport {
    let mut report = UiVfsLoadReport::default();
    let mut entries = vfs.list_entries();
    entries.sort();

    for entry in entries {
        if let Ok(raw) = vfs.read_bytes(&entry) {
            let guid = vfs
                .entry_guid(&entry)
                .unwrap_or_else(|| asset_guid_from_virtual_path(&entry));
            runtime
                .assets_meta
                .vfs_asset_byte_sizes
                .insert(guid, raw.len() as u64);
        }
        if entry.ends_with(".aeuitheme")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Theme))
            && let Ok(theme) = UiThemeAsset::from_json_str(&text)
        {
            runtime.themes.insert(theme.theme_id.clone(), theme);
            report.themes += 1;
        } else if entry.ends_with(".aeuistyle")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Style))
            && let Ok(sheet) = UiStyleSheetAsset::from_json_str(&text)
            && runtime.style_engine.upsert_stylesheet(sheet).is_ok()
        {
            report.stylesheets += 1;
        } else if entry.ends_with(".aeuiloc")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Localization))
            && let Ok(table) = UiLocaleAsset::from_json_str(&text)
            && runtime.localization.upsert_table(table).is_ok()
        {
            report.locales += 1;
        } else if entry.ends_with(".aeuitemplate")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Template))
            && let Ok(tpl) = UiTemplateAsset::from_json_str(&text)
        {
            runtime.register_template(tpl);
            report.templates += 1;
        } else if entry.ends_with(".aeuianim")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Animation))
            && let Ok(clip) = UiAnimClipAsset::from_json_str(&text)
        {
            runtime.anim_clips.insert(clip.name.clone(), clip);
            report.anim_clips += 1;
        } else if entry.ends_with(".aeuiflow")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Flow))
            && let Ok(flow) = ae_ui::flow::UiFlowAsset::from_json(&text)
            && let Ok(ctrl) = ae_ui::flow::UiScreenFlowController::from_asset(flow)
        {
            runtime.screen_flow = Some(ctrl);
            report.flows += 1;
        } else if entry.ends_with(".aeuiaction")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::ActionGraph))
            && let Ok(graph) = ae_ui::flow::UiActionGraphAsset::from_json(&text)
            && runtime.action_executor.add_graph(graph).is_ok()
        {
            report.action_graphs += 1;
        } else if entry.ends_with(".aeuibind")
            && let Some(text) = read_migrated_utf8(vfs, &entry, Some(UiAssetKind::Binding))
            && let Ok(asset) = ae_ui::reactive::binding::UiBindingAsset::from_json_str(&text)
            && let Ok(count) = asset.apply_to_engine(&mut runtime.bindings)
        {
            report.bindings += count;
        }
    }

    if let Some(raw_subset) = read_utf8(vfs, BAKED_FONT_SUBSET_VFS_PATH)
        && let Ok(subset) = serde_json::from_str::<FontSubsetSpec>(&raw_subset)
    {
        report.font_subset_glyphs = subset.glyph_count();
        runtime.assets_meta.baked_font_subset = Some(subset);
    }

    if let Some(atlas) = load_static_ui_atlas_manifest_from_vfs(vfs) {
        let atlas_guid = vfs
            .entry_guid(STATIC_UI_ATLAS_PNG_VFS_PATH)
            .unwrap_or_else(|| asset_guid_from_virtual_path(STATIC_UI_ATLAS_PNG_VFS_PATH));
        report.atlas_sprite_id = atlas_guid.as_u128() as u64;
        report.atlas_png_bytes = vfs.read_bytes(STATIC_UI_ATLAS_PNG_VFS_PATH).ok();
        report.atlas_region_sprite_ids = atlas
            .regions
            .iter()
            .map(|r| {
                let g = vfs
                    .entry_guid(&r.id)
                    .unwrap_or_else(|| asset_guid_from_virtual_path(&r.id));
                (r.id.clone(), g.as_u128() as u64)
            })
            .collect();
        runtime.assets_meta.static_atlas = Some(atlas.clone());
        report.atlas_manifest = Some(atlas);
    }
    if let Some(raw_a11y) = read_utf8(vfs, ACCESSIBILITY_CONFIG_VFS_PATH)
        && let Ok(cfg) = serde_json::from_str::<RuntimeUiAccessibilityConfig>(&raw_a11y)
    {
        runtime.assets_meta.accessibility_config = Some(cfg);
    }

    report.locale_overrides =
        load_locale_asset_overrides_from_vfs(vfs, runtime.localization.asset_overrides_mut());

    if report.templates > 0 {
        let _ = apply_stale_world_template_instances(
            world,
            &runtime.templates,
            &runtime.template_node_maps,
            Some(&mut runtime.template_link_digests),
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
        );
    }
    if report.themes > 0 || report.stylesheets > 0 {
        let dir = resolve_primary_canvas_direction(world);
        let t0 = Instant::now();
        let _ = runtime.style_engine.apply_cascade_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
            dir,
        );
        runtime.assets_meta.last_style_cascade_us = t0.elapsed().as_secs_f64() * 1_000_000.0;
    }
    if report.locales > 0 {
        let _ = runtime.localization.apply_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
        );
    }
    if report.locale_overrides > 0 {
        let _ = apply_locale_asset_overrides_to_world(world, runtime);
    }
    if report.bindings > 0 {
        let _ = runtime.bindings.evaluate(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
        );
    }

    let (wasm_loaded, wasm_failed) = load_runtime_wasm_widgets_from_vfs(vfs, world, runtime);
    report.wasm_widgets_loaded = wasm_loaded;
    report.wasm_widgets_failed = wasm_failed;
    report
}

/// Registers cooked static UI atlas metadata, sprite GUID aliases, and (when `rendering` and
/// PNG bytes are available) uploads `static_ui_atlas.png` onto `pass`.
pub fn register_vfs_atlas_on_pass(
    report: &UiVfsLoadReport,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
    #[cfg(feature = "rendering")] gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
) {
    if let Some(atlas) = &report.atlas_manifest {
        let renderer = pass.renderer_mut();
        let count = renderer.register_atlas_manifest(report.atlas_sprite_id, atlas);
        for (region_id, sprite_id) in &report.atlas_region_sprite_ids {
            if let Some((_, region)) = atlas
                .regions
                .iter()
                .find(|r| &r.id == region_id)
                .map(|r| (region_id, r))
            {
                renderer.register_atlas_sprite_alias(
                    *sprite_id,
                    report.atlas_sprite_id,
                    region.clone(),
                );
            }
        }
        #[cfg(feature = "rendering")]
        if let (Some((device, queue)), Some(png_bytes)) = (gpu, report.atlas_png_bytes.as_deref()) {
            match ae_renderer::ae_texture::parse_texture_bytes(
                png_bytes,
                STATIC_UI_ATLAS_PNG_VFS_PATH,
                ae_renderer::ae_texture::ColorSpace::Srgb,
            ) {
                Ok(cpu) => {
                    let _ = renderer.register_rgba8_texture(
                        device,
                        queue,
                        report.atlas_sprite_id,
                        cpu.width,
                        cpu.height,
                        &cpu.bytes,
                    );
                }
                Err(err) => {
                    log::warn!("Failed to decode {STATIC_UI_ATLAS_PNG_VFS_PATH}: {err}");
                }
            }
        }
        log::info!(
            "Registered {count} static UI atlas region(s) ({}x{}) on runtime UI pass",
            atlas.width,
            atlas.height
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{AssetGuid, EntityGuid, Name, UiCanvas, UiElement, UiText};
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

        let subset_json =
            r#"{"glyph_count":2,"unicode_ranges":"U+0041-0042","codepoints":[65,66]}"#;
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
            crate::ui_hit_masks::STATIC_UI_ATLAS_MANIFEST_PATH,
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

        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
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

        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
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
        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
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
        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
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
}
