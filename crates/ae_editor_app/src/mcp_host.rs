// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bridges [`ae_mcp::McpHost`] to [`EditorSession`] without introducing upward dependencies.

use crate::events::InputArbiter;
use crate::session::EditorSession;
use ae_mcp::{
    McpCameraState, McpCameraUpdate, McpEntityInfo, McpExportRequestSpec, McpFloatingWindow,
    McpGameInputCommand, McpGizmoSpec, McpGpuHandles, McpHealthSnapshot, McpHost, McpLogEntry,
    McpSaveSlotReport, McpSpawnEntitySpec, McpSpawnResult,
};
use irisui::core::{Rect, UiEvent};
use irisui::workbench::{UiDumpFilter, UiInspectionSummary, UiTreeDump};
use serde_json::{Map, Value, json};
use std::sync::atomic::Ordering;
use winit::event::ElementState;
use winit::keyboard::KeyCode as WinitKeyCode;

impl McpHost for EditorSession {
    fn health_snapshot(&self) -> McpHealthSnapshot {
        let win_size = self.render.render_state.size;
        McpHealthSnapshot {
            physical_size: (win_size.width, win_size.height),
            scale_factor: self.ui.scale_factor(),
            mode: format!("{:?}", self.window.mode),
            selected_entity_bits: self.editor.primary_selected().map(|e| e.to_bits().get()),
            wants_keyboard_input: self.ui.wants_keyboard_input(),
            camera: crate::mcp_viewport_bridge::capture_camera_state(
                &self.render.camera,
                self.editor.viewport_camera_look_active,
            ),
        }
    }

    fn ui_inspection_summary(&self) -> UiInspectionSummary {
        self.ui.ui_inspection_summary()
    }

    fn inspect_ui_nodes(&self, filter: &UiDumpFilter<'_>) -> UiTreeDump {
        self.ui.inspect_ui_nodes(filter)
    }

    fn resolve_tag_rect(&self, tag: u64) -> Option<Rect> {
        self.ui.resolve_tag_rect(tag)
    }

    fn resolve_widget_rect(&self, name: &str, index: usize) -> Option<Rect> {
        self.ui.resolve_widget_rect(name, index)
    }

    fn floating_windows(&self) -> Vec<McpFloatingWindow> {
        self.ui
            .dock_state()
            .floating_windows
            .iter()
            .map(|w| McpFloatingWindow {
                id: w.id,
                title: w.title.clone(),
                rect: w.rect,
                content_rect: w.default_content_rect(),
            })
            .collect()
    }

    fn logical_screen_size(&self) -> Option<[f32; 2]> {
        self.ui.logical_screen_size()
    }

    fn dispatch_ui_event(&mut self, event: &UiEvent) -> bool {
        InputArbiter::dispatch_ui_event(self, event)
    }

    fn inject_shortcut_key(&mut self, key: WinitKeyCode, pressed: bool) {
        let state = if pressed {
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        self.core.input.process_key_event(key, state);
    }

    fn invalidate_ui(&mut self, mark_all: bool) {
        if mark_all {
            self.ui.invalidate_all();
        }
        self.window.window.request_redraw();
    }

    fn request_redraw(&self) {
        self.window.window.request_redraw();
    }

    fn gpu_handles(&self) -> McpGpuHandles<'_> {
        McpGpuHandles {
            device: &self.render.render_state.device,
            queue: &self.render.render_state.queue,
            format: self.render.render_state.config.format,
            physical_size: (
                self.render.render_state.size.width,
                self.render.render_state.size.height,
            ),
        }
    }

    fn render_ui_to_view(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        physical_size: (u32, u32),
        scale_factor: f32,
    ) {
        self.ui.render_offscreen_snapshot(
            &self.render.render_state.device,
            &self.render.render_state.queue,
            encoder,
            target_view,
            physical_size,
            scale_factor,
        );
    }

    fn list_entities(&self) -> (Option<u64>, Vec<McpEntityInfo>) {
        let entities = self
            .core
            .world
            .iter()
            .map(|entity| McpEntityInfo {
                id_bits: entity.entity().to_bits().get(),
                name: entity.get_cloned::<ae_plugin_api::Name>().map(|n| n.0),
            })
            .collect();
        (
            self.editor.primary_selected().map(|e| e.to_bits().get()),
            entities,
        )
    }

    fn select_entity(&mut self, id_bits: Option<u64>, name: Option<&str>) -> Result<u64, String> {
        let entity = resolve_ecs_entity(self, id_bits, name)?;
        self.editor.select_single(Some(entity));
        self.ui.refresh_selection_panels();
        self.window.window.request_redraw();
        Ok(entity.to_bits().get())
    }

    fn inspect_entity(
        &self,
        id_bits: Option<u64>,
        name: Option<&str>,
    ) -> Result<(u64, Map<String, Value>), String> {
        let entity = resolve_ecs_entity(self, id_bits, name)?;
        Ok((
            entity.to_bits().get(),
            inspect_world_entity_components(&self.core.world, entity),
        ))
    }

    fn recent_logs(
        &self,
        limit: usize,
        level: Option<&str>,
    ) -> Result<(u64, Vec<McpLogEntry>), String> {
        let total_count = ae_editor::editor_logger::LOGGER
            .log_count
            .load(Ordering::Relaxed);
        let Ok(logs) = ae_editor::editor_logger::LOGGER.logs.try_lock() else {
            return Err("Logger buffer temporarily contended".to_string());
        };

        let mut entries: Vec<McpLogEntry> = logs
            .iter()
            .rev()
            .filter(|e| level.is_none_or(|lvl| format!("{}", e.level).eq_ignore_ascii_case(lvl)))
            .take(limit)
            .map(|e| McpLogEntry {
                timestamp: e.timestamp.clone(),
                level: format!("{}", e.level),
                target: e.target.clone(),
                message: e.msg.clone(),
            })
            .collect();
        entries.reverse();
        Ok((total_count, entries))
    }

    fn spawn_entity(&mut self, spec: &McpSpawnEntitySpec) -> Result<McpSpawnResult, String> {
        crate::mcp_world_bridge::spawn_entity(self, spec)
    }

    fn batch_spawn_entities(
        &mut self,
        specs: &[McpSpawnEntitySpec],
    ) -> Result<Vec<McpSpawnResult>, String> {
        crate::mcp_world_bridge::batch_spawn_entities(self, specs)
    }

    fn set_entity_component(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        component_type: &str,
        fields: &Value,
        merge: bool,
    ) -> Result<(u64, Value), String> {
        let entity = resolve_ecs_entity(self, id_bits, name)?;
        crate::mcp_world_bridge::set_entity_component(self, entity, component_type, fields, merge)
    }

    fn remove_entity_component(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        component_type: &str,
    ) -> Result<(u64, bool), String> {
        let entity = resolve_ecs_entity(self, id_bits, name)?;
        crate::mcp_world_bridge::remove_entity_component(self, entity, component_type)
    }

    fn despawn_entity(&mut self, id_bits: Option<u64>, name: Option<&str>) -> Result<u64, String> {
        let entity = resolve_ecs_entity(self, id_bits, name)?;
        crate::mcp_world_bridge::despawn_entity(self, entity)
    }

    fn save_world_to_path(&mut self, path: Option<&str>) -> Result<Value, String> {
        crate::mcp_world_bridge::save_world_to_path(self, path)
    }

    fn load_world_from_path(&mut self, path: &str) -> Result<Value, String> {
        crate::mcp_world_bridge::load_world_from_path(self, path)
    }

    fn test_save_slot_roundtrip(
        &mut self,
        slot_index: u16,
        label: &str,
    ) -> Result<McpSaveSlotReport, String> {
        crate::mcp_world_bridge::test_save_slot_roundtrip(self, slot_index, label)
    }

    fn set_engine_mode(&mut self, mode: &str) -> Result<String, String> {
        crate::mcp_world_bridge::set_engine_mode(self, mode)
    }

    fn inject_game_input(&mut self, cmd: &McpGameInputCommand) -> Result<Value, String> {
        crate::mcp_world_bridge::inject_game_input(self, cmd)
    }

    fn run_project_export(&mut self, spec: &McpExportRequestSpec) -> Result<Value, String> {
        crate::mcp_world_bridge::run_project_export(self, spec)
    }

    fn camera_state(&self) -> McpCameraState {
        crate::mcp_viewport_bridge::capture_camera_state(
            &self.render.camera,
            self.editor.viewport_camera_look_active,
        )
    }

    fn set_camera_state(&mut self, spec: &McpCameraUpdate) -> Result<McpCameraState, String> {
        crate::mcp_viewport_bridge::set_session_camera(self, spec)
    }

    fn focus_camera(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        point: Option<[f32; 3]>,
        distance: f32,
    ) -> Result<McpCameraState, String> {
        let target_entity = if id_bits.is_some() || name.is_some() {
            Some(resolve_ecs_entity(self, id_bits, name)?)
        } else {
            self.editor.primary_selected()
        };
        crate::mcp_viewport_bridge::focus_session_camera(self, target_entity, point, distance)
    }

    fn reparent_entity(
        &mut self,
        child_bits: Option<u64>,
        child_name: Option<&str>,
        parent_bits: Option<u64>,
        parent_name: Option<&str>,
        clear_parent: bool,
    ) -> Result<Value, String> {
        let child = resolve_ecs_entity(self, child_bits, child_name)?;
        let parent = if clear_parent {
            None
        } else {
            Some(resolve_ecs_entity(self, parent_bits, parent_name)?)
        };
        crate::mcp_viewport_bridge::reparent_session_entity(self, child, parent, clear_parent)
    }

    fn configure_viewport(&mut self, spec: &McpGizmoSpec) -> Result<Value, String> {
        crate::mcp_viewport_bridge::configure_session_viewport(self, spec)
    }

    fn list_project_assets(
        &self,
        kind_filter: Option<&str>,
        folder: Option<&str>,
    ) -> Result<Value, String> {
        crate::mcp_viewport_bridge::list_session_assets(self, kind_filter, folder)
    }

    fn spawn_asset_at(
        &mut self,
        path: &str,
        position: [f32; 3],
        name: Option<&str>,
    ) -> Result<McpSpawnResult, String> {
        crate::mcp_viewport_bridge::spawn_session_asset(self, path, position, name)
    }
}

pub(crate) fn resolve_ecs_entity(
    session: &EditorSession,
    target_bits: Option<u64>,
    target_name: Option<&str>,
) -> Result<ae_ecs::Entity, String> {
    if target_bits.is_none() && target_name.is_none() {
        return session.editor.primary_selected().ok_or_else(|| {
            "No entity selected and neither 'id_bits' nor 'name' given".to_string()
        });
    }

    for entity in session.core.world.iter() {
        let id = entity.entity();
        if target_bits.is_some_and(|b| b == id.to_bits().get()) {
            return Ok(id);
        }
        if let Some(wanted) = target_name
            && entity.inspect::<ae_plugin_api::Name, _>(|n| n.0 == wanted) == Some(true)
        {
            return Ok(id);
        }
    }

    Err("No matching entity found in ECS world".to_string())
}

/// Captures JSON debug representations for all registered components present on `entity`.
pub(crate) fn inspect_world_entity_components(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
) -> Map<String, Value> {
    let registry = ae_scene::scene_component_registry();
    let mut components = Map::new();
    for handler in registry.handlers() {
        if let Some(json_str) = handler.capture_debug_json(world, entity) {
            let parsed =
                serde_json::from_str::<Value>(&json_str).unwrap_or_else(|_| json!(json_str));
            components.insert(handler.type_name().to_string(), parsed);
        }
    }
    components
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_play_session_restore_duplicate_and_inspect_preserve_audio_and_animation() {
        let mut world = ae_ecs::World::new();
        let camera = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 2.0, 5.0),
            yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Perspective,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
        };
        let probe_guid =
            ae_plugin_api::EntityGuid::from_raw(0xf4a1_b2c3_d4e5_f607_1122_3344_5566_7789);
        let player = world.spawn((
            probe_guid,
            ae_plugin_api::Name("Player_Nexus".to_string()),
            ae_plugin_api::Position::default(),
            ae_audio::AudioListener,
            ae_audio::AudioSource {
                sound_path: "assets/audio/test.wav".to_string(),
                volume: 0.75,
                is_playing: false,
                ..Default::default()
            },
        ));

        // 1. Inspect must report AudioListener, AudioSource, and exact lossless EntityGuid UUID
        let inspected = inspect_world_entity_components(&world, player);
        assert!(inspected.contains_key("AudioListener"));
        assert!(inspected.contains_key("AudioSource"));
        assert_eq!(
            inspected.get("EntityGuid"),
            Some(&json!(probe_guid.to_string()))
        );
        let registry = ae_scene::scene_component_registry();
        let guid_handler = registry
            .get_by_name("EntityGuid")
            .expect("EntityGuid handler");
        let encoded_guid = guid_handler
            .transcode_json_to_binary(&inspected["EntityGuid"].to_string())
            .expect("transcode UUID string EntityGuid");
        let _ = world.insert_one(player, ae_plugin_api::EntityGuid::NIL);
        guid_handler
            .apply(&mut world, player, &encoded_guid)
            .expect("apply transcoded EntityGuid");
        assert_eq!(
            world.get_copied::<ae_plugin_api::EntityGuid>(player).ok(),
            Some(probe_guid)
        );

        // 2. Play session backup -> destroy & mutate in Play -> restore back to Edit
        let mut editor = ae_editor::editor_state::EditorState::default()
            .with_component_registry(ae_scene::scene_component_registry());
        let observer = world.spawn((
            ae_plugin_api::Name("Transient_Observer".to_string()),
            ae_plugin_api::Position::default(),
        ));
        let mut cam = camera;
        ae_editor::actions::begin_play_session(
            &mut editor,
            &world,
            &cam,
            ae_editor::editor_state::PlaySessionBackupMeta {
                dimension_is_2d: false,
                active_world_guid: ae_plugin_api::EntityGuid::from_raw(1),
                active_scene_path: None,
                saved_world_dir: None,
                cell_size: ae_scene::DEFAULT_WORLD_CELL_SIZE,
                environment: ae_plugin_api::SceneEnvironmentSettings::default(),
            },
        );

        let _ = world.despawn(player);
        let _ = world.insert_one(observer, ae_audio::AudioListener);
        let _ = ae_editor::actions::end_play_session(&mut editor, &mut world, &mut cam);
        assert!(
            !world.has::<ae_audio::AudioListener>(observer),
            "Play-added transient AudioListener must be stripped on Play -> Edit restore"
        );

        let restored = world
            .iter()
            .find(|e| e.inspect::<ae_plugin_api::Name, _>(|n| n.0 == "Player_Nexus") == Some(true))
            .expect("restored entity")
            .entity();
        assert!(world.has::<ae_audio::AudioListener>(restored));
        assert_eq!(
            world
                .inspect::<ae_audio::AudioSource, _>(restored, |s| s.volume)
                .ok(),
            Some(0.75)
        );

        // 3. Delete -> Undo and Duplicate must also preserve AudioListener / AudioSource
        editor.select_single(Some(restored));
        ae_editor::actions::delete_selected(&mut world, &mut editor);
        ae_editor::history::undo(&mut editor, &mut world);
        let undone = world
            .iter()
            .find(|e| e.inspect::<ae_plugin_api::Name, _>(|n| n.0 == "Player_Nexus") == Some(true))
            .expect("respawned entity after undo")
            .entity();
        assert!(world.has::<ae_audio::AudioListener>(undone));
        assert!(world.has::<ae_audio::AudioSource>(undone));

        editor.select_single(Some(undone));
        ae_editor::actions::duplicate_selected(&mut world, &mut editor);
        let dup = editor.primary_selected().expect("duplicated entity");
        assert_ne!(dup, undone);
        assert!(world.has::<ae_audio::AudioListener>(dup));
        assert!(world.has::<ae_audio::AudioSource>(dup));
    }
}
