// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular world construction, dynamic ECS component JSON reflection, binary save/load
//! verification, gameplay input injection, and export execution helpers for [`crate::mcp_host`].

use crate::actions::dispatcher::{change_mode, resolve_export_worlds};
use crate::actions::scene_io::{apply_loaded_scene_to_session, save_session_world_to_path};
use crate::session::EditorSession;
use ae_app::{apply_runtime_save_snapshot, capture_runtime_save_snapshot, save_slot_path};
use ae_core::modules::EngineMode;
use ae_ecs::{ComponentHandler, ComponentRegistry, Entity, World};
use ae_editor::actions::{delete_selected, record_spawn};
use ae_export::{CookCompressionProfile, ExportRequest, ExportTarget, run_export_pipeline};
use ae_mcp::{
    McpExportRequestSpec, McpGameInputCommand, McpMouseButton, McpSaveSlotReport,
    McpSpawnEntitySpec, McpSpawnResult,
};
use ae_plugin_api::{EntityGuid, Name, Position, Rotation, TransformDirty, VisualDirty};
use ae_world::{
    GuidGenerator, ProjectWorkspaceLayout, SaveSlotMetadata, atomic_write_save,
    load_save_with_fallback,
};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use winit::event::ElementState;

/// Looks up a registered component handler by exact or case-insensitive name.
///
/// # Errors
/// Returns an error listing `component_type` when no handler is registered.
pub fn find_component_handler<'a>(
    registry: &'a ComponentRegistry,
    component_type: &str,
) -> Result<&'a dyn ComponentHandler, String> {
    if let Some(exact) = registry.get_by_name(component_type) {
        return Ok(exact);
    }
    registry
        .handlers()
        .iter()
        .find(|h| h.type_name().eq_ignore_ascii_case(component_type))
        .map(|b| &**b)
        .ok_or_else(|| format!("Unknown component type '{component_type}'"))
}

/// Applies JSON `fields` to `component_type` on `entity` through dynamic [`ComponentHandler`]
/// reflection (supporting both partial field merging and full replacement).
///
/// # Errors
/// Returns an error description if the component is unknown, invalid JSON, or fails decoding.
pub fn apply_component_json_on_entity(
    world: &mut World,
    registry: &ComponentRegistry,
    entity: Entity,
    component_type: &str,
    fields: &Value,
    merge: bool,
) -> Result<Value, String> {
    let handler = find_component_handler(registry, component_type)?;

    let payload_value = if merge && let Some(patch_obj) = fields.as_object() {
        if !handler.has_component(world, entity) {
            handler.add_default(world, entity)?;
        }
        if let Some(existing_str) = handler.capture_debug_json(world, entity)
            && let Ok(Value::Object(mut base_obj)) = serde_json::from_str::<Value>(&existing_str)
        {
            for (k, v) in patch_obj {
                base_obj.insert(k.clone(), v.clone());
            }
            Value::Object(base_obj)
        } else {
            fields.clone()
        }
    } else {
        fields.clone()
    };

    let json_text = serde_json::to_string(&payload_value)
        .map_err(|e| format!("Failed to encode component JSON: {e}"))?;
    let binary = handler.transcode_json_to_binary(&json_text)?;
    handler.apply(world, entity, &binary)?;

    let _ = world.insert(entity, (TransformDirty, VisualDirty));
    let normalized = handler
        .capture_debug_json(world, entity)
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(payload_value);
    Ok(normalized)
}

/// Spawns one entity inside `world` with fresh `EntityGuid`, `Position`, optional `Name`, and dynamic
/// `spec.components` resolved via `registry`.
///
/// If any component attachment fails, the half-constructed entity is cleanly despawned before returning `Err`.
///
/// # Errors
/// Returns an error string when any component payload fails deserialization.
pub fn spawn_entity_into_world(
    world: &mut World,
    registry: &ComponentRegistry,
    guid_gen: &mut GuidGenerator,
    spec: &McpSpawnEntitySpec,
) -> Result<(Entity, McpSpawnResult), String> {
    let ent = world.spawn((
        guid_gen.next_entity_guid(),
        Position::new(spec.position[0], spec.position[1], spec.position[2]),
        TransformDirty,
    ));
    if let Some(ref name) = spec.name {
        let _ = world.insert_one(ent, Name(name.clone()));
    }

    let mut attached = Vec::with_capacity(spec.components.len() + 2);
    attached.push("Position".to_string());
    if spec.name.is_some() {
        attached.push("Name".to_string());
    }

    for (comp_name, comp_fields) in &spec.components {
        if let Err(err) =
            apply_component_json_on_entity(world, registry, ent, comp_name, comp_fields, true)
        {
            let _ = world.despawn(ent);
            return Err(format!("Component '{comp_name}': {err}"));
        }
        attached.push(comp_name.clone());
    }

    let is_spatial_3d = world.has::<ae_plugin_api::Rotator>(ent)
        || world.has::<ae_plugin_api::Shape>(ent)
        || world.has::<ae_light::Light>(ent);
    if is_spatial_3d && !world.has::<Rotation>(ent) {
        let _ = world.insert_one(ent, Rotation::identity());
        attached.push("Rotation".to_string());
    }

    Ok((
        ent,
        McpSpawnResult {
            id_bits: ent.to_bits().get(),
            name: spec.name.clone(),
            attached_components: attached,
        },
    ))
}

/// Spawns an entity inside the active [`EditorSession`], records editor undo state, syncs physics,
/// and updates selection/UI panels.
///
/// # Errors
/// Returns an error string if component deserialization fails.
pub fn spawn_entity(
    engine: &mut EditorSession,
    spec: &McpSpawnEntitySpec,
) -> Result<McpSpawnResult, String> {
    let registry = ae_scene::scene_component_registry();
    let mut guid_gen = GuidGenerator::new();
    let (ent, result) =
        spawn_entity_into_world(&mut engine.core.world, registry, &mut guid_gen, spec)?;

    record_spawn(&engine.core.world, &mut engine.editor, ent);
    if spec.select {
        engine.editor.select_single(Some(ent));
    }
    sync_physics_and_ui(engine);
    Ok(result)
}

/// Atomically batch-spawns multiple entities into [`EditorSession`]; rolls back created entities if
/// any entry fails validation.
///
/// # Errors
/// Returns an error string naming the failing entry index and component reason.
pub fn batch_spawn_entities(
    engine: &mut EditorSession,
    specs: &[McpSpawnEntitySpec],
) -> Result<Vec<McpSpawnResult>, String> {
    let registry = ae_scene::scene_component_registry();
    let mut guid_gen = GuidGenerator::new();
    let mut spawned = Vec::with_capacity(specs.len());
    let mut results = Vec::with_capacity(specs.len());

    for (idx, spec) in specs.iter().enumerate() {
        match spawn_entity_into_world(&mut engine.core.world, registry, &mut guid_gen, spec) {
            Ok((ent, res)) => {
                spawned.push((ent, spec.select));
                results.push(res);
            }
            Err(err) => {
                for (rollback_ent, _) in spawned {
                    let _ = engine.core.world.despawn(rollback_ent);
                }
                return Err(format!("Batch spawn failed at index {idx}: {err}"));
            }
        }
    }

    let mut selected_last: Option<Entity> = None;
    for (ent, want_select) in spawned {
        record_spawn(&engine.core.world, &mut engine.editor, ent);
        if want_select {
            selected_last = Some(ent);
        }
    }
    if selected_last.is_some() {
        engine.editor.select_single(selected_last);
    }

    sync_physics_and_ui(engine);
    Ok(results)
}

/// Applies JSON component fields onto an existing target (or selected) entity and refreshes physics/UI.
///
/// # Errors
/// Returns an error string when no entity matches or component decoding fails.
pub fn set_entity_component(
    engine: &mut EditorSession,
    entity: Entity,
    component_type: &str,
    fields: &Value,
    merge: bool,
) -> Result<(u64, Value), String> {
    let registry = ae_scene::scene_component_registry();
    let normalized = apply_component_json_on_entity(
        &mut engine.core.world,
        registry,
        entity,
        component_type,
        fields,
        merge,
    )?;
    sync_physics_and_ui(engine);
    Ok((entity.to_bits().get(), normalized))
}

/// Removes a registered component by type name from `entity` and resynchronizes physics/UI.
///
/// # Errors
/// Returns an error string when `component_type` is not registered.
pub fn remove_entity_component(
    engine: &mut EditorSession,
    entity: Entity,
    component_type: &str,
) -> Result<(u64, bool), String> {
    let registry = ae_scene::scene_component_registry();
    let handler = find_component_handler(registry, component_type)?;
    let had_component = handler.has_component(&engine.core.world, entity);
    if had_component {
        handler.remove_component(&mut engine.core.world, entity);
        let _ = engine.core.world.insert_one(entity, TransformDirty);
        sync_physics_and_ui(engine);
    }
    Ok((entity.to_bits().get(), had_component))
}

/// Despawns `entity` (and any hierarchy links) through editor deletion undo tracking and resyncs physics/UI.
///
/// # Errors
/// Returns an error string if `entity` does not exist in the live world.
pub fn despawn_entity(engine: &mut EditorSession, entity: Entity) -> Result<u64, String> {
    if !engine.core.world.contains(entity) {
        return Err(format!(
            "Entity 0x{:x} does not exist in world",
            entity.to_bits().get()
        ));
    }
    let prev_selection = engine.editor.selected_entities.clone();
    let was_only_selected = prev_selection.as_slice() == [entity];
    engine.editor.select_single(Some(entity));
    delete_selected(&mut engine.core.world, &mut engine.editor);
    if !was_only_selected {
        engine.editor.selected_entities = prev_selection
            .into_iter()
            .filter(|e| *e != entity && engine.core.world.contains(*e))
            .collect();
    }
    sync_physics_and_ui(engine);
    Ok(entity.to_bits().get())
}

/// Saves the live world synchronously to `explicit_path` (or active scene path) as a partitioned archive.
///
/// # Errors
/// Returns an error string if serialization or disk writes fail.
pub fn save_world_to_path(
    engine: &mut EditorSession,
    explicit_path: Option<&str>,
) -> Result<Value, String> {
    let path_buf = explicit_path.map(PathBuf::from);
    let saved = save_session_world_to_path(engine, path_buf.as_deref())
        .map_err(|e| format!("World save failed: {e}"))?;
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();

    Ok(json!({
        "manifest_path": saved.manifest_path.to_string_lossy(),
        "saved_world_dir": saved.saved_world_dir.to_string_lossy(),
        "world_guid": engine.core.active_world_guid.to_string(),
        "cell_count": saved.cell_crcs.len(),
    }))
}

/// Loads an `.aeworld` archive synchronously into [`EditorSession`] and resynchronizes physics and UI.
///
/// # Errors
/// Returns an error string if opening, validating dimension mode, decoding assets, or spawning fails.
pub fn load_world_from_path(engine: &mut EditorSession, path: &str) -> Result<Value, String> {
    let target = PathBuf::from(path);
    let rx = ae_scene::begin_async_scene_load(&target, engine.render.dimension_mode.is_2d())
        .map_err(|e| format!("Failed opening world '{}': {e}", target.display()))?;
    let scene_data = rx
        .recv()
        .map_err(|e| format!("World load channel disconnected: {e}"))??;
    let loaded_entities = scene_data.entities.len();
    apply_loaded_scene_to_session(engine, scene_data, Some(target.clone()));
    engine.window.window.request_redraw();

    Ok(json!({
        "loaded_path": target.to_string_lossy(),
        "world_guid": engine.core.active_world_guid.to_string(),
        "entities_loaded": loaded_entities,
        "streaming_active": engine.sim.streaming.is_some(),
    }))
}

/// Executes a full `.aesave` snapshot capture, atomic write, CRC-validated reload, and ECS restore
/// cycle inside `Saved/SaveGames/slot_<n>.aesave`.
///
/// # Errors
/// Returns an error string if save directory creation, serialization, reload, or verification fails.
pub fn test_save_slot_roundtrip(
    engine: &mut EditorSession,
    slot_index: u16,
    label: &str,
) -> Result<McpSaveSlotReport, String> {
    let layout = ProjectWorkspaceLayout::new(".");
    let save_dir = layout.savegames_dir();
    std::fs::create_dir_all(&save_dir)
        .map_err(|e| format!("Failed to create SaveGames directory: {e}"))?;

    let cell_size = ae_scene::DEFAULT_WORLD_CELL_SIZE;
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let entities_before = count_entities_with_guid(&engine.core.world);

    let meta = SaveSlotMetadata {
        slot_index,
        world_guid: engine.core.active_world_guid,
        timestamp_unix: now_unix,
        play_time_secs: engine.core.time.total_time.max(0.0) as u64,
        label: label.to_string(),
    };
    let snapshot = capture_runtime_save_snapshot(&engine.core.world, meta, cell_size);
    let slot_path = save_slot_path(&save_dir, slot_index);
    atomic_write_save(&slot_path, &snapshot)
        .map_err(|e| format!("Atomic save write failed: {e}"))?;

    let known_hashes = ae_scene::scene_component_registry().known_type_hashes();
    let reloaded = load_save_with_fallback(&slot_path, Some(&known_hashes))
        .map_err(|e| format!("Save slot reload failed: {e}"))?;
    let entities_captured = reloaded
        .cell_deltas
        .values()
        .map(|cell| cell.modified_entities.len())
        .sum();

    apply_runtime_save_snapshot(
        &mut engine.core.world,
        &reloaded,
        engine.sim.streaming.as_mut(),
    );
    let entities_after_reload = count_entities_with_guid(&engine.core.world);
    sync_physics_and_ui(engine);

    Ok(McpSaveSlotReport {
        slot_index,
        saved_path: slot_path.to_string_lossy().into_owned(),
        entities_captured,
        entities_after_reload,
        verified: entities_before == entities_after_reload && slot_path.is_file(),
    })
}

/// Switches [`EditorSession`] mode between `Edit` and `Play` using the shared dispatcher path.
///
/// # Errors
/// Returns an error string for invalid mode names.
pub fn set_engine_mode(engine: &mut EditorSession, mode: &str) -> Result<String, String> {
    let target = match mode {
        "Edit" => EngineMode::Edit,
        "Play" => EngineMode::Play,
        other => return Err(format!("Unsupported engine mode '{other}'")),
    };
    change_mode(engine, target);
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();
    Ok(format!("{:?}", engine.window.mode))
}

/// Feeds gameplay key presses/releases and look/scroll deltas directly into `core.input`.
///
/// # Errors
/// Never returns `Err` once validated; propagates unified Result signature cleanly.
pub fn inject_game_input(
    engine: &mut EditorSession,
    cmd: &McpGameInputCommand,
) -> Result<Value, String> {
    if cmd.clear {
        engine.core.input.clear_pressed_keys();
        engine.editor.viewport_camera_look_active = false;
    }
    for &key in &cmd.keys_pressed {
        engine
            .core
            .input
            .process_key_event(key, ElementState::Pressed);
    }
    for &key in &cmd.keys_released {
        engine
            .core
            .input
            .process_key_event(key, ElementState::Released);
    }
    for &btn in &cmd.mouse_buttons_pressed {
        let wbtn = to_winit_mcp_mouse_button(btn);
        engine
            .core
            .input
            .process_mouse_button_event(wbtn, ElementState::Pressed);
        if btn == McpMouseButton::Right && engine.window.mode == EngineMode::Edit {
            engine.editor.viewport_camera_look_active = true;
        }
    }
    for &btn in &cmd.mouse_buttons_released {
        let wbtn = to_winit_mcp_mouse_button(btn);
        engine
            .core
            .input
            .process_mouse_button_event(wbtn, ElementState::Released);
        if btn == McpMouseButton::Right {
            engine.editor.viewport_camera_look_active = false;
        }
    }
    if let Some([dx, dy]) = cmd.mouse_delta {
        engine.core.input.add_mouse_delta(dx, dy);
        if engine.window.mode == EngineMode::Edit && engine.editor.viewport_camera_look_active {
            crate::mcp_viewport_bridge::apply_edit_viewport_delta(engine, dx, dy);
        }
    }
    if let Some([sx, sy]) = cmd.scroll_delta {
        engine.core.input.process_mouse_wheel(sx, sy);
    }
    engine.window.window.request_redraw();

    Ok(json!({
        "keys_pressed_applied": cmd.keys_pressed.len(),
        "keys_released_applied": cmd.keys_released.len(),
        "mouse_buttons_pressed_applied": cmd.mouse_buttons_pressed.len(),
        "mouse_buttons_released_applied": cmd.mouse_buttons_released.len(),
        "look_active": engine.editor.viewport_camera_look_active,
        "mouse_delta": engine.core.input.mouse_delta(),
        "scroll_delta": engine.core.input.scroll_delta(),
        "move_forward": engine.core.input.get_axis("MoveForward"),
        "move_right": engine.core.input.get_axis("MoveRight"),
    }))
}

#[inline]
const fn to_winit_mcp_mouse_button(btn: McpMouseButton) -> winit::event::MouseButton {
    match btn {
        McpMouseButton::Left => winit::event::MouseButton::Left,
        McpMouseButton::Right => winit::event::MouseButton::Right,
        McpMouseButton::Middle => winit::event::MouseButton::Middle,
    }
}

/// Executes [`ae_export::run_export_pipeline`] synchronously from an MCP export specification.
///
/// # Errors
/// Returns an error string when target/compression options are unsupported or packaging fails.
pub fn run_project_export(
    engine: &mut EditorSession,
    spec: &McpExportRequestSpec,
) -> Result<Value, String> {
    let target = match spec.target.as_str() {
        "linux" => ExportTarget::LinuxX86_64,
        "windows" | "windows-gnu" => ExportTarget::WindowsX86_64Gnu,
        "windows-msvc" => ExportTarget::WindowsX86_64Msvc,
        "android" | "android-arm64" => ExportTarget::AndroidArm64,
        other => {
            return Err(format!(
                "Unsupported export target '{other}' (expected linux, windows-gnu, windows-msvc, android)"
            ));
        }
    };
    let compression = match spec.compression.as_str() {
        "lz4" | "fast" => CookCompressionProfile::FastLz4,
        "raw" | "none" => CookCompressionProfile::UncompressedRaw,
        other => {
            return Err(format!(
                "Unsupported compression '{other}' (expected lz4 or raw)"
            ));
        }
    };

    let explicit_worlds: Vec<PathBuf> = spec.selected_worlds.iter().map(PathBuf::from).collect();
    let selected_worlds = resolve_export_worlds(engine, explicit_worlds);
    let req = ExportRequest {
        project_root: PathBuf::from(&spec.project_root),
        selected_worlds,
        target,
        compression,
        output_dir: PathBuf::from(&spec.output_dir),
        build_binary: spec.build_binary,
        workspace_root: None,
        budget: None,
        build_profile: ae_export::ExportBuildProfile::Release,
        clean_before_build: false,
        app_metadata: ae_export::ExportAppMetadata::default(),
        android_signing: ae_export::AndroidSigningConfig::default(),
        android_signing_secrets: ae_export::AndroidSigningSecrets::default(),
    };

    let outcome =
        run_export_pipeline(&req, |_| {}).map_err(|e| format!("Project export failed: {e}"))?;

    Ok(json!({
        "output_dir": outcome.output_dir.to_string_lossy(),
        "pak_path": outcome.pak_path.to_string_lossy(),
        "executable_path": outcome.executable_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "worlds_packed": outcome.worlds_packed,
        "total_assets": outcome.summary.total_assets,
        "cache_hits": outcome.summary.cache_hits,
        "cooked_fresh": outcome.summary.cooked_fresh,
        "pak_bytes": outcome.summary.pak_bytes,
        "warnings": outcome.warnings,
    }))
}

fn count_entities_with_guid(world: &World) -> usize {
    world
        .iter()
        .filter(|entry| entry.has::<EntityGuid>())
        .count()
}

pub(crate) fn sync_physics_and_ui(engine: &mut EditorSession) {
    let is_2d = engine.render.is_2d();
    if is_2d {
        engine
            .sim
            .physics_2d
            .refresh_settings(&engine.core.resources);
        engine.sim.physics_sync_dirty = true;
        engine
            .sim
            .sync_dirty_physics(&mut engine.core.world, &mut engine.render);
    } else {
        engine
            .sim
            .sync_world_transforms_3d(&mut engine.core.world, &mut engine.render);
        engine.sim.physics_sync_dirty = false;
    }
    engine.ui.refresh_selection_panels();
    engine.ui.invalidate_all();
    engine.window.window.request_redraw();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    #[test]
    fn test_spawn_and_partial_component_merge_through_scene_registry() {
        let mut world = World::new();
        let registry = ae_scene::scene_component_registry();
        let mut ids = GuidGenerator::from_seed(42);

        let mut comps = Map::new();
        comps.insert("Velocity".to_string(), json!({ "vx": 3.5 }));
        let spec = McpSpawnEntitySpec {
            name: Some("Turret".to_string()),
            position: [10.0, 2.0, -5.0],
            components: comps,
            select: false,
        };

        let (ent, res) =
            spawn_entity_into_world(&mut world, registry, &mut ids, &spec).expect("spawn entity");
        assert_eq!(res.name.as_deref(), Some("Turret"));
        assert!(res.attached_components.contains(&"Velocity".to_string()));

        let pos = world.get_copied::<Position>(ent).expect("Position");
        assert_eq!([pos.x, pos.y, pos.z], [10.0, 2.0, -5.0]);

        // Merge update changes only `y` without resetting `x`/`z`
        let updated = apply_component_json_on_entity(
            &mut world,
            registry,
            ent,
            "Position",
            &json!({ "y": 99.0 }),
            true,
        )
        .expect("merge Position");
        assert_eq!(updated["x"], 10.0);
        assert_eq!(updated["y"], 99.0);
        assert_eq!(updated["z"], -5.0);
    }

    #[test]
    fn test_spawn_rejects_unknown_component_and_cleans_up_entity() {
        let mut world = World::new();
        let registry = ae_scene::scene_component_registry();
        let mut ids = GuidGenerator::from_seed(7);

        let mut comps = Map::new();
        comps.insert("NonExistentComponent".to_string(), json!({}));
        let spec = McpSpawnEntitySpec {
            name: Some("Broken".to_string()),
            position: [0.0, 0.0, 0.0],
            components: comps,
            select: false,
        };

        assert!(spawn_entity_into_world(&mut world, registry, &mut ids, &spec).is_err());
        assert_eq!(world.len(), 0);
    }

    #[test]
    fn test_save_slot_snapshot_roundtrip_and_non_existent_component_lookup() {
        let mut world = World::new();
        let registry = ae_scene::scene_component_registry();
        let mut ids = GuidGenerator::from_seed(99);
        let world_guid = ids.next_entity_guid();

        let (ent, _) = spawn_entity_into_world(
            &mut world,
            registry,
            &mut ids,
            &McpSpawnEntitySpec {
                name: Some("CheckpointTarget".to_string()),
                position: [12.5, 3.0, -7.25],
                components: Map::new(),
                select: false,
            },
        )
        .expect("spawn checkpoint entity");

        let meta = SaveSlotMetadata {
            slot_index: 4,
            world_guid,
            timestamp_unix: 1_700_000_000,
            play_time_secs: 42,
            label: "MCP Test".to_string(),
        };
        let snapshot =
            capture_runtime_save_snapshot(&world, meta, ae_scene::DEFAULT_WORLD_CELL_SIZE);
        let tmp_dir = std::env::temp_dir().join("ae_mcp_bridge_save_slot_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let slot_path = save_slot_path(&tmp_dir, 4);
        atomic_write_save(&slot_path, &snapshot).expect("atomic save write");

        // Mutate position in-memory before reloading save snapshot
        let _ = world.insert_one(ent, Position::new(0.0, 0.0, 0.0));
        let hashes = registry.known_type_hashes();
        let reloaded = load_save_with_fallback(&slot_path, Some(&hashes)).expect("reload save");
        apply_runtime_save_snapshot(&mut world, &reloaded, None);

        let restored = world.get_copied::<Position>(ent).expect("restored pos");
        assert_eq!([restored.x, restored.y, restored.z], [12.5, 3.0, -7.25]);
        assert!(find_component_handler(registry, "DoesNotExist").is_err());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
