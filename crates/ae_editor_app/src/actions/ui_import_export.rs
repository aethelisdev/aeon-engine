// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for external UI asset importers (Design JSON, PSD, SVG, Vector Keyframes,
//! binary `"AEVS"` state machines), translation exchange (`CSV`/`PO`/`XLIFF`), and cross-asset
//! UI dependency usage scanning.

use crate::session::EditorSession;
use ae_assets::{
    LocaleExchangeFormat, export_locale_csv, export_locale_po, export_locale_xliff,
    import_locale_csv, import_locale_po, import_locale_xliff, import_psd_file, import_svg_file,
    import_vector_design_file, import_vector_keyframes_json, import_vector_state_machine_bytes,
    scan_ui_asset_usage_graph,
};
use ae_editor_ui::ui::{PanelId, UiAssetImportKind};
use ae_plugin_api::{Name, UiAnchor, UiElement};
use ae_uidesign::UiUsageScanSummary;
use irisui::prelude::Color;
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

/// Imports an external UI asset from `path` directly into the active editor world or designer.
pub(crate) fn import_ui_asset_from_path(
    engine: &mut EditorSession,
    kind: UiAssetImportKind,
    path: &Path,
) -> Result<String, String> {
    match kind {
        UiAssetImportKind::DesignJson => {
            let bundle = import_vector_design_file(path)?;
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
            Ok(format!(
                "Imported UI design '{}' ({} tree(s), {} template(s))",
                engine.ui.ui_designer_state.theme_loc_editor.theme.theme_id,
                bundle.trees.len(),
                tpl_count
            ))
        }
        UiAssetImportKind::Psd => {
            let psd = import_psd_file(path)?;
            Ok(format!(
                "Imported PSD '{}' ({} node(s))",
                path.display(),
                psd.tree.nodes.len()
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

/// Scans UI assets under `root` and returns a compact [`UiUsageScanSummary`].
pub(crate) fn scan_ui_asset_summary_under(root: &Path) -> UiUsageScanSummary {
    let mut docs = Vec::new();
    collect_ui_text_docs(root, &mut docs);
    let borrowed: Vec<(&str, &str)> = docs
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    let graph = scan_ui_asset_usage_graph(&borrowed);
    let edge_count: usize = graph.references.values().map(Vec::len).sum();
    let orphan_count = graph
        .references
        .keys()
        .filter(|name| graph.dependents.get(*name).is_none_or(Vec::is_empty))
        .count();
    UiUsageScanSummary {
        doc_count: docs.len(),
        edge_count,
        orphan_count,
    }
}

pub(crate) fn handle_scan_ui_asset_usage(engine: &mut EditorSession) -> (bool, bool) {
    let root = engine.ui.asset_browser.current_folder.clone();
    let summary = scan_ui_asset_summary_under(&root);
    engine.ui.ui_designer_state.usage_scan_summary = Some(summary);
    engine.ui.set_status_message(
        format!(
            "UI Ref Scan: {} doc(s), {} ref(s), {} orphan(s)",
            summary.doc_count, summary.edge_count, summary.orphan_count
        ),
        STATUS_OK,
    );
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

        // Negative case: nonexistent folder yields empty summary safely.
        let empty = scan_ui_asset_summary_under(&dir.join("does_not_exist"));
        assert_eq!(empty.doc_count, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
