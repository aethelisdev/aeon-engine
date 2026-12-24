// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for external UI asset importers (Design JSON, PSD, SVG, Vector Keyframes,
//! binary `"AEVS"` state machines), translation exchange (`CSV`/`PO`/`XLIFF`), and cross-asset
//! UI dependency usage scanning.

use crate::session::EditorSession;
use ae_assets::{
    LocaleExchangeFormat, UiTreeAsset, export_locale_csv, export_locale_po, export_locale_xliff,
    import_locale_csv, import_locale_po, import_locale_xliff, import_psd_file, import_svg_file,
    import_vector_design_file, import_vector_keyframes_json, import_vector_state_machine_bytes,
    save_ui_tree, scan_ui_asset_usage_graph,
};
use ae_ecs::{Entity, World};
use ae_editor_ui::ui::{PanelId, UiAssetImportKind};
use ae_plugin_api::{
    EntityGuid, Name, Parent, UiAnchor, UiElement, UiImage, UiLayerBlendMeta, UiMask,
};
use ae_uidesign::UiUsageScanSummary;
use irisui::prelude::Color;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const STATUS_OK: Color = Color::rgb(70.0 / 255.0, 190.0 / 255.0, 120.0 / 255.0);
const STATUS_ERR: Color = Color::rgb(235.0 / 255.0, 90.0 / 255.0, 90.0 / 255.0);

const UI_SCAN_EXTENSIONS: &[&str] = &[
    "aeuitree",
    "aeuitemplate",
    "aeuistyle",
    "aeuitheme",
    "aeuiloc",
    "aeuianim",
    "aeuiaction",
    "aeuiflow",
];

fn pick_import_path(kind: UiAssetImportKind) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(kind.filter_label(), kind.extensions())
            .pick_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = kind;
        None
    }
}

fn locale_format_ext(format: LocaleExchangeFormat) -> &'static str {
    match format {
        LocaleExchangeFormat::Csv => "csv",
        LocaleExchangeFormat::Po => "po",
        LocaleExchangeFormat::Xliff => "xliff",
    }
}

fn locale_format_label(format: LocaleExchangeFormat) -> &'static str {
    match format {
        LocaleExchangeFormat::Csv => "CSV Translation Table (*.csv)",
        LocaleExchangeFormat::Po => "Gettext PO (*.po)",
        LocaleExchangeFormat::Xliff => "XLIFF 1.2 (*.xliff)",
    }
}

fn pick_locale_save_path(format: LocaleExchangeFormat) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        let ext = locale_format_ext(format);
        rfd::FileDialog::new()
            .add_filter(locale_format_label(format), &[ext])
            .set_file_name(format!("locale.{ext}"))
            .save_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = format;
        None
    }
}

fn pick_locale_load_path(format: LocaleExchangeFormat) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(locale_format_label(format), &[locale_format_ext(format)])
            .pick_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = format;
        None
    }
}

fn sanitize_file_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "imported_ui".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Spawns every node in `tree` into `world` preserving hierarchy, `EntityGuid`, `UiSlot`, and
/// reflected widget properties. Returns all newly spawned entities in deterministic order.
pub(crate) fn spawn_ui_tree_into_world(world: &mut World, tree: &UiTreeAsset) -> Vec<Entity> {
    let registry = ae_app::simulation_host::ui::app_ui_widget_registry();
    let mut guid_to_entity: BTreeMap<EntityGuid, Entity> = BTreeMap::new();
    let mut spawned = Vec::with_capacity(tree.nodes.len());

    for node in &tree.nodes {
        let unique_name = ae_scene::resolve_unique_entity_name(world, &node.name);
        let ent = world.spawn((
            UiElement::default(),
            EntityGuid(node.guid.0),
            Name(unique_name),
        ));
        if let Some(slot) = &node.slot {
            let _ = world.insert_one(ent, slot.clone());
        }
        for (comp_name, props) in &node.components {
            let _ = registry.ensure_component(world, ent, comp_name);
            for (prop_name, prop_val) in props {
                let _ = registry.set_prop(world, ent, comp_name, prop_name, prop_val.clone());
            }
        }
        guid_to_entity.insert(node.guid, ent);
        spawned.push(ent);
    }

    for node in &tree.nodes {
        if let (Some(&child), Some(parent_guid)) =
            (guid_to_entity.get(&node.guid), node.parent_guid)
            && let Some(&parent) = guid_to_entity.get(&parent_guid)
        {
            let _ = world.insert_one(child, Parent(parent));
        }
    }
    spawned
}

struct MaterializedPsdReport {
    saved_layers: usize,
    saved_masks: usize,
    layer_paths: BTreeMap<EntityGuid, PathBuf>,
    mask_paths: BTreeMap<EntityGuid, PathBuf>,
}

fn materialize_psd_bitmaps(
    psd: &ae_assets::ImportedPsdTree,
    source_path: &Path,
) -> Result<MaterializedPsdReport, String> {
    let parent_dir = source_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_file_stem)
        .unwrap_or_else(|| "imported_psd".to_owned());
    let mut name_by_guid: BTreeMap<EntityGuid, String> = BTreeMap::new();
    for node in &psd.tree.nodes {
        name_by_guid.insert(node.guid, sanitize_file_stem(&node.name));
    }
    let mut report = MaterializedPsdReport {
        saved_layers: 0,
        saved_masks: 0,
        layer_paths: BTreeMap::new(),
        mask_paths: BTreeMap::new(),
    };
    for (idx, (guid, pixels)) in psd.layer_pixels.iter().enumerate() {
        let Some(img) =
            image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba.clone())
        else {
            continue;
        };
        let layer_tag = name_by_guid
            .get(guid)
            .map(String::as_str)
            .unwrap_or("layer");
        let file = parent_dir.join(format!("{stem}_{idx}_{layer_tag}.png"));
        img.save(&file).map_err(|e| e.to_string())?;
        report.layer_paths.insert(*guid, file);
        report.saved_layers += 1;
    }
    for (idx, (guid, mask)) in psd.mask_bitmaps.iter().enumerate() {
        let Some(img) = image::GrayImage::from_raw(mask.width, mask.height, mask.alpha.clone())
        else {
            continue;
        };
        let layer_tag = name_by_guid
            .get(guid)
            .map(String::as_str)
            .unwrap_or("layer");
        let file = parent_dir.join(format!("{stem}_{idx}_{layer_tag}_mask.png"));
        img.save(&file).map_err(|e| e.to_string())?;
        report.mask_paths.insert(*guid, file);
        report.saved_masks += 1;
    }
    Ok(report)
}

fn link_psd_textures_onto_spawned_world(
    engine: &mut EditorSession,
    spawned: &[Entity],
    psd: &ae_assets::ImportedPsdTree,
    mat: &MaterializedPsdReport,
) {
    for &ent in spawned {
        let Ok(guid) = engine.core.world.get_copied::<EntityGuid>(ent) else {
            continue;
        };
        if let Some(meta) = psd.layer_meta.get(&guid) {
            let _ = engine.core.world.insert_one(
                ent,
                UiLayerBlendMeta {
                    blend_mode: meta.blend_mode,
                    clipping: meta.clipping,
                },
            );
        }
        if let Some(layer_path) = mat.layer_paths.get(&guid) {
            let norm = layer_path.to_string_lossy().replace('\\', "/");
            let sprite_id = ae_world::asset_guid_from_virtual_path(&norm).as_u128() as u64;
            if let Some(pixels) = psd.layer_pixels.get(&guid) {
                engine
                    .runtime_ui_pass
                    .renderer_mut()
                    .register_rgba8_texture(
                        &engine.render.render_state.device,
                        &engine.render.render_state.queue,
                        sprite_id,
                        pixels.width,
                        pixels.height,
                        &pixels.rgba,
                    );
            }
            if engine
                .core
                .world
                .mutate::<UiImage, _>(ent, |img| img.sprite_id = Some(sprite_id))
                .is_err()
            {
                let _ = engine.core.world.insert_one(
                    ent,
                    UiImage {
                        sprite_id: Some(sprite_id),
                        ..UiImage::default()
                    },
                );
            }
        }
        if let Some(mask_path) = mat.mask_paths.get(&guid) {
            let norm = mask_path.to_string_lossy().replace('\\', "/");
            let mask_id = ae_world::asset_guid_from_virtual_path(&norm).as_u128() as u64;
            if let Some(mask_bmp) = psd.mask_bitmaps.get(&guid) {
                let mut mask_rgba = Vec::with_capacity(mask_bmp.alpha.len() * 4);
                for &alpha in &mask_bmp.alpha {
                    mask_rgba.extend_from_slice(&[255, 255, 255, alpha]);
                }
                engine
                    .runtime_ui_pass
                    .renderer_mut()
                    .register_rgba8_texture(
                        &engine.render.render_state.device,
                        &engine.render.render_state.queue,
                        mask_id,
                        mask_bmp.width,
                        mask_bmp.height,
                        &mask_rgba,
                    );
            }
            let mask_shape = ae_plugin_api::UiMaskShape::AlphaTexture {
                texture_id: mask_id,
                threshold: Some(0.5),
                inverted: psd.mask_bitmaps.get(&guid).is_some_and(|m| m.inverted),
                feather_px: 0.0,
            };
            if engine
                .core
                .world
                .mutate::<UiMask, _>(ent, |mask| {
                    mask.shape = mask_shape;
                })
                .is_err()
            {
                let _ = engine.core.world.insert_one(
                    ent,
                    UiMask {
                        shape: mask_shape,
                        ..UiMask::default()
                    },
                );
            }
        }
    }
}

fn save_design_bundle_sidecars(
    source_path: &Path,
    bundle: &ae_assets::ImportedUiDesignBundle,
) -> Result<usize, String> {
    let parent_dir = source_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_file_stem)
        .unwrap_or_else(|| "imported_design".to_owned());
    let mut written = 0usize;
    let theme_json = serde_json::to_string_pretty(&bundle.theme).map_err(|e| e.to_string())?;
    std::fs::write(parent_dir.join(format!("{stem}.aeuitheme")), theme_json)
        .map_err(|e| e.to_string())?;
    written += 1;
    let style_json = serde_json::to_string_pretty(&bundle.stylesheet).map_err(|e| e.to_string())?;
    std::fs::write(parent_dir.join(format!("{stem}.aeuistyle")), style_json)
        .map_err(|e| e.to_string())?;
    written += 1;
    for tpl in &bundle.templates {
        let tpl_tag = sanitize_file_stem(&tpl.name);
        let tpl_json = serde_json::to_string_pretty(tpl).map_err(|e| e.to_string())?;
        std::fs::write(
            parent_dir.join(format!("{stem}_{tpl_tag}.aeuitemplate")),
            tpl_json,
        )
        .map_err(|e| e.to_string())?;
        written += 1;
    }
    Ok(written)
}

fn spawn_and_save_ui_tree(
    engine: &mut EditorSession,
    tree: &UiTreeAsset,
    source_path: &Path,
    suffix: Option<&str>,
) -> Result<(Vec<Entity>, PathBuf), String> {
    let parent_dir = source_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_file_stem)
        .unwrap_or_else(|| "imported_ui".to_owned());
    let file_name = match suffix {
        Some(tag) => format!("{stem}_{}.aeuitree", sanitize_file_stem(tag)),
        None => format!("{stem}.aeuitree"),
    };
    let out_path = parent_dir.join(file_name);
    save_ui_tree(&out_path, tree)?;
    let spawned = spawn_ui_tree_into_world(&mut engine.core.world, tree);
    for &ent in &spawned {
        ae_editor::actions::record_spawn(&engine.core.world, &mut engine.editor, ent);
    }
    Ok((spawned, out_path))
}

/// Imports an external UI asset from `path` directly into the active editor world or designer.
pub(crate) fn import_ui_asset_from_path(
    engine: &mut EditorSession,
    kind: UiAssetImportKind,
    path: &Path,
) -> Result<String, String> {
    match kind {
        UiAssetImportKind::DesignJson => {
            let bundle = import_vector_design_file(path)?;
            let sidecars = save_design_bundle_sidecars(path, &bundle)?;
            engine.ui.ui_designer_state.theme_loc_editor.theme = bundle.theme;
            engine.ui.ui_designer_state.theme_loc_editor.stylesheet = bundle.stylesheet;
            let tpl_count = bundle.templates.len();
            for tpl in bundle.templates {
                engine
                    .ui
                    .ui_designer_state
                    .template_catalog
                    .add_template(tpl);
            }
            let mut spawned_total = 0usize;
            for tree in &bundle.trees {
                let suffix = (bundle.trees.len() > 1).then_some(tree.name.as_str());
                let (spawned, _out) = spawn_and_save_ui_tree(engine, tree, path, suffix)?;
                spawned_total += spawned.len();
            }
            Ok(format!(
                "Imported UI design '{}' ({} tree(s), {} node(s), {} template(s), {} sidecar(s))",
                engine.ui.ui_designer_state.theme_loc_editor.theme.theme_id,
                bundle.trees.len(),
                spawned_total,
                tpl_count,
                sidecars
            ))
        }
        UiAssetImportKind::Psd => {
            let psd = import_psd_file(path)?;
            let (spawned, out_path) = spawn_and_save_ui_tree(engine, &psd.tree, path, None)?;
            let mat = materialize_psd_bitmaps(&psd, path)?;
            link_psd_textures_onto_spawned_world(engine, &spawned, &psd, &mat);
            Ok(format!(
                "Imported PSD '{}' -> {} ({} node(s), {} layer PNG(s), {} mask PNG(s), {} warning(s))",
                path.display(),
                out_path.display(),
                spawned.len(),
                mat.saved_layers,
                mat.saved_masks,
                psd.warnings.len()
            ))
        }
        UiAssetImportKind::Svg => {
            let svg = import_svg_file(path)?;
            let label = ae_scene::resolve_asset_display_name(path, "SvgVector");
            let name = ae_scene::resolve_unique_entity_name(&engine.core.world, &label);
            let ent = engine.core.world.spawn((
                Name(name.clone()),
                UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [svg.width, svg.height]),
                svg.canvas,
            ));
            ae_editor::actions::record_spawn(&engine.core.world, &mut engine.editor, ent);
            Ok(format!(
                "Imported SVG '{name}' ({:.0}x{:.0})",
                svg.width, svg.height
            ))
        }
        UiAssetImportKind::VectorAnimJson => {
            let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            let clip = import_vector_keyframes_json(&raw)?;
            let track_count = clip.tracks.len();
            engine.ui.ui_designer_state.anim_editor.clip = clip;
            engine.ui.ui_designer_state.anim_editor.show_panel = true;
            Ok(format!(
                "Imported vector animation ({track_count} track(s))"
            ))
        }
        UiAssetImportKind::VectorStateMachine => {
            let stem = ae_scene::resolve_asset_display_name(path, "StateMachine");
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (machine, clip) = import_vector_state_machine_bytes(&stem, &bytes)?;
            engine.ui.ui_designer_state.compiled_state_machine = Some(machine);
            engine.ui.ui_designer_state.anim_editor.clip = clip;
            Ok(format!("Imported AEVS state machine '{stem}'"))
        }
    }
}

/// Opens a file dialog and imports the chosen external UI asset.
pub(crate) fn handle_import_dialog(
    engine: &mut EditorSession,
    kind: UiAssetImportKind,
) -> (bool, bool) {
    let Some(path) = pick_import_path(kind) else {
        return (false, false);
    };
    handle_import_path(engine, kind, &path)
}

/// Dispatches an explicit external UI asset import and updates status notifications.
pub(crate) fn handle_import_path(
    engine: &mut EditorSession,
    kind: UiAssetImportKind,
    path: &Path,
) -> (bool, bool) {
    match import_ui_asset_from_path(engine, kind, path) {
        Ok(msg) => {
            engine.ui.set_status_message(msg, STATUS_OK);
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            engine.ui.tag_panel_redraw(PanelId::Hierarchy);
            (true, true)
        }
        Err(err) => {
            engine
                .ui
                .set_status_message(format!("UI import error: {err}"), STATUS_ERR);
            (false, false)
        }
    }
}

/// Exports the active `.aeuiloc` asset to CSV, PO, or XLIFF 1.2.
pub(crate) fn export_locale_exchange(
    state: &ae_uidesign::UiDesignerState,
    format: LocaleExchangeFormat,
    path: &Path,
) -> Result<(), String> {
    let loc = &state.theme_loc_editor.locale;
    let body = match format {
        LocaleExchangeFormat::Csv => export_locale_csv(loc),
        LocaleExchangeFormat::Po => export_locale_po(loc),
        LocaleExchangeFormat::Xliff => export_locale_xliff(loc, None),
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, body).map_err(|e| e.to_string())
}

/// Imports a CSV, PO, or XLIFF 1.2 translation table into the active `.aeuiloc` editor state.
pub(crate) fn import_locale_exchange(
    state: &mut ae_uidesign::UiDesignerState,
    format: LocaleExchangeFormat,
    path: &Path,
) -> Result<usize, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let locale_code = state.theme_loc_editor.locale.locale.clone();
    let imported = match format {
        LocaleExchangeFormat::Csv => import_locale_csv(&locale_code, &raw)?,
        LocaleExchangeFormat::Po => import_locale_po(&locale_code, &raw)?,
        LocaleExchangeFormat::Xliff => import_locale_xliff(&locale_code, &raw)?,
    };
    let count = imported.entries.len();
    state.theme_loc_editor.locale = imported;
    state.theme_loc_editor.dirty_revision = state.theme_loc_editor.dirty_revision.saturating_add(1);
    Ok(count)
}

pub(crate) fn handle_locale_export_dialog(
    engine: &mut EditorSession,
    format: LocaleExchangeFormat,
) -> (bool, bool) {
    let Some(path) = pick_locale_save_path(format) else {
        return (false, false);
    };
    match export_locale_exchange(&engine.ui.ui_designer_state, format, &path) {
        Ok(()) => engine
            .ui
            .set_status_message(format!("Exported {}", path.display()), STATUS_OK),
        Err(err) => engine
            .ui
            .set_status_message(format!("Locale export error: {err}"), STATUS_ERR),
    }
    (false, false)
}

pub(crate) fn handle_locale_import_dialog(
    engine: &mut EditorSession,
    format: LocaleExchangeFormat,
) -> (bool, bool) {
    let Some(path) = pick_locale_load_path(format) else {
        return (false, false);
    };
    match import_locale_exchange(&mut engine.ui.ui_designer_state, format, &path) {
        Ok(count) => {
            engine
                .ui
                .set_status_message(format!("Imported {count} locale key(s)."), STATUS_OK);
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (false, true)
        }
        Err(err) => {
            engine
                .ui
                .set_status_message(format!("Locale import error: {err}"), STATUS_ERR);
            (false, false)
        }
    }
}

fn collect_ui_text_docs(dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ui_text_docs(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                UI_SCAN_EXTENSIONS
                    .iter()
                    .any(|u| ext.eq_ignore_ascii_case(u))
            })
            && let Ok(content) = std::fs::read_to_string(&path)
        {
            out.push((path.to_string_lossy().into_owned(), content));
        }
    }
}

/// Scans UI assets under `root` and returns a detailed [`UiUsageScanSummary`].
pub(crate) fn scan_ui_asset_summary_under(root: &Path) -> UiUsageScanSummary {
    let mut docs = Vec::new();
    collect_ui_text_docs(root, &mut docs);
    let borrowed: Vec<(&str, &str)> = docs
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    let graph = scan_ui_asset_usage_graph(&borrowed);
    let mut edges: Vec<(String, String)> = graph
        .references
        .iter()
        .flat_map(|(src, targets)| targets.iter().map(move |dst| (src.clone(), dst.clone())))
        .collect();
    edges.sort();
    let mut orphans: Vec<String> = graph
        .references
        .keys()
        .filter(|name| graph.dependents.get(*name).is_none_or(Vec::is_empty))
        .cloned()
        .collect();
    orphans.sort();
    UiUsageScanSummary {
        doc_count: docs.len(),
        edge_count: edges.len(),
        orphan_count: orphans.len(),
        edges,
        orphans,
    }
}

pub(crate) fn handle_scan_ui_asset_usage(engine: &mut EditorSession) -> (bool, bool) {
    let root = engine.ui.asset_browser.current_folder.clone();
    let summary = scan_ui_asset_summary_under(&root);
    let msg = format!(
        "UI Ref Scan: {} doc(s), {} ref(s), {} orphan(s)",
        summary.doc_count, summary.edge_count, summary.orphan_count
    );
    engine.ui.ui_designer_state.usage_scan_summary = Some(summary);
    engine.ui.set_status_message(msg, STATUS_OK);
    engine.ui.tag_panel_redraw(PanelId::UiDesigner);
    (false, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_uidesign::UiDesignerState;

    #[test]
    fn test_locale_exchange_csv_po_xliff_round_trip() {
        let dir = std::env::temp_dir().join("aeon_uidesign_loc_exchange_test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut src = UiDesignerState::default();
        src.theme_loc_editor.set_locale_entry("menu.play", "Play");
        src.theme_loc_editor.set_locale_entry("menu.quit", "Quit");

        for fmt in [
            LocaleExchangeFormat::Csv,
            LocaleExchangeFormat::Po,
            LocaleExchangeFormat::Xliff,
        ] {
            let path = dir.join(format!("strings.{}", locale_format_ext(fmt)));
            assert!(export_locale_exchange(&src, fmt, &path).is_ok());
            let mut dst = UiDesignerState::default();
            let count = import_locale_exchange(&mut dst, fmt, &path).expect("import ok");
            assert_eq!(count, 2);
            assert_eq!(
                dst.theme_loc_editor.resolve_locale_pattern("menu.play", ""),
                "Play"
            );
        }

        // Negative case: missing file fails gracefully without clearing existing entries.
        let mut keep = src.clone();
        assert!(
            import_locale_exchange(
                &mut keep,
                LocaleExchangeFormat::Csv,
                &dir.join("missing.csv")
            )
            .is_err()
        );
        assert_eq!(keep.theme_loc_editor.locale.entries.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_scan_ui_asset_summary_under_detects_docs_and_orphans() {
        let dir = std::env::temp_dir().join("aeon_uidesign_usage_scan_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("main.aeuitree"), "{\"ref\":\"btn.aeuitemplate\"}")
            .expect("write tree");
        std::fs::write(dir.join("btn.aeuitemplate"), "{}").expect("write tpl");

        let summary = scan_ui_asset_summary_under(&dir);
        assert_eq!(summary.doc_count, 2);
        assert!(summary.orphan_count <= 2);
        assert_eq!(summary.edges.len(), summary.edge_count);
        assert_eq!(summary.orphans.len(), summary.orphan_count);

        // Negative case: nonexistent folder yields empty summary safely.
        let empty = scan_ui_asset_summary_under(&dir.join("does_not_exist"));
        assert_eq!(empty.doc_count, 0);
        assert!(empty.edges.is_empty());
        assert!(empty.orphans.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_spawn_ui_tree_into_world_preserves_hierarchy_and_props() {
        use ae_plugin_api::{
            AssetGuid, UiLayoutGroup, UiLayoutType, UiMaskShape, UiPadding, UiText,
        };
        use ae_ui::core::reflection::UiPropertyValue;
        use ae_ui::reactive::template::UiTemplateNodeSnapshot;

        let root_guid = EntityGuid(0x101);
        let child_guid = EntityGuid(0x102);
        let mut root_node = UiTemplateNodeSnapshot::new(root_guid, None, "RootPanel");
        root_node.set_component_prop(
            "UiElement",
            "size_delta",
            UiPropertyValue::Vec2([400.0, 240.0]),
        );
        root_node.set_component_prop(
            "UiElement",
            "anchored_position",
            UiPropertyValue::Vec2([16.0, 24.0]),
        );
        root_node.set_component_prop(
            "UiLayoutGroup",
            "layout_type",
            UiPropertyValue::Enum {
                index: 0,
                name: "Horizontal".to_owned(),
            },
        );
        root_node.set_component_prop("UiPadding", "left", UiPropertyValue::Float(10.0));
        root_node.set_component_prop(
            "UiMask",
            "shape",
            UiPropertyValue::Enum {
                index: 1,
                name: "RoundedRect".to_owned(),
            },
        );
        let mut child_node = UiTemplateNodeSnapshot::new(child_guid, Some(root_guid), "Title");
        child_node.set_component_prop(
            "UiText",
            "text",
            UiPropertyValue::Text("Imported".to_owned()),
        );
        let tree = UiTreeAsset::new(
            AssetGuid(0x909),
            "hud",
            root_guid,
            vec![root_node, child_node],
        );

        let mut world = World::new();
        let spawned = spawn_ui_tree_into_world(&mut world, &tree);
        assert_eq!(spawned.len(), 2);
        let root_ent = spawned[0];
        let child_ent = spawned[1];
        let root_el = world.get_copied::<UiElement>(root_ent).expect("UiElement");
        assert_eq!(root_el.size_delta, [400.0, 240.0]);
        assert_eq!(root_el.anchored_position, [16.0, 24.0]);
        assert_eq!(
            world
                .get_copied::<UiLayoutGroup>(root_ent)
                .expect("UiLayoutGroup")
                .layout_type,
            UiLayoutType::Horizontal
        );
        assert!(
            (world
                .get_copied::<UiPadding>(root_ent)
                .expect("UiPadding")
                .left
                - 10.0)
                .abs()
                < 1e-5
        );
        assert_eq!(
            world.get_copied::<UiMask>(root_ent).expect("UiMask").shape,
            UiMaskShape::RoundedRect
        );
        assert_eq!(
            world.get_copied::<Parent>(child_ent).expect("Parent").0,
            root_ent
        );
        assert_eq!(
            world.get_cloned::<UiText>(child_ent).expect("UiText").text,
            "Imported"
        );
    }
}
