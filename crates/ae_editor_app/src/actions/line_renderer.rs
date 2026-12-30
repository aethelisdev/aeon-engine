// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for [`LineUiAction`] persistent mesh and 2D polyline collider baking
//! with full Undo/Redo recording and multi-source project root resolution.
//!
//! Writes baked `ModelId` meshes to `Assets/BakedLines/<guid>.aemesh` via
//! [`ae_scene::bake_line_to_model_persistent`] so `.aeworld` save/load round-trips remain
//! intact, and reuses `ae_app::simulation_host::line` view/matrix helpers to avoid duplication.

use std::path::PathBuf;

use ae_app::simulation_host::line::{cgmath_to_glam, default_bake_view};
use ae_editor::undo_redo::{Command, Property};
use ae_editor_ui::ui::line_renderer_types::LineAssetSlot;
use ae_editor_ui::ui::{LineUiAction, PanelId};
use ae_plugin_api::{EntityGuid, LineRenderer};
use ae_scene::{
    BakeLineModelRequest, bake_line_to_collider_2d_component, bake_line_to_model_persistent,
};
use ae_transform::get_world_matrix;
use irisui::prelude::Color;

use crate::session::EditorSession;

/// Resolves the active project root directory for writing persistent `Assets/BakedLines/` files.
fn resolve_project_root(engine: &mut EditorSession) -> PathBuf {
    let modal_root = &engine.ui.export_modal_mut().project_root;
    if !modal_root.as_os_str().is_empty() && modal_root.exists() {
        return modal_root.clone();
    }
    if let Some(world_dir) = engine.host_io.saved_world_dir.as_deref()
        && let Some(discovered) = super::scene_io::discover_project_root_for_world(world_dir)
    {
        return discovered;
    }
    log::warn!("No active project root found for Bake to Model; falling back to working directory");
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Returns the entity's persistent [`EntityGuid`], assigning a deterministic GUID when missing.
fn ensure_entity_guid(engine: &mut EditorSession, entity: ae_ecs::Entity) -> EntityGuid {
    if let Ok(guid) = engine.core.world.get_copied::<EntityGuid>(entity) {
        return guid;
    }
    let seed = engine.core.active_world_guid.0
        ^ (entity.to_bits().get() as u128).wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834);
    let guid = EntityGuid(seed.max(1));
    let _ = engine.core.world.insert_one(entity, guid);
    guid
}

fn capture_component_bytes(
    engine: &EditorSession,
    entity: ae_ecs::Entity,
    type_name: &str,
) -> Option<Vec<u8>> {
    engine
        .editor
        .component_registry
        .get_by_name(type_name)
        .and_then(|h| h.capture(&engine.core.world, entity))
}

fn record_component_presence_undo(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    type_name: &str,
    old_data: Option<Vec<u8>>,
) {
    let new_data = capture_component_bytes(engine, entity, type_name);
    if old_data != new_data {
        ae_editor::history::push_undo(
            &mut engine.editor,
            Command::Modify(
                entity,
                Property::ComponentPresence {
                    type_name: type_name.to_owned(),
                    old_data,
                    new_data,
                },
            ),
        );
        engine.editor.redo_stack.clear();
    }
}

/// Executes a [`LineUiAction`] emitted by the `LineRenderer` Inspector card and returns
/// `(mark_dirty, trigger_panel_refresh)`.
pub(crate) fn handle_line_action(engine: &mut EditorSession, action: LineUiAction) -> (bool, bool) {
    match action {
        LineUiAction::BakeToModel(entity) => bake_to_model(engine, entity),
        LineUiAction::BakeToCollider2D { entity, tolerance } => {
            bake_to_collider_2d(engine, entity, tolerance)
        }
        LineUiAction::SetEditMode { entity, mode } => {
            engine
                .gizmos
                .line_edit
                .sync_entity(Some(entity.to_bits().get()));
            engine.gizmos.line_edit.mode = mode;
            if mode == ae_gizmos::LineEditMode::ContinuousAppend {
                engine.gizmos.line_edit.begin_continuous_append();
            } else if mode == ae_gizmos::LineEditMode::Off {
                engine.gizmos.line_edit.hover_preview_world = None;
                engine.gizmos.line_edit.clear_selection();
            }
            engine.editor.line_edit_active = mode != ae_gizmos::LineEditMode::Off;
            engine.ui.sync_line_edit_state(
                engine.gizmos.line_edit.mode,
                engine.gizmos.line_edit.snap_to_grid,
                engine.gizmos.line_edit.snap_to_surface,
                engine.gizmos.line_edit.simplify_preview_tolerance.is_some(),
            );
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, true)
        }
        LineUiAction::SetSnapToGrid(enabled) => {
            engine.gizmos.line_edit.snap_to_grid = enabled;
            (false, false)
        }
        LineUiAction::SetSnapToSurface(enabled) => {
            engine.gizmos.line_edit.snap_to_surface = enabled;
            (false, false)
        }
        LineUiAction::SetSimplifyPreview { entity, tolerance } => {
            engine
                .gizmos
                .line_edit
                .sync_entity(Some(entity.to_bits().get()));
            match tolerance.filter(|t| t.is_finite() && *t > 0.0) {
                Some(tol) => {
                    if let Ok(line) = engine.core.world.get_cloned::<LineRenderer>(entity) {
                        let removed = ae_editor::line_tools::compute_simplify_removed_indices(
                            &line.points,
                            line.closed_loop,
                            tol,
                        );
                        engine.gizmos.line_edit.simplify_cached_revision =
                            Some(line.geometry_revision);
                        engine
                            .gizmos
                            .line_edit
                            .set_simplify_preview(Some(tol), removed);
                    }
                }
                None => engine
                    .gizmos
                    .line_edit
                    .set_simplify_preview(None, Vec::new()),
            }
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, true)
        }
        LineUiAction::ApplySimplify { entity, tolerance } => {
            engine
                .gizmos
                .line_edit
                .set_simplify_preview(None, Vec::new());
            if let Some(removed) = ae_editor::line_tools::apply_simplify_with_undo(
                &mut engine.core.world,
                &mut engine.editor,
                entity,
                tolerance,
            ) {
                if let Ok(line) = engine.core.world.get_cloned::<LineRenderer>(entity) {
                    engine.gizmos.line_edit.clamp_to_len(line.points.len());
                }
                engine.ui.set_status_message(
                    format!("Simplified LineRenderer: removed {removed} point(s)."),
                    Color::GREEN,
                );
                engine.ui.sync_line_edit_state(
                    engine.gizmos.line_edit.mode,
                    engine.gizmos.line_edit.snap_to_grid,
                    engine.gizmos.line_edit.snap_to_surface,
                    false,
                );
                engine.ui.tag_panel_redraw(PanelId::Inspector);
                engine.ui.tag_panel_redraw(PanelId::Viewport);
                (true, true)
            } else {
                engine.ui.set_status_message(
                    "No LineRenderer control points qualified for simplification.".to_owned(),
                    Color::YELLOW,
                );
                (false, false)
            }
        }
        LineUiAction::DeleteSelectedPoints(entity) => {
            if !engine
                .gizmos
                .line_edit
                .is_active_for(entity.to_bits().get())
            {
                return (false, false);
            }
            let removed = ae_editor::line_tools::delete_selected_points_with_undo(
                &mut engine.core.world,
                &mut engine.editor,
                entity,
                &engine.gizmos.line_edit.selected_points,
            );
            if removed > 0 {
                engine.gizmos.line_edit.clear_selection();
                engine.ui.set_status_message(
                    format!("Deleted {removed} LineRenderer point(s)."),
                    Color::GREEN,
                );
                engine.ui.tag_panel_redraw(PanelId::Inspector);
                engine.ui.tag_panel_redraw(PanelId::Viewport);
                (true, true)
            } else {
                (false, false)
            }
        }
        LineUiAction::PickAssetSlot { entity, slot } => pick_line_asset_slot(engine, entity, slot),
    }
}

fn pick_line_asset_slot(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    slot: LineAssetSlot,
) -> (bool, bool) {
    let (title, exts): (&str, &[&str]) = match slot {
        LineAssetSlot::Texture | LineAssetSlot::Uv1Texture => (
            "Select Line Texture",
            &["png", "jpg", "jpeg", "tga", "bmp", "webp"],
        ),
        LineAssetSlot::CustomShader => ("Select Custom Line Shader", &["wgsl"]),
    };
    let Some(path) = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Supported Assets", exts)
        .pick_file()
    else {
        return (false, false);
    };
    let Some(path_str) = path.to_str() else {
        return (false, false);
    };
    let loaded: Result<ae_plugin_api::AssetHandle, String> = match slot {
        LineAssetSlot::Texture | LineAssetSlot::Uv1Texture => {
            let handle = engine
                .render
                .render_state
                .load_texture(&mut engine.render.asset_manager, path_str);
            if handle != ae_plugin_api::AssetHandle::default()
                && engine.render.asset_manager.textures.get(handle).is_some()
            {
                Ok(handle)
            } else {
                Err(format!("Failed to load texture '{path_str}'"))
            }
        }
        LineAssetSlot::CustomShader => engine
            .render
            .render_state
            .load_shader(&mut engine.render.asset_manager, path_str),
    };
    match loaded {
        Ok(handle) => {
            let old_bytes = capture_component_bytes(engine, entity, "LineRenderer");
            if let Ok(mut line) = engine.core.world.get_cloned::<LineRenderer>(entity) {
                match slot {
                    LineAssetSlot::Texture => line.texture = Some(handle),
                    LineAssetSlot::CustomShader => line.custom_shader = Some(handle),
                    LineAssetSlot::Uv1Texture => line.uv1.texture = Some(handle),
                }
                let _ = engine.core.world.insert_one(entity, line);
                record_component_presence_undo(engine, entity, "LineRenderer", old_bytes);
                engine
                    .ui
                    .set_status_message(format!("Bound asset to {slot:?}"), Color::GREEN);
                engine.ui.tag_panel_redraw(PanelId::Inspector);
                engine.ui.tag_panel_redraw(PanelId::Viewport);
                return (true, true);
            }
            (false, false)
        }
        Err(err) => {
            engine
                .ui
                .set_status_message(format!("Asset load failed: {err}"), Color::RED);
            (false, false)
        }
    }
}

fn bake_to_model(engine: &mut EditorSession, entity: ae_ecs::Entity) -> (bool, bool) {
    let Ok(line) = engine.core.world.get_cloned::<LineRenderer>(entity) else {
        engine.ui.set_status_message(
            "Bake to Model requires a LineRenderer component.".to_owned(),
            Color::YELLOW,
        );
        return (false, false);
    };
    let old_model = capture_component_bytes(engine, entity, "ModelId");
    let project_root = resolve_project_root(engine);
    let world_matrix = cgmath_to_glam(get_world_matrix(&engine.core.world, entity));
    let viewport_h = engine.render.render_state.config.height.max(1);
    let view = default_bake_view(&engine.render.camera, viewport_h);
    let target_guid = ensure_entity_guid(engine, entity);
    let req = BakeLineModelRequest {
        project_root: &project_root,
        source_line: &line,
        source_world_matrix: world_matrix,
        target_world_matrix: world_matrix,
        view: &view,
        target: entity,
        target_guid,
    };
    match bake_line_to_model_persistent(
        &mut engine.core.world,
        &engine.render.render_state,
        &mut engine.render.asset_manager,
        req,
    ) {
        Ok((_handle, rel_path)) => {
            record_component_presence_undo(engine, entity, "ModelId", old_model);
            engine
                .ui
                .set_status_message(format!("Baked LineRenderer to {rel_path}"), Color::GREEN);
            engine.ui.tag_panel_redraw(PanelId::Inspector);
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (true, true)
        }
        Err(err) => {
            engine
                .ui
                .set_status_message(format!("Line bake failed: {err}"), Color::RED);
            (false, false)
        }
    }
}

fn bake_to_collider_2d(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    tolerance: f32,
) -> (bool, bool) {
    let Ok(line) = engine.core.world.get_cloned::<LineRenderer>(entity) else {
        engine.ui.set_status_message(
            "Bake Collider2D requires a LineRenderer component.".to_owned(),
            Color::YELLOW,
        );
        return (false, false);
    };
    let old_col = capture_component_bytes(engine, entity, "Collider2D");
    let world_matrix = cgmath_to_glam(get_world_matrix(&engine.core.world, entity));
    let Some(collider) = bake_line_to_collider_2d_component(&line, world_matrix, tolerance) else {
        engine.ui.set_status_message(
            "LineRenderer has fewer than 2 valid points for Polyline Collider2D.".to_owned(),
            Color::YELLOW,
        );
        return (false, false);
    };
    let _ = engine.core.world.insert_one(entity, collider);
    record_component_presence_undo(engine, entity, "Collider2D", old_col);
    engine.ui.set_status_message(
        "Baked LineRenderer spine into Polyline Collider2D.".to_owned(),
        Color::GREEN,
    );
    engine.ui.tag_panel_redraw(PanelId::Inspector);
    engine.ui.tag_panel_redraw(PanelId::Viewport);
    (true, true)
}
