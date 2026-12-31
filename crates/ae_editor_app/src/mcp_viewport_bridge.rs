// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live viewport camera manipulation, hierarchy reparenting, gizmo/overlay toggles,
//! and asset discovery/spawning helpers bridged to [`crate::mcp_host`].

use crate::mcp_world_bridge::sync_physics_and_ui;
use crate::session::EditorSession;
use ae_assets::ImportAssetKind;
use ae_camera::{Camera, ProjectionMode};
use ae_camera_controller::{focus_camera_on_entity, focus_camera_on_point};
use ae_core::modules::EngineMode;
use ae_ecs::Entity;
use ae_editor::actions::record_spawn;
use ae_gizmos::{GizmoMode, GizmoSpace};
use ae_mcp::{McpCameraState, McpCameraUpdate, McpGizmoSpec, McpSpawnResult};
use ae_plugin_api::Name;
use ae_scene::{Prefab, spawn_model_from_path, spawn_sprite_from_path};
use ae_transform::{parent_entity_keep_world_transform, unparent_entity_keep_world_transform};
use cgmath::{InnerSpace, Point3, Rad};
use serde_json::{Value, json};
use std::path::Path;

/// Snapshots active viewport camera position, target, yaw/pitch angles, mode, and look status.
#[must_use]
pub fn capture_camera_state(camera: &Camera, look_active: bool) -> McpCameraState {
    McpCameraState {
        position: [camera.position.x, camera.position.y, camera.position.z],
        target: [camera.target.x, camera.target.y, camera.target.z],
        yaw_deg: camera.yaw.0.to_degrees(),
        pitch_deg: camera.pitch.0.to_degrees(),
        mode: match camera.mode {
            ProjectionMode::Perspective => "Perspective".to_string(),
            ProjectionMode::Orthographic => "Orthographic".to_string(),
        },
        fov_y: camera.fovy,
        ortho_scale: camera.ortho_scale,
        look_active,
    }
}

/// Applies explicit position, target, yaw/pitch, delta look, or projection mutations to `camera`.
///
/// # Errors
/// Returns an error string when `mode` is unrecognized or `fov_y`/`ortho_scale` fall outside valid ranges.
pub fn apply_camera_update(
    camera: &mut Camera,
    spec: &McpCameraUpdate,
    look_active: bool,
) -> Result<McpCameraState, String> {
    if let Some(ref raw_mode) = spec.mode {
        if raw_mode.eq_ignore_ascii_case("perspective") {
            camera.mode = ProjectionMode::Perspective;
        } else if raw_mode.eq_ignore_ascii_case("orthographic") {
            camera.mode = ProjectionMode::Orthographic;
        } else {
            return Err(format!(
                "Unknown camera mode '{raw_mode}' (expected 'Perspective' or 'Orthographic')"
            ));
        }
    }
    if let Some(fov) = spec.fov_y {
        if !(1.0..=175.0).contains(&fov) {
            return Err(format!("'fov_y' must be within [1.0, 175.0], got {fov}"));
        }
        camera.fovy = fov;
    }
    if let Some(ortho) = spec.ortho_scale {
        if ortho <= 0.05 {
            return Err(format!("'ortho_scale' must be > 0.05, got {ortho}"));
        }
        camera.ortho_scale = ortho;
    }

    if let Some([x, y, z]) = spec.position {
        camera.position = Point3::new(x, y, z);
    }

    if let Some([tx, ty, tz]) = spec.target {
        let target_pt = Point3::new(tx, ty, tz);
        camera.target = target_pt;
        let diff = target_pt - camera.position;
        if diff.magnitude2() > 1e-8 {
            let dir = diff.normalize();
            camera.pitch = Rad(dir.y.clamp(-0.999, 0.999).asin());
            camera.yaw = Rad(dir.z.atan2(dir.x));
        }
    } else {
        let max_pitch = 89.0_f32.to_radians();
        if let Some(yaw_deg) = spec.yaw_deg {
            camera.yaw = Rad(yaw_deg.to_radians());
        }
        if let Some(pitch_deg) = spec.pitch_deg {
            camera.pitch = Rad(pitch_deg.to_radians().clamp(-max_pitch, max_pitch));
        }
        if let Some(dyaw) = spec.delta_yaw_deg {
            camera.yaw = Rad(camera.yaw.0 + dyaw.to_radians());
        }
        if let Some(dpitch) = spec.delta_pitch_deg {
            camera.pitch = Rad((camera.pitch.0 + dpitch.to_radians()).clamp(-max_pitch, max_pitch));
        }
        let dist = (camera.target - camera.position).magnitude().max(5.0);
        camera.target = camera.position + camera.get_forward() * dist;
    }

    Ok(capture_camera_state(camera, look_active))
}

/// Applies [`McpCameraUpdate`] to the active [`EditorSession`] camera and triggers a live redraw.
///
/// # Errors
/// Propagates camera validation errors cleanly.
pub fn set_session_camera(
    engine: &mut EditorSession,
    spec: &McpCameraUpdate,
) -> Result<McpCameraState, String> {
    let state = apply_camera_update(
        &mut engine.render.camera,
        spec,
        engine.editor.viewport_camera_look_active,
    )?;
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();
    Ok(state)
}

/// Frames the [`EditorSession`] viewport camera onto `target` entity or `point`.
///
/// # Errors
/// Returns an error string when entity lookup fails or target entity lacks `Position`.
pub fn focus_session_camera(
    engine: &mut EditorSession,
    target_entity: Option<Entity>,
    point: Option<[f32; 3]>,
    distance: f32,
) -> Result<McpCameraState, String> {
    if let Some([x, y, z]) = point {
        focus_camera_on_point(&mut engine.render.camera, Point3::new(x, y, z), distance);
    } else if let Some(ent) = target_entity {
        if !focus_camera_on_entity(&mut engine.render.camera, &engine.core.world, ent, distance) {
            return Err("Target entity has no Position component to focus on".to_string());
        }
    } else {
        return Err("Provide entity ('id_bits'/'name'), active selection, or 'point'".to_string());
    }
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();
    Ok(capture_camera_state(
        &engine.render.camera,
        engine.editor.viewport_camera_look_active,
    ))
}

/// Applies synthetic pointer look/pan deltas to the Edit-mode viewport camera when right-drag look is active.
///
/// Mirrors the coordinate rules used by `ae_editor::interactions::viewport::handle_cursor_moved` so
/// `input.game` `mouse_delta` rotates Perspective views and pans Orthographic views cleanly.
pub(crate) fn apply_edit_viewport_delta(engine: &mut EditorSession, dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return;
    }
    if engine.render.camera.mode == ProjectionMode::Orthographic {
        let rect = engine.render.render_state.last_viewport_rect;
        let scale_factor = engine.window.window.scale_factor() as f32;
        let vp_h = ((rect.max_y - rect.min_y) * scale_factor).max(1.0);
        ae_camera_controller::pan_orthographic_camera(
            &mut engine.render.camera,
            dx as f64,
            dy as f64,
            vp_h,
        );
    } else {
        ae_camera_controller::apply_mouse_look(
            &mut engine.render.camera,
            dx as f64,
            dy as f64,
            engine.editor.config.mouse_sensitivity,
        );
    }
}

/// Attaches `child` to `parent` (or clears parent when `clear_parent` is `true`), preserving world transform.
///
/// # Errors
/// Returns an error string when reparenting would create a cycle or target entities are missing.
pub fn reparent_session_entity(
    engine: &mut EditorSession,
    child: Entity,
    parent: Option<Entity>,
    clear_parent: bool,
) -> Result<Value, String> {
    if clear_parent {
        let detached = unparent_entity_keep_world_transform(&mut engine.core.world, child);
        sync_physics_and_ui(engine);
        return Ok(json!({
            "child_id_bits": child.to_bits().get(),
            "parent_id_bits": Value::Null,
            "detached": detached,
        }));
    }

    let Some(parent_ent) = parent else {
        return Err("Target parent entity required when clear_parent is false".to_string());
    };
    if !parent_entity_keep_world_transform(&mut engine.core.world, child, parent_ent) {
        return Err("Reparent rejected (self-parenting, missing entity, or cycle)".to_string());
    }
    sync_physics_and_ui(engine);
    Ok(json!({
        "child_id_bits": child.to_bits().get(),
        "parent_id_bits": parent_ent.to_bits().get(),
        "detached": false,
    }))
}

/// Updates active gizmo tool mode/space and viewport debug overlay flags on [`EditorSession`].
///
/// # Errors
/// Returns an error string if `spec.mode` or `spec.space` names an unrecognized option.
pub fn configure_session_viewport(
    engine: &mut EditorSession,
    spec: &McpGizmoSpec,
) -> Result<Value, String> {
    if let Some(ref mode_raw) = spec.mode {
        engine.editor.gizmo_mode = match mode_raw.to_ascii_lowercase().as_str() {
            "pan" | "hand" => GizmoMode::Pan,
            "select" => GizmoMode::Select,
            "translate" => GizmoMode::Translate,
            "rotate" => GizmoMode::Rotate,
            "scale" => GizmoMode::Scale,
            _ => {
                return Err(format!(
                    "Unknown gizmo mode '{mode_raw}' (expected Pan, Select, Translate, Rotate, or Scale)"
                ));
            }
        };
    }
    if let Some(ref space_raw) = spec.space {
        engine.editor.gizmo_space = match space_raw.to_ascii_lowercase().as_str() {
            "world" => GizmoSpace::World,
            "local" => GizmoSpace::Local,
            _ => {
                return Err(format!(
                    "Unknown gizmo space '{space_raw}' (expected World or Local)"
                ));
            }
        };
    }
    if let Some(grid) = spec.show_grid {
        engine.editor.grid_enabled = grid;
    }
    if let Some(wire) = spec.wireframe {
        engine.editor.wireframe_enabled = wire;
    }
    if let Some(colliders) = spec.show_colliders {
        engine.editor.show_all_colliders = colliders;
    }
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();

    Ok(json!({
        "gizmo_mode": format!("{:?}", engine.editor.gizmo_mode),
        "gizmo_space": format!("{:?}", engine.editor.gizmo_space),
        "show_grid": engine.editor.grid_enabled,
        "wireframe": engine.editor.wireframe_enabled,
        "show_all_colliders": engine.editor.show_all_colliders,
        "mode": format!("{:?}", engine.window.mode),
        "is_2d": engine.window.mode == EngineMode::Edit && engine.render.is_2d(),
    }))
}

/// Lists discovered workspace assets using [`ae_assets::scanner`] with zero hardcoded formats.
///
/// # Errors
/// Returns an error string when asset serialization fails.
pub fn list_session_assets(
    engine: &EditorSession,
    kind_filter: Option<&str>,
    folder_filter: Option<&str>,
) -> Result<Value, String> {
    let mut fallback_browser;
    let cached_items = if engine.ui.asset_browser.cached_items.is_empty() {
        fallback_browser = ae_assets::AssetBrowserState::default();
        let _ = ae_assets::scanner::rescan_assets_if_needed(
            &mut fallback_browser,
            &engine.render.asset_manager.models,
            &engine.render.asset_manager.textures,
            &engine.render.asset_manager.shaders,
        );
        &fallback_browser.cached_items
    } else {
        &engine.ui.asset_browser.cached_items
    };

    let entries: Vec<Value> = cached_items
        .iter()
        .filter(|item| {
            kind_filter.is_none_or(|wanted| {
                format!("{:?}", item.category).eq_ignore_ascii_case(wanted)
                    || ImportAssetKind::from_path(&item.path)
                        .is_some_and(|k| format!("{k:?}").eq_ignore_ascii_case(wanted))
            })
        })
        .filter(|item| {
            folder_filter.is_none_or(|sub| {
                item.path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&sub.to_ascii_lowercase())
            })
        })
        .map(|item| {
            json!({
                "name": item.name,
                "path": item.path.to_string_lossy(),
                "relative_path": item.relative_path,
                "category": format!("{:?}", item.category),
                "source": format!("{:?}", item.source),
            })
        })
        .collect();

    Ok(json!({
        "count": entries.len(),
        "assets": entries,
    }))
}

/// Loads and spawns a disk asset (`.glb`, `.gltf`, image texture, or `.aeprefab`) at `position`.
///
/// # Errors
/// Returns an error string if the file is missing, unrecognized by [`ImportAssetKind`], or fails loading.
pub fn spawn_session_asset(
    engine: &mut EditorSession,
    raw_path: &str,
    position: [f32; 3],
    name_override: Option<&str>,
) -> Result<McpSpawnResult, String> {
    let path = Path::new(raw_path);
    if !path.is_file() {
        return Err(format!("Asset file not found: '{}'", path.display()));
    }
    let Some(kind) = ImportAssetKind::from_path(path) else {
        return Err(format!("Unsupported asset format: '{}'", path.display()));
    };

    let entity = match kind {
        ImportAssetKind::GltfModel => spawn_model_from_path(
            &mut engine.core.world,
            &engine.render.render_state,
            &mut engine.render.asset_manager,
            path,
            position,
        )?,
        ImportAssetKind::Texture => spawn_sprite_from_path(
            &mut engine.core.world,
            &engine.render.render_state,
            &mut engine.render.asset_manager,
            path,
            position,
        ),
        ImportAssetKind::Prefab => {
            let prefab = Prefab::load_from_file(path)
                .map_err(|e| format!("Failed loading prefab '{}': {e}", path.display()))?;
            let ent = prefab.instantiate(&mut engine.core.world, None);
            ae_scene::bind_subtree_assets(
                &mut engine.core.world,
                &engine.render.render_state,
                &mut engine.render.asset_manager,
                None,
                ent,
            );
            let _ = engine.core.world.insert_one(
                ent,
                ae_plugin_api::Position::new(position[0], position[1], position[2]),
            );
            ent
        }
        other => {
            return Err(format!(
                "Asset kind '{other:?}' cannot be spawned directly as a scene entity (use scene.load_world or shader asset)"
            ));
        }
    };

    if let Some(custom_name) = name_override {
        let _ = engine
            .core
            .world
            .insert_one(entity, Name(custom_name.to_string()));
    }
    record_spawn(&engine.core.world, &mut engine.editor, entity);
    engine.editor.select_single(Some(entity));
    sync_physics_and_ui(engine);

    let final_name = engine
        .core
        .world
        .get_cloned::<Name>(entity)
        .ok()
        .map(|n| n.0);
    let registry = ae_scene::scene_component_registry();
    let attached = registry
        .handlers()
        .iter()
        .filter(|h| h.has_component(&engine.core.world, entity))
        .map(|h| h.type_name().to_string())
        .collect();

    Ok(McpSpawnResult {
        id_bits: entity.to_bits().get(),
        name: final_name,
        attached_components: attached,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_camera() -> Camera {
        Camera {
            position: Point3::new(0.0, 5.0, -10.0),
            yaw: Rad(90.0_f32.to_radians()),
            pitch: Rad(-26.5_f32.to_radians()),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ProjectionMode::Perspective,
            ortho_scale: 15.0,
            target: Point3::new(0.0, 0.0, 0.0),
        }
    }

    #[test]
    fn test_apply_camera_update_target_look_delta_and_guards() {
        let mut cam = test_camera();
        let state = apply_camera_update(
            &mut cam,
            &McpCameraUpdate {
                position: Some([0.0, 2.0, 10.0]),
                target: Some([0.0, 2.0, 0.0]),
                mode: Some("Orthographic".to_string()),
                ortho_scale: Some(20.0),
                ..Default::default()
            },
            false,
        )
        .expect("target update succeeds");
        assert_eq!(state.mode, "Orthographic");
        assert_eq!(state.ortho_scale, 20.0);
        assert!((state.yaw_deg + 90.0).abs() < 0.05);
        assert!(state.pitch_deg.abs() < 0.05);

        let turned = apply_camera_update(
            &mut cam,
            &McpCameraUpdate {
                delta_yaw_deg: Some(45.0),
                delta_pitch_deg: Some(120.0), // clamped safely below pole
                ..Default::default()
            },
            true,
        )
        .expect("delta look succeeds");
        assert!(turned.look_active);
        assert!((turned.yaw_deg + 45.0).abs() < 0.05);
        assert!(turned.pitch_deg <= 89.01);

        // Negative bounds rejected cleanly
        assert!(
            apply_camera_update(
                &mut cam,
                &McpCameraUpdate {
                    fov_y: Some(250.0),
                    ..Default::default()
                },
                false
            )
            .is_err()
        );
        assert!(
            apply_camera_update(
                &mut cam,
                &McpCameraUpdate {
                    mode: Some("FishEye".to_string()),
                    ..Default::default()
                },
                false
            )
            .is_err()
        );
    }
}
