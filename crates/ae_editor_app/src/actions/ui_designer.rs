// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for [`UiDesignerHostAction`] disk persistence, state-machine compilation,
//! `.aeuianim` live preview playback, and undoable theme/locale ECS application.

use crate::session::EditorSession;
use ae_editor_ui::ui::{EngineUiAction, PanelId, UiDesignerAssetKind, UiDesignerHostAction};
use ae_plugin_api::{UiElement, UiPanel, UiRenderTransform, UiText};
use irisui::prelude::Color;
use std::path::{Path, PathBuf};

const STATUS_OK: Color = Color::rgb(70.0 / 255.0, 190.0 / 255.0, 120.0 / 255.0);
const STATUS_ERR: Color = Color::rgb(235.0 / 255.0, 90.0 / 255.0, 90.0 / 255.0);

fn pick_save_path(kind: UiDesignerAssetKind) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(kind.filter_label(), &[kind.extension()])
            .set_file_name(format!("asset.{}", kind.extension()))
            .save_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = kind;
        None
    }
}

fn pick_load_path(kind: UiDesignerAssetKind) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(kind.filter_label(), &[kind.extension()])
            .pick_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = kind;
        None
    }
}

fn report_result(engine: &mut EditorSession, ok_msg: String, res: Result<(), String>) -> bool {
    match res {
        Ok(()) => {
            engine.ui.set_status_message(ok_msg, STATUS_OK);
            true
        }
        Err(err) => {
            engine
                .ui
                .set_status_message(format!("UI Designer error: {err}"), STATUS_ERR);
            false
        }
    }
}

fn pick_diff_file_path() -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(
                "Aeon UI Text Assets",
                &[
                    "aeuitree",
                    "aeuitemplate",
                    "aeuistyle",
                    "aeuitheme",
                    "aeuiloc",
                    "aeuianim",
                    "aeuiaction",
                    "aeuiflow",
                ],
            )
            .pick_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        None
    }
}

fn read_git_head_content(path: &Path) -> String {
    let Ok(output) = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
    else {
        return String::new();
    };
    if !output.status.success() {
        return String::new();
    }
    let root = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let Ok(rel) = abs.strip_prefix(&root) else {
        return String::new();
    };
    let spec = format!("HEAD:{}", rel.to_string_lossy().replace('\\', "/"));
    std::process::Command::new("git")
        .args(["show", &spec])
        .current_dir(&root)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

pub(crate) fn compute_and_store_file_diff(
    state: &mut ae_uidesign::UiDesignerState,
    path: &Path,
) -> Result<(), String> {
    let after = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let before = read_git_head_content(path);
    state.asset_diff_preview = ae_uidesign::compute_text_diff_summary(&before, &after);
    state.show_diff_pane = true;
    Ok(())
}

pub(crate) fn save_designer_asset(
    state: &mut ae_uidesign::UiDesignerState,
    kind: UiDesignerAssetKind,
    path: &Path,
) -> Result<(), String> {
    let prev = std::fs::read_to_string(path).ok();
    let res = match kind {
        UiDesignerAssetKind::Anim => state.anim_editor.save_to_path(path),
        UiDesignerAssetKind::StateMachine => state.state_machine_editor.save_to_path(path),
        UiDesignerAssetKind::ActionGraph => state.action_graph_editor.save_to_path(path),
        UiDesignerAssetKind::Theme => state.theme_loc_editor.save_theme_to_path(path),
        UiDesignerAssetKind::Style => state.theme_loc_editor.save_style_to_path(path),
        UiDesignerAssetKind::Locale => state.theme_loc_editor.save_locale_to_path(path),
        UiDesignerAssetKind::Binding => state.binding_editor.save_to_path(path),
        UiDesignerAssetKind::Template => state.template_catalog.save_selected_to_path(path),
        UiDesignerAssetKind::Flow => state.flow_prototype.save_to_path(path),
    };
    if res.is_ok()
        && let Some(before) = prev
        && let Ok(after) = std::fs::read_to_string(path)
    {
        state.asset_diff_preview = ae_uidesign::compute_text_diff_summary(&before, &after);
    }
    res
}

pub(crate) fn expected_asset_kind(kind: UiDesignerAssetKind) -> Option<ae_plugin_api::UiAssetKind> {
    match kind {
        UiDesignerAssetKind::Template => Some(ae_plugin_api::UiAssetKind::Template),
        UiDesignerAssetKind::Flow => Some(ae_plugin_api::UiAssetKind::Flow),
        UiDesignerAssetKind::Anim => Some(ae_plugin_api::UiAssetKind::Animation),
        UiDesignerAssetKind::ActionGraph => Some(ae_plugin_api::UiAssetKind::ActionGraph),
        UiDesignerAssetKind::Theme => Some(ae_plugin_api::UiAssetKind::Theme),
        UiDesignerAssetKind::Style => Some(ae_plugin_api::UiAssetKind::Style),
        UiDesignerAssetKind::Locale => Some(ae_plugin_api::UiAssetKind::Localization),
        UiDesignerAssetKind::StateMachine => Some(ae_plugin_api::UiAssetKind::StateMachine),
        UiDesignerAssetKind::Binding => None,
    }
}

fn load_designer_asset(
    state: &mut ae_uidesign::UiDesignerState,
    kind: UiDesignerAssetKind,
    path: &Path,
) -> Result<(), String> {
    let _upgraded = ae_scene::UiAssetMigrator::validate_and_upgrade_file_if_header_present(
        path,
        expected_asset_kind(kind),
    )
    .map_err(|e| e.to_string())?;
    match kind {
        UiDesignerAssetKind::Anim => state.anim_editor.load_from_path(path),
        UiDesignerAssetKind::StateMachine => state.state_machine_editor.load_from_path(path),
        UiDesignerAssetKind::ActionGraph => state.action_graph_editor.load_from_path(path),
        UiDesignerAssetKind::Theme => state.theme_loc_editor.reload_theme_from_path(path),
        UiDesignerAssetKind::Style => state.theme_loc_editor.reload_style_from_path(path),
        UiDesignerAssetKind::Locale => state.theme_loc_editor.reload_locale_from_path(path),
        UiDesignerAssetKind::Binding => state.binding_editor.load_from_path(path),
        UiDesignerAssetKind::Template => state.template_catalog.load_from_path(path),
        UiDesignerAssetKind::Flow => state.flow_prototype.load_from_path(path),
    }
}

fn capture_token_snapshots(
    world: &ae_ecs::World,
) -> Vec<(ae_ecs::Entity, Option<UiPanel>, Option<UiText>)> {
    world
        .query::<(ae_ecs::Entity, &UiElement)>()
        .iter()
        .filter(|(_, elem)| elem.visible)
        .map(|(ent, _)| {
            (
                ent,
                world.get_copied::<UiPanel>(ent).ok(),
                world.get_cloned::<UiText>(ent).ok(),
            )
        })
        .collect()
}

fn push_diff_entry<T: PartialEq>(
    out: &mut Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)>,
    ent: ae_ecs::Entity,
    type_name: &'static str,
    before: Option<T>,
    after: Option<T>,
    encode: fn(ae_ecs::Entity, &'static str, &T, &T) -> EngineUiAction,
) {
    if let (Some(old), Some(new)) = (before, after)
        && old != new
        && let EngineUiAction::CommitComponentModify(e, name, old_bytes, new_bytes) =
            encode(ent, type_name, &old, &new)
    {
        out.push((e, name, old_bytes, new_bytes));
    }
}

pub(crate) fn apply_tokens_to_world_with_undo(engine: &mut EditorSession) -> usize {
    let before = capture_token_snapshots(&engine.core.world);
    let updated = engine
        .ui
        .ui_designer_state
        .theme_loc_editor
        .apply_preview_to_world(&mut engine.core.world);
    if updated == 0 {
        return 0;
    }
    let mut diffs = Vec::new();
    for (ent, old_panel, old_text) in before {
        push_diff_entry(
            &mut diffs,
            ent,
            "UiPanel",
            old_panel,
            engine.core.world.get_copied::<UiPanel>(ent).ok(),
            EngineUiAction::commit_component_modify::<UiPanel>,
        );
        push_diff_entry(
            &mut diffs,
            ent,
            "UiText",
            old_text,
            engine.core.world.get_cloned::<UiText>(ent).ok(),
            EngineUiAction::commit_component_modify::<UiText>,
        );
    }
    if !diffs.is_empty() {
        ae_editor::actions::record_component_modify_batch(&mut engine.editor, diffs);
    }
    updated
}

struct AnimEntitySnapshot {
    entity: ae_ecs::Entity,
    element: Option<UiElement>,
    transform: Option<UiRenderTransform>,
    panel: Option<UiPanel>,
    text: Option<UiText>,
}

fn capture_anim_snapshots(world: &ae_ecs::World) -> Vec<AnimEntitySnapshot> {
    world
        .query::<(ae_ecs::Entity, &ae_plugin_api::EntityGuid)>()
        .iter()
        .map(|(entity, _)| AnimEntitySnapshot {
            entity,
            element: world.get_copied::<UiElement>(entity).ok(),
            transform: world.get_copied::<UiRenderTransform>(entity).ok(),
            panel: world.get_copied::<UiPanel>(entity).ok(),
            text: world.get_cloned::<UiText>(entity).ok(),
        })
        .collect()
}

pub(crate) fn apply_anim_preview_with_undo(engine: &mut EditorSession) -> usize {
    let before = capture_anim_snapshots(&engine.core.world);
    let updated = engine
        .ui
        .ui_designer_state
        .anim_editor
        .apply_preview_to_world_with_registry(
            &mut engine.core.world,
            &engine.sim.ui_runtime.widget_registry,
        );
    if updated == 0 {
        return 0;
    }
    let mut diffs = Vec::new();
    for snap in before {
        push_diff_entry(
            &mut diffs,
            snap.entity,
            "UiElement",
            snap.element,
            engine.core.world.get_copied::<UiElement>(snap.entity).ok(),
            EngineUiAction::commit_component_modify::<UiElement>,
        );
        push_diff_entry(
            &mut diffs,
            snap.entity,
            "UiRenderTransform",
            snap.transform,
            engine
                .core
                .world
                .get_copied::<UiRenderTransform>(snap.entity)
                .ok(),
            EngineUiAction::commit_component_modify::<UiRenderTransform>,
        );
        push_diff_entry(
            &mut diffs,
            snap.entity,
            "UiPanel",
            snap.panel,
            engine.core.world.get_copied::<UiPanel>(snap.entity).ok(),
            EngineUiAction::commit_component_modify::<UiPanel>,
        );
        push_diff_entry(
            &mut diffs,
            snap.entity,
            "UiText",
            snap.text,
            engine.core.world.get_cloned::<UiText>(snap.entity).ok(),
            EngineUiAction::commit_component_modify::<UiText>,
        );
    }
    if !diffs.is_empty() {
        ae_editor::actions::record_component_modify_batch(&mut engine.editor, diffs);
    }
    updated
}

fn apply_state_machine_snapshot_to_preview(
    world: &mut ae_ecs::World,
    selected: Option<ae_ecs::Entity>,
    snap: ae_ui::reactive::animation::UiStateSnapshot,
) {
    let target = selected
        .filter(|&e| world.contains(e) && world.inspect::<UiElement, ()>(e, |_| ()).is_ok())
        .or_else(|| {
            world
                .query::<(ae_ecs::Entity, &UiElement)>()
                .iter()
                .filter(|(_, el)| el.visible)
                .map(|(e, _)| e)
                .min_by_key(|e| e.to_bits().get())
        });
    let Some(ent) = target else {
        return;
    };
    let _ = world.mutate::<UiElement, _>(ent, |el| {
        el.alpha = snap.alpha.clamp(0.0, 1.0);
    });
    if world.inspect::<UiRenderTransform, ()>(ent, |_| ()).is_ok() {
        let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| {
            rt.translation = snap.translation;
            rt.scale = snap.scale;
            rt.rotation_deg = snap.rotation_deg;
        });
    }
    if world.inspect::<UiPanel, ()>(ent, |_| ()).is_ok() {
        let _ = world.mutate::<UiPanel, _>(ent, |p| {
            p.background_color = snap.color;
        });
    }
}

/// Steps active `.aeuianim` and compiled [`UiStateMachine`] preview playback and applies sampled
/// values onto matching ECS entities whenever `anim_editor.playing` is enabled.
pub(crate) fn step_ui_anim_preview(engine: &mut EditorSession, dt_sec: f32) {
    if !engine.ui.ui_designer_state.anim_editor.playing {
        return;
    }
    engine.ui.ui_designer_state.anim_editor.step_preview(dt_sec);
    if let Some(sm) = engine.ui.ui_designer_state.compiled_state_machine.as_mut() {
        let snap = sm.step(dt_sec, false);
        let selected = engine.editor.primary_selected();
        apply_state_machine_snapshot_to_preview(&mut engine.core.world, selected, snap);
    }
    engine
        .ui
        .ui_designer_state
        .anim_editor
        .apply_preview_to_world_with_registry(
            &mut engine.core.world,
            &engine.sim.ui_runtime.widget_registry,
        );
    engine.ui.tag_panel_redraw(PanelId::UiDesigner);
}

/// Dispatches a [`UiDesignerHostAction`] onto [`EditorSession`], returning
/// `(mark_dirty, trigger_panel_refresh)`.
pub(crate) fn handle_ui_designer_action(
    engine: &mut EditorSession,
    action: UiDesignerHostAction,
) -> (bool, bool) {
    match action {
        UiDesignerHostAction::OpenSaveDialog(kind) => {
            if let Some(path) = pick_save_path(kind) {
                let res = save_designer_asset(&mut engine.ui.ui_designer_state, kind, &path);
                report_result(engine, format!("Saved {}", path.display()), res);
            }
            (false, false)
        }
        UiDesignerHostAction::OpenLoadDialog(kind) => {
            if let Some(path) = pick_load_path(kind) {
                let res = load_designer_asset(&mut engine.ui.ui_designer_state, kind, &path);
                let ok = report_result(engine, format!("Loaded {}", path.display()), res);
                engine.ui.tag_panel_redraw(PanelId::UiDesigner);
                return (false, ok);
            }
            (false, false)
        }
        UiDesignerHostAction::SaveToPath { kind, path } => {
            let res = save_designer_asset(&mut engine.ui.ui_designer_state, kind, &path);
            report_result(engine, format!("Saved {}", path.display()), res);
            (false, false)
        }
        UiDesignerHostAction::LoadFromPath { kind, path } => {
            let res = load_designer_asset(&mut engine.ui.ui_designer_state, kind, &path);
            let ok = report_result(engine, format!("Loaded {}", path.display()), res);
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (false, ok)
        }
        UiDesignerHostAction::ApplyAnimPreview => {
            let count = apply_anim_preview_with_undo(engine);
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (count > 0, count > 0)
        }
        UiDesignerHostAction::CompileStateMachine => {
            match engine.ui.ui_designer_state.state_machine_editor.compile() {
                Ok(machine) => {
                    engine.ui.ui_designer_state.compiled_state_machine = Some(machine);
                    engine
                        .ui
                        .set_status_message("State Machine compiled.".to_string(), STATUS_OK);
                }
                Err(err) => {
                    engine
                        .ui
                        .set_status_message(format!("State Machine error: {err}"), STATUS_ERR);
                }
            }
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (false, false)
        }
        UiDesignerHostAction::ApplyTokensToWorld => {
            let count = apply_tokens_to_world_with_undo(engine);
            engine.ui.set_status_message(
                format!("Applied theme/locale tokens to {count} component(s)."),
                STATUS_OK,
            );
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (count > 0, count > 0)
        }
        UiDesignerHostAction::SetReflectedWidgetProp {
            entity,
            widget_type,
            property_name,
            value,
        } => {
            let comp_reg = ae_plugin_api::engine_component_registry();
            let before_bytes = comp_reg
                .get_by_name(widget_type)
                .and_then(|h| h.capture(&engine.core.world, entity));
            let res = engine.sim.ui_runtime.widget_registry.set_prop(
                &mut engine.core.world,
                entity,
                widget_type,
                property_name,
                value,
            );
            match res {
                Ok(ae_ui::core::reflection::UiPropWriteOutcome::Changed {
                    dirty_flags,
                    dirty_reason,
                }) => {
                    if let (Some(old_bytes), Some(new_bytes)) = (
                        before_bytes,
                        comp_reg
                            .get_by_name(widget_type)
                            .and_then(|h| h.capture(&engine.core.world, entity)),
                    ) && old_bytes != new_bytes
                    {
                        ae_editor::actions::record_component_modify_batch(
                            &mut engine.editor,
                            vec![(entity, widget_type, old_bytes, new_bytes)],
                        );
                    }
                    let _ = engine.runtime_ui_pass.dirty_tracker_mut().mark_dirty(
                        &mut engine.core.world,
                        entity,
                        dirty_flags,
                        dirty_reason,
                    );
                    engine.ui.tag_panel_redraw(PanelId::Inspector);
                    engine.ui.tag_panel_redraw(PanelId::UiDesigner);
                    (true, true)
                }
                Ok(ae_ui::core::reflection::UiPropWriteOutcome::Unchanged) => (false, false),
                Err(err) => {
                    engine
                        .ui
                        .set_status_message(format!("Reflected property error: {err}"), STATUS_ERR);
                    (false, false)
                }
            }
        }
        UiDesignerHostAction::OpenGitDiffDialog => {
            if let Some(path) = pick_diff_file_path() {
                let res = compute_and_store_file_diff(&mut engine.ui.ui_designer_state, &path);
                let ok = report_result(engine, format!("Diff loaded: {}", path.display()), res);
                engine.ui.tag_panel_redraw(PanelId::UiDesigner);
                return (false, ok);
            }
            (false, false)
        }
        UiDesignerHostAction::ComputeFileGitDiff(path) => {
            let res = compute_and_store_file_diff(&mut engine.ui.ui_designer_state, &path);
            let ok = report_result(engine, format!("Diff loaded: {}", path.display()), res);
            engine.ui.tag_panel_redraw(PanelId::UiDesigner);
            (false, ok)
        }
        UiDesignerHostAction::ImportUiAssetDialog(kind) => {
            super::ui_import_export::handle_import_dialog(engine, kind)
        }
        UiDesignerHostAction::ImportUiAssetPath { kind, path } => {
            super::ui_import_export::handle_import_path(engine, kind, &path)
        }
        UiDesignerHostAction::LocaleExchangeExportDialog(format) => {
            super::ui_import_export::handle_locale_export_dialog(engine, format)
        }
        UiDesignerHostAction::LocaleExchangeImportDialog(format) => {
            super::ui_import_export::handle_locale_import_dialog(engine, format)
        }
        UiDesignerHostAction::ScanUiAssetUsage => {
            super::ui_import_export::handle_scan_ui_asset_usage(engine)
        }
        UiDesignerHostAction::PushToDevice => {
            let res = super::ui_live_push::push_active_ui_to_device(engine);
            let target = engine.host_io.live_push.target_addr();
            match res {
                Ok(count) => {
                    engine.ui.set_status_message(
                        format!("Pushed {count} UI payload(s) to {target}."),
                        STATUS_OK,
                    );
                }
                Err(err) => {
                    engine.ui.set_status_message(
                        format!("Live push to {target} failed: {err}"),
                        STATUS_ERR,
                    );
                }
            }
            (false, false)
        }
    }
}

/// Scans active VFS entries for `.aeuitemplate` and `.aeuiflow` workspace assets, loading
/// discovered templates into `UiTemplateCatalogState` / `UiRuntimeState` and populating
/// `UiFlowPrototypeState` (falling back to demo seeds only when zero workspace files exist).
pub(crate) fn scan_workspace_templates_and_flows(engine: &mut EditorSession) -> (usize, usize) {
    scan_vfs_templates_and_flows(
        engine.host_io.active_vfs.as_deref(),
        &mut engine.sim.ui_runtime,
        &mut engine.ui.ui_designer_state,
    )
}

/// Scans an optional [`ae_world::VfsProvider`] (falling back to workspace `Content/` on disk
/// when VFS returns no UI entries) for `.aeuitemplate` and `.aeuiflow` assets, loading found
/// files into `runtime` and `designer` cleanly.
pub(crate) fn scan_vfs_templates_and_flows(
    vfs: Option<&dyn ae_world::VfsProvider>,
    runtime: &mut ae_app::simulation_host::ui::UiRuntimeState,
    designer: &mut ae_uidesign::UiDesignerState,
) -> (usize, usize) {
    let mut disk_entries: Vec<(String, String)> = Vec::new();
    if let Some(provider) = vfs {
        let mut names = provider.list_entries();
        names.sort();
        for rel in names {
            if (rel.ends_with(".aeuitemplate") || rel.ends_with(".aeuiflow"))
                && let Ok(bytes) = provider.read_bytes(&rel)
                && let Ok(text) = String::from_utf8(bytes)
            {
                disk_entries.push((rel, text));
            }
        }
    }
    if disk_entries.is_empty() {
        let content_dir = std::path::Path::new("Content");
        if content_dir.is_dir() {
            collect_disk_ui_designer_files(content_dir, &mut disk_entries);
            disk_entries.sort_by(|a, b| a.0.cmp(&b.0));
        }
    }
    let mut templates = Vec::new();
    let mut first_flow = None;
    for (rel, raw) in disk_entries {
        if rel.ends_with(".aeuitemplate") {
            let parsed = ae_scene::UiAssetMigrator::upgrade_json_str_if_header_present(
                &raw,
                Some(ae_plugin_api::UiAssetKind::Template),
            )
            .map_err(|e| e.to_string())
            .and_then(|u| {
                ae_ui::reactive::UiTemplateAsset::from_json_str(&u).map_err(|e| e.to_string())
            });
            match parsed {
                Ok(tpl) => {
                    runtime.register_template(tpl.clone());
                    templates.push(tpl);
                }
                Err(err) => log::warn!("Skipping invalid .aeuitemplate '{rel}': {err}"),
            }
        } else if rel.ends_with(".aeuiflow") && first_flow.is_none() {
            let parsed = ae_scene::UiAssetMigrator::upgrade_json_str_if_header_present(
                &raw,
                Some(ae_plugin_api::UiAssetKind::Flow),
            )
            .map_err(|e| e.to_string())
            .and_then(|u| ae_ui::flow::UiFlowAsset::from_json(&u).map_err(|e| e.to_string()));
            match parsed {
                Ok(flow) => first_flow = Some(flow),
                Err(err) => log::warn!("Skipping invalid .aeuiflow '{rel}': {err}"),
            }
        }
    }
    let tpl_count = templates.len();
    if tpl_count > 0 {
        let mut catalog = ae_uidesign::UiTemplateCatalogState::empty();
        for tpl in templates {
            catalog.add_template(tpl);
        }
        designer.template_catalog = catalog;
    }
    let flow_count = usize::from(first_flow.is_some());
    if let Some(flow) = first_flow {
        designer.flow_prototype = ae_uidesign::UiFlowPrototypeState::new(flow);
    }
    (tpl_count, flow_count)
}

fn collect_disk_ui_designer_files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_disk_ui_designer_files(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(ext, "aeuitemplate" | "aeuiflow")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push((path.to_string_lossy().into_owned(), text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::EntityGuid;
    use ae_uidesign::{UiAnimTargetPreset, UiAnimValue, UiDesignerState, UiEasing};

    #[test]
    fn test_save_and_load_all_designer_asset_kinds_round_trip() {
        let dir = std::env::temp_dir().join("aeon_uidesign_io_roundtrip_test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut src = UiDesignerState::default();
        let idx = src
            .anim_editor
            .add_track_for_entity(EntityGuid(0x55), UiAnimTargetPreset::ElementAlpha);
        src.anim_editor
            .upsert_keyframe(idx, 0.5, UiAnimValue::Float(0.25), UiEasing::Linear);
        src.action_graph_editor.add_rule(
            Some(EntityGuid(0x99)),
            ae_uidesign::UiActionTrigger::Click,
            ae_uidesign::default_toggle_visible_action(Some(EntityGuid(0x99))),
        );
        src.theme_loc_editor.cycle_builtin_theme();
        src.theme_loc_editor.set_locale_entry("hud.hp", "HP {0}");

        let kinds = [
            UiDesignerAssetKind::Anim,
            UiDesignerAssetKind::StateMachine,
            UiDesignerAssetKind::ActionGraph,
            UiDesignerAssetKind::Theme,
            UiDesignerAssetKind::Style,
            UiDesignerAssetKind::Locale,
            UiDesignerAssetKind::Binding,
            UiDesignerAssetKind::Template,
            UiDesignerAssetKind::Flow,
        ];
        for kind in kinds {
            let path = dir.join(format!("sample.{}", kind.extension()));
            assert!(save_designer_asset(&mut src, kind, &path).is_ok());
            assert!(path.is_file());
        }

        let mut dst = UiDesignerState::default();
        for kind in kinds {
            let path = dir.join(format!("sample.{}", kind.extension()));
            assert!(load_designer_asset(&mut dst, kind, &path).is_ok());
        }
        assert_eq!(dst.anim_editor.clip.tracks.len(), 1);
        assert_eq!(dst.action_graph_editor.asset.rules.len(), 1);
        assert_eq!(
            dst.theme_loc_editor.theme.mode,
            ae_uidesign::UiThemeMode::Light
        );
        assert_eq!(
            dst.theme_loc_editor.resolve_locale_pattern("hud.hp", ""),
            "HP {0}"
        );

        // Negative case: loading a nonexistent or malformed file preserves existing state.
        let bad = dir.join("missing.aeuianim");
        assert!(load_designer_asset(&mut dst, UiDesignerAssetKind::Anim, &bad).is_err());
        assert_eq!(dst.anim_editor.clip.tracks.len(), 1);

        // Overwriting an existing asset populates asset_diff_preview automatically.
        let theme_path = dir.join("sample.aeuitheme");
        dst.theme_loc_editor.cycle_builtin_theme();
        assert!(save_designer_asset(&mut dst, UiDesignerAssetKind::Theme, &theme_path).is_ok());
        assert!(dst.asset_diff_preview.added_count > 0 || dst.asset_diff_preview.removed_count > 0);

        // Untracked file diff computes added lines without failing.
        assert!(compute_and_store_file_diff(&mut dst, &theme_path).is_ok());
        assert!(dst.show_diff_pane);
        assert!(dst.asset_diff_preview.added_count > 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_scan_replaces_demo_catalog_and_flow_from_vfs_or_keeps_seed_on_empty() {
        use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};

        let mut rt = ae_app::simulation_host::ui::UiRuntimeState::new();
        let mut designer = UiDesignerState::default();
        let empty_vfs =
            PakMemoryVfsProvider::from_bytes(PakBuilder::new().build_to_vec().expect("empty pak"))
                .expect("empty vfs");
        assert_eq!(
            scan_vfs_templates_and_flows(Some(&empty_vfs), &mut rt, &mut designer),
            (0, 0)
        );
        // Demo seed stays intact when workspace has no template/flow files.
        assert_eq!(designer.template_catalog.entries.len(), 1);

        let tpl_guid = ae_plugin_api::AssetGuid::from_raw(0xBEEF);
        let tpl_json =
            ae_ui::reactive::UiTemplateAsset::new(tpl_guid, "HudCard", EntityGuid(1), "Root")
                .to_pretty_json()
                .expect("tpl json");
        let flow_json = ae_uidesign::default_demo_flow()
            .to_json()
            .expect("flow json");
        let mut builder = PakBuilder::new();
        builder.add_asset(
            "Content/ui/hud_card.aeuitemplate",
            AssetKind::Unknown,
            PakCodec::Raw,
            tpl_json.into_bytes(),
        );
        builder.add_asset(
            "Content/ui/main.aeuiflow",
            AssetKind::Unknown,
            PakCodec::Raw,
            flow_json.into_bytes(),
        );
        builder.add_asset(
            "Content/ui/corrupt.aeuiflow",
            AssetKind::Unknown,
            PakCodec::Raw,
            b"{ not json".to_vec(),
        );
        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
        let counts = scan_vfs_templates_and_flows(Some(&vfs), &mut rt, &mut designer);
        assert_eq!(counts, (1, 1));
        assert_eq!(designer.template_catalog.entries[0].asset.name, "HudCard");
        assert!(rt.templates.contains_key(&tpl_guid));
    }
}
