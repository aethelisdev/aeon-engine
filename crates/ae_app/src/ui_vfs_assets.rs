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

/// Default VFS path storing the cooked static UI atlas PNG image referenced by `static_ui_atlas.uiatlas`.
pub const STATIC_UI_ATLAS_PNG_VFS_PATH: &str = "Content/ui/static_ui_atlas.png";

/// Default VFS path storing the cooked static UI atlas BC7 block image (Desktop bake output).
pub const STATIC_UI_ATLAS_BC7_VFS_PATH: &str = "Content/ui/static_ui_atlas.bc7";

/// Default VFS path storing the cooked static UI atlas ASTC 4x4 image (Android bake output).
pub const STATIC_UI_ATLAS_ASTC_VFS_PATH: &str = "Content/ui/static_ui_atlas.astc";

/// Encoding format of the cooked static UI atlas resolved from VFS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StaticUiAtlasFormat {
    /// Standard RGBA/RGB PNG payload.
    #[default]
    Png,
    /// Raw BC7 compressed 4x4 blocks (Desktop offline bake).
    Bc7,
    /// Raw ASTC 4x4 compressed blocks (Android offline bake).
    Astc,
}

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
    /// Text writing mode (`HorizontalLtr`, `HorizontalRtl`, `VerticalRl`).
    #[serde(default)]
    pub writing_mode: ae_ui::core::UiWritingMode,
    /// Optional inline widget reservation spans embedded inside text runs.
    #[serde(default)]
    pub inline_widgets: Vec<ae_ui::core::InlineWidgetSpan>,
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
    /// Records preloaded asset GUIDs for `screen_id` and warns if the summed VRAM bytes exceed
    /// `tier`'s `screen_preload_vram_budget_bytes`.
    pub fn record_screen_preload_with_budget(
        &mut self,
        tier: ae_ui::core::UiQualityTier,
        screen_id: String,
        assets: Vec<ae_plugin_api::AssetGuid>,
    ) {
        let profile = ae_ui::core::UiQualityProfile::default_for(tier);
        let existing = self.total_preloaded_bytes();
        let incoming: u64 = assets
            .iter()
            .map(|g| self.vfs_asset_byte_sizes.get(g).copied().unwrap_or(0))
            .sum();
        if !profile.fits_preload_budget(existing, incoming) {
            log::warn!(
                "UI screen '{screen_id}' preload ({incoming}B + {existing}B) exceeds {tier:?} VRAM budget ({}B)",
                profile.screen_preload_vram_budget_bytes
            );
        }
        self.preloaded_screens.insert(screen_id, assets);
    }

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
    pub state_machines: usize,
    pub flows: usize,
    pub action_graphs: usize,
    pub bindings: usize,
    pub locale_overrides: usize,
    pub font_subset_glyphs: usize,
    /// Subsetted font binaries loaded from `Content/ui/fonts/*.subset.{ttf,otf}`.
    pub subset_fonts: Vec<(u64, String, Vec<u8>)>,
    pub wasm_widgets_loaded: usize,
    pub wasm_widgets_failed: usize,
    pub atlas_manifest: Option<UiAtlasManifest>,
    pub atlas_sprite_id: u64,
    /// Resolved format of [`Self::atlas_bytes`].
    pub atlas_format: StaticUiAtlasFormat,
    /// Encoded bytes of the cooked static UI atlas (`.bc7`, `.astc`, or `.png`).
    pub atlas_bytes: Option<Vec<u8>>,
    /// Derived `(region.id, sprite_id)` pairs linking `UiImage::sprite_id` into packed atlas UVs.
    pub atlas_region_sprite_ids: Vec<(String, u64)>,
    /// Subtitle `.srt` tracks discovered in VFS `(virtual_path, utf8_srt)`.
    pub subtitle_tracks: Vec<(String, String)>,
}

fn read_utf8(vfs: &dyn VfsProvider, path: &str) -> Option<String> {
    let raw = vfs.read_bytes(path).ok()?;
    String::from_utf8(raw).ok()
}

fn migrate_utf8_bytes(
    raw: &[u8],
    path: &str,
    expected_kind: Option<UiAssetKind>,
) -> Option<String> {
    let text = std::str::from_utf8(raw).ok()?;
    match UiAssetMigrator::upgrade_json_str_if_header_present(text, expected_kind) {
        Ok(upgraded) => Some(upgraded),
        Err(err) => {
            log::warn!("Skipping UI asset '{path}': migration/header validation failed: {err}");
            None
        }
    }
}

fn is_runtime_ui_bundle_entry(entry: &str) -> bool {
    let lower = entry.to_ascii_lowercase();
    lower.starts_with("content/ui/")
        || lower.ends_with(".aeuitheme")
        || lower.ends_with(".aeuistyle")
        || lower.ends_with(".aeuiloc")
        || lower.ends_with(".aeuitemplate")
        || lower.ends_with(".aeuianim")
        || lower.ends_with(".aeuism")
        || lower.ends_with(".aeuiflow")
        || lower.ends_with(".aeuiaction")
        || lower.ends_with(".aeuibind")
        || lower.ends_with(".srt")
        || is_subset_font_vfs_path(entry)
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
        if !is_runtime_ui_bundle_entry(&entry) {
            continue;
        }
        let Ok(raw) = vfs.read_bytes(&entry) else {
            continue;
        };
        let guid = vfs
            .entry_guid(&entry)
            .unwrap_or_else(|| asset_guid_from_virtual_path(&entry));
        runtime
            .assets_meta
            .vfs_asset_byte_sizes
            .insert(guid, raw.len() as u64);

        if entry.ends_with(".aeuitheme")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Theme))
            && let Ok(theme) = UiThemeAsset::from_json_str(&text)
        {
            runtime.themes.insert(theme.theme_id.clone(), theme);
            report.themes += 1;
        } else if entry.ends_with(".aeuistyle")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Style))
            && let Ok(sheet) = UiStyleSheetAsset::from_json_str(&text)
            && runtime.style_engine.upsert_stylesheet(sheet).is_ok()
        {
            report.stylesheets += 1;
        } else if entry.ends_with(".aeuiloc")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Localization))
            && let Ok(table) = UiLocaleAsset::from_json_str(&text)
            && runtime.localization.upsert_table(table).is_ok()
        {
            report.locales += 1;
        } else if entry.ends_with(".aeuitemplate")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Template))
            && let Ok(tpl) = UiTemplateAsset::from_json_str(&text)
        {
            runtime.register_template(tpl);
            report.templates += 1;
        } else if entry.ends_with(".aeuianim")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Animation))
            && let Ok(clip) = UiAnimClipAsset::from_json_str(&text)
        {
            runtime.anim_clips.insert(clip.name.clone(), clip);
            report.anim_clips += 1;
        } else if entry.ends_with(".aeuism")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::StateMachine))
            && let Ok(sm) = ae_ui::reactive::UiStateMachine::from_json_str(&text)
        {
            let key = std::path::Path::new(&entry)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("state_machine")
                .to_owned();
            runtime.motion_fx.state_machines.insert(key, sm);
            report.state_machines += 1;
        } else if entry.ends_with(".aeuiflow")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Flow))
            && let Ok(flow) = ae_ui::flow::UiFlowAsset::from_json(&text)
            && let Ok(ctrl) = ae_ui::flow::UiScreenFlowController::from_asset(flow)
        {
            runtime.screen_flow = Some(ctrl);
            report.flows += 1;
        } else if entry.ends_with(".aeuiaction")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::ActionGraph))
            && let Ok(graph) = ae_ui::flow::UiActionGraphAsset::from_json(&text)
            && runtime.action_executor.add_graph(graph).is_ok()
        {
            report.action_graphs += 1;
        } else if entry.ends_with(".aeuibind")
            && let Some(text) = migrate_utf8_bytes(&raw, &entry, Some(UiAssetKind::Binding))
            && let Ok(asset) = ae_ui::reactive::binding::UiBindingAsset::from_json_str(&text)
            && let Ok(count) = asset.apply_to_engine(&mut runtime.bindings)
        {
            report.bindings += count;
        } else if entry.to_ascii_lowercase().ends_with(".srt")
            && let Ok(text) = std::str::from_utf8(&raw)
        {
            report.subtitle_tracks.push((entry, text.to_owned()));
        } else if is_subset_font_vfs_path(&entry) {
            report
                .subset_fonts
                .push((guid.as_u128() as u64, entry, raw));
        }
    }

    if let Some(raw_subset) = read_utf8(vfs, BAKED_FONT_SUBSET_VFS_PATH)
        && let Ok(subset) = serde_json::from_str::<FontSubsetSpec>(&raw_subset)
    {
        report.font_subset_glyphs = subset.glyph_count();
        runtime.assets_meta.baked_font_subset = Some(subset);
    }

    if let Some(atlas) = load_static_ui_atlas_manifest_from_vfs(vfs) {
        let resolved_atlas = [
            (STATIC_UI_ATLAS_BC7_VFS_PATH, StaticUiAtlasFormat::Bc7),
            (STATIC_UI_ATLAS_ASTC_VFS_PATH, StaticUiAtlasFormat::Astc),
            (STATIC_UI_ATLAS_PNG_VFS_PATH, StaticUiAtlasFormat::Png),
        ]
        .into_iter()
        .find_map(|(path, format)| vfs.read_bytes(path).ok().map(|bytes| (path, format, bytes)));
        let atlas_path = resolved_atlas
            .as_ref()
            .map_or(STATIC_UI_ATLAS_PNG_VFS_PATH, |(p, _, _)| *p);
        let atlas_guid = vfs
            .entry_guid(atlas_path)
            .unwrap_or_else(|| asset_guid_from_virtual_path(atlas_path));
        report.atlas_sprite_id = atlas_guid.as_u128() as u64;
        if let Some((_, format, bytes)) = resolved_atlas {
            report.atlas_format = format;
            report.atlas_bytes = Some(bytes);
        }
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

fn is_subset_font_vfs_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("content/ui/fonts/")
        && (lower.ends_with(".subset.ttf") || lower.ends_with(".subset.otf"))
}

/// Registers cooked static UI atlas metadata, sprite GUID aliases, baked font subsets, and
/// (when `rendering` and atlas bytes are available) uploads `.bc7`/`.png` pixels onto `pass`.
pub fn register_vfs_atlas_on_pass(
    report: &UiVfsLoadReport,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
    #[cfg(feature = "rendering")] gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
) {
    for (font_id, path, bytes) in &report.subset_fonts {
        let _ = pass
            .renderer_mut()
            .load_font_bytes_with_id(*font_id, bytes.clone());
        log::info!(
            "Loaded baked UI font subset '{path}' ({} bytes)",
            bytes.len()
        );
    }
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
        if let (Some((device, queue)), Some(atlas_bytes)) = (gpu, report.atlas_bytes.as_deref()) {
            match report.atlas_format {
                StaticUiAtlasFormat::Bc7 => {
                    match ae_renderer::ae_texture::bc7::decode_bc7_rgba8(
                        atlas.width,
                        atlas.height,
                        atlas_bytes,
                    ) {
                        Ok(rgba) => {
                            let _ = renderer.register_rgba8_texture(
                                device,
                                queue,
                                report.atlas_sprite_id,
                                atlas.width,
                                atlas.height,
                                &rgba,
                            );
                        }
                        Err(err) => {
                            log::warn!("Failed to decode {STATIC_UI_ATLAS_BC7_VFS_PATH}: {err}");
                        }
                    }
                }
                StaticUiAtlasFormat::Png => {
                    match ae_renderer::ae_texture::parse_texture_bytes(
                        atlas_bytes,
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
                StaticUiAtlasFormat::Astc => {
                    log::warn!(
                        "Baked ASTC atlas {STATIC_UI_ATLAS_ASTC_VFS_PATH} requires native ASTC upload; CPU fallback decoder is not available"
                    );
                }
            }
        }
        log::info!(
            "Registered {count} static UI atlas region(s) ({}x{}, {:?}) on runtime UI pass",
            atlas.width,
            atlas.height,
            report.atlas_format
        );
    }
}

/// Parses `.srt` subtitle tracks discovered in `report` and loads them into `audio.subtitles`.
#[cfg(feature = "audio")]
pub fn load_vfs_subtitles_into_audio(
    report: &UiVfsLoadReport,
    audio: &mut ae_audio::AudioManager,
) -> usize {
    let mut loaded = 0usize;
    for (path, srt) in &report.subtitle_tracks {
        let lang = std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("en");
        match ae_audio::SubtitleTrack::from_srt(lang, srt) {
            Ok(track) if !track.cues.is_empty() => {
                audio.subtitles.load_track(track);
                loaded += 1;
            }
            Ok(_) => {}
            Err(err) => {
                log::warn!("Failed to parse subtitle track '{path}': {err}");
            }
        }
    }
    loaded
}
