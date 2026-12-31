// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
#![deny(clippy::unwrap_used)]

use crate::undo_redo::{Command, EntitySnapshot};
use ae_ecs::Entity;
use std::collections::{HashMap, HashSet};

/// Action payload sent from async native file dialog threads to the main editor loop.
pub enum SceneDialogAction {
    /// Save the active scene to the selected file path.
    SaveTo(std::path::PathBuf),
    /// Load a scene from the selected file path.
    LoadFrom(std::path::PathBuf),
}

/// Configurable editor parameters exposed in the Preferences panel.
///
/// Controls camera movement speeds, mouse sensitivity, undo history depth,
/// and the physics fixed update frequency (physics_hz).
/// These values can be modified at runtime.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct EditorConfig {
    pub camera_base_speed: f32,
    pub camera_shift_multiplier: f32,
    pub camera_scroll_speed: f32,
    pub mouse_sensitivity: f32,
    pub max_undo_history: usize,
    /// The physics simulation fixed update step frequency in Hertz (Hz).
    pub physics_hz: f32,
    /// Whether periodic background Edit-mode auto-save snapshots are enabled.
    pub autosave_enabled: bool,
    /// Seconds of Edit-mode activity between periodic auto-save snapshots (`>= 10.0`).
    pub autosave_interval_secs: f32,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            camera_base_speed: 5.0,
            camera_shift_multiplier: 5.0,
            camera_scroll_speed: 1.5,
            mouse_sensitivity: 0.005,
            max_undo_history: 100,
            physics_hz: 120.0,
            autosave_enabled: true,
            autosave_interval_secs: 300.0,
        }
    }
}

impl EditorConfig {
    /// Converts editor camera preferences into an [`ae_camera_controller::EditorCameraConfig`].
    #[must_use]
    pub fn camera_config(&self) -> ae_camera_controller::EditorCameraConfig {
        ae_camera_controller::EditorCameraConfig {
            base_speed: self.camera_base_speed,
            shift_multiplier: self.camera_shift_multiplier,
            scroll_speed: self.camera_scroll_speed,
            mouse_sensitivity: self.mouse_sensitivity,
        }
    }
}

/// Pure CPU metadata captured alongside [`EditorState::scene_backup`] on Play entry so
/// returning to Edit mode restores dimension mode, world GUID, active scene path, and streaming
/// world directory consistently even after cross-dimension (`2D <-> 3D`) runtime scene switches.
///
/// GPU asset refcount pins live alongside `EditorSession` (via `ae_scene::StagingAssetPins`) to
/// keep `ae_editor` strictly WGPU-free.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySessionBackupMeta {
    /// Dimension mode active immediately before entering Play mode.
    pub dimension_is_2d: bool,
    /// Active `.aeworld` persistent GUID before entering Play mode.
    pub active_world_guid: ae_plugin_api::EntityGuid,
    /// Active scene manifest path before entering Play mode.
    pub active_scene_path: Option<std::path::PathBuf>,
    /// Active partitioned world directory before entering Play mode.
    pub saved_world_dir: Option<std::path::PathBuf>,
    /// Spatial partition cell size active immediately before entering Play mode.
    pub cell_size: f32,
    /// Atmosphere, lighting, fog, post-process, and gravity snapshot active before Play mode.
    pub environment: ae_plugin_api::SceneEnvironmentSettings,
}

/// Aeon Engine — Editor State
///
/// Isolates all logic and state specific to the level editor interface:
/// selection, dragging state, interaction flags, multi-selection snapshots,
/// scene backup for Play→Edit restore, and configurable preferences.
pub struct EditorState {
    /// Whether the viewport owns an active right-mouse camera look or orthographic pan gesture.
    pub viewport_camera_look_active: bool,
    /// Whether the viewport owns an active Hand-tool left-drag or middle-mouse camera pan gesture.
    pub viewport_camera_pan_active: bool,
    /// Whether the user is currently interacting with a transform gizmo.
    pub gizmo_dragging: bool,
    /// When `true`, an active `LineRenderer` viewport edit mode suppresses entity-level `Delete`.
    pub line_edit_active: bool,
    /// Snapshots of entity properties captured before a manipulation begins for multi-select.
    pub current_edit_snapshots: HashMap<Entity, EntitySnapshot>,
    /// O(1) Quick lookup for selected entities to avoid O(N*M) during extraction.
    pub selected_entities_set: HashSet<Entity>,
    /// A full scene backup used to restore state when exiting Play Mode.
    pub scene_backup: HashMap<Entity, EntitySnapshot>,
    /// Camera backup to restore editor camera transform when exiting Play Mode.
    pub camera_backup: Option<ae_camera::Camera>,
    /// Pure CPU scene/dimension metadata captured on Play entry and restored on Play exit.
    pub play_backup_meta: Option<PlaySessionBackupMeta>,
    /// Multi-selection: list of selected entities.
    pub selected_entities: Vec<Entity>,
    /// Anchor entity preserved across consecutive `Shift+Click` range selections.
    pub selection_anchor: Option<Entity>,
    /// Store original positions for multi-selection drag.
    pub multi_start_positions: HashMap<Entity, cgmath::Vector3<f32>>,
    /// Store original scales for multi-selection drag.
    pub multi_start_scales: HashMap<Entity, cgmath::Vector3<f32>>,
    /// Store original rotations for multi-selection drag.
    pub multi_start_rotations: HashMap<Entity, cgmath::Quaternion<f32>>,
    /// Whether hot reloading / live editor updates are enabled.
    pub enable_live_editor_updates: bool,
    /// Configurable settings for the editor (e.g. camera speeds).
    pub config: EditorConfig,
    /// The undo command history stack.
    pub undo_stack: Vec<Command>,
    /// The redo command history stack.
    pub redo_stack: Vec<Command>,
    /// Snapping settings.
    pub snapping: crate::snapping::SnapSettings,
    /// Clipboard buffer for Ctrl+C / Ctrl+V entity copy & paste.
    pub clipboard: Vec<EntitySnapshot>,
    /// Signal flag indicating F2 was pressed to focus inline entity name renaming.
    pub focus_rename: bool,
    /// Currently loaded/saved scene file path for quick Ctrl+S saving.
    pub active_scene_path: Option<std::path::PathBuf>,
    /// Most-recently-used scene history shown under `File -> Open Recent Scene`.
    pub recent_scenes: crate::recent_scenes::RecentScenesState,
    /// Whether the editor is currently running in 2D mode.
    pub is_2d: bool,
    /// Monotonic transaction revision counter incremented on every undo/redo or command execution.
    pub history_revision: u64,
    /// Whether viewport wireframe overlay mode is enabled.
    pub wireframe_enabled: bool,
    /// Whether all scene collider wireframes are drawn in Edit mode (`false` draws selected only).
    pub show_all_colliders: bool,
    /// Whether the infinite world grid overlay is enabled in 3D Edit mode.
    pub grid_enabled: bool,
    /// Active viewport transform gizmo manipulation tool.
    pub gizmo_mode: ae_gizmos::GizmoMode,
    /// Active transform gizmo coordinate space (`Local` vs `World`).
    pub gizmo_space: ae_gizmos::GizmoSpace,
    /// Whether background asset/scene loading progress feedback is active.
    pub is_loading_assets: bool,
    /// Pending save-scene trigger flag consumed by the main application loop.
    pub should_save_scene: bool,
    /// Pending load-scene trigger flag consumed by the main application loop.
    pub should_load_scene: bool,
    /// Explicit destination path queued by Save As file dialog.
    pub pending_save_path: Option<std::path::PathBuf>,
    /// Explicit source path queued by Open Scene file dialog.
    pub pending_load_path: Option<std::path::PathBuf>,
    /// Application exit trigger raised by File -> Exit or titlebar close actions.
    pub should_exit: bool,
    /// Non-blocking receivers polling async native scene open/save file dialog completions.
    pub scene_dialog_receivers: Vec<std::sync::mpsc::Receiver<SceneDialogAction>>,
    /// Authoritative component registry used for snapshots, Play/Edit backups, duplication, and Undo/Redo.
    pub component_registry: &'static ae_ecs::ComponentRegistry,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            viewport_camera_look_active: false,
            viewport_camera_pan_active: false,
            gizmo_dragging: false,
            line_edit_active: false,
            current_edit_snapshots: HashMap::new(),
            selected_entities_set: HashSet::new(),
            scene_backup: HashMap::new(),
            camera_backup: None,
            play_backup_meta: None,
            selected_entities: Vec::new(),
            selection_anchor: None,
            multi_start_positions: HashMap::new(),
            multi_start_scales: HashMap::new(),
            multi_start_rotations: HashMap::new(),
            enable_live_editor_updates: false,
            config: EditorConfig::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            snapping: crate::snapping::SnapSettings::default(),
            clipboard: Vec::new(),
            focus_rename: false,
            active_scene_path: None,
            recent_scenes: crate::recent_scenes::RecentScenesState::default(),
            is_2d: false,
            history_revision: 0,
            wireframe_enabled: false,
            show_all_colliders: false,
            grid_enabled: true,
            gizmo_mode: ae_gizmos::GizmoMode::Select,
            gizmo_space: ae_gizmos::GizmoSpace::Local,
            is_loading_assets: false,
            should_save_scene: false,
            should_load_scene: false,
            pending_save_path: None,
            pending_load_path: None,
            should_exit: false,
            scene_dialog_receivers: Vec::new(),
            component_registry: ae_plugin_api::engine_component_registry(),
        }
    }
}

impl EditorState {
    /// Overrides the [`ComponentRegistry`] used across Play/Edit backups, snapshots, and undo/redo.
    #[must_use]
    pub const fn with_component_registry(
        mut self,
        registry: &'static ae_ecs::ComponentRegistry,
    ) -> Self {
        self.component_registry = registry;
        self
    }

    /// Polls asynchronous native scene open/save dialog receivers and applies pending triggers.
    pub fn poll_scene_dialogs(&mut self) {
        if self.scene_dialog_receivers.is_empty() {
            return;
        }
        std::mem::take(&mut self.scene_dialog_receivers)
            .into_iter()
            .for_each(|rx| match rx.try_recv() {
                Ok(SceneDialogAction::SaveTo(path)) => {
                    self.pending_save_path = Some(path);
                    self.should_save_scene = true;
                }
                Ok(SceneDialogAction::LoadFrom(path)) => {
                    self.pending_load_path = Some(path);
                    self.should_load_scene = true;
                    self.is_loading_assets = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.scene_dialog_receivers.push(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            });
    }

    /// Returns the primary selected entity, if any.
    #[inline]
    #[must_use]
    pub fn primary_selected(&self) -> Option<Entity> {
        self.selected_entities.first().copied()
    }

    /// Returns `true` when `entity` is currently selected in O(1) time.
    #[inline]
    #[must_use]
    pub fn is_selected(&self, entity: Entity) -> bool {
        self.selected_entities_set.contains(&entity)
    }

    /// Replaces the active editor selection with a single optional entity.
    pub fn select_single(&mut self, entity: Option<Entity>) {
        self.selected_entities.clear();
        self.selected_entities_set.clear();
        self.selection_anchor = entity;
        if let Some(ent) = entity {
            self.selected_entities.push(ent);
            self.selected_entities_set.insert(ent);
        }
    }

    /// Toggles `entity` membership inside the multi-selection list and O(1) lookup set.
    pub fn toggle_select(&mut self, entity: Entity) {
        if self.selected_entities_set.remove(&entity) {
            self.selected_entities.retain(|&e| e != entity);
            if self.selection_anchor == Some(entity) {
                self.selection_anchor = self.selected_entities.last().copied();
            }
        } else {
            self.selected_entities_set.insert(entity);
            self.selected_entities.push(entity);
            self.selection_anchor = Some(entity);
        }
    }

    /// Selects the inclusive slice between the active anchor and `target` within `ordered`.
    ///
    /// Preserves [`Self::selection_anchor`] across consecutive range selections so extending or
    /// shrinking a `Shift+Click` span behaves consistently. Returns safely without mutating the
    /// selection when `target` is absent from `ordered`.
    pub fn select_range(&mut self, ordered: &[Entity], target: Entity) {
        let Some(target_idx) = ordered.iter().position(|&e| e == target) else {
            return;
        };
        let anchor_opt = self
            .selection_anchor
            .filter(|a| ordered.contains(a))
            .or_else(|| {
                self.selected_entities
                    .iter()
                    .rev()
                    .copied()
                    .find(|a| ordered.contains(a))
            });
        let Some(anchor) = anchor_opt else {
            self.select_single(Some(target));
            return;
        };
        let Some(anchor_idx) = ordered.iter().position(|&e| e == anchor) else {
            self.select_single(Some(target));
            return;
        };
        let (lo, hi) = if anchor_idx <= target_idx {
            (anchor_idx, target_idx)
        } else {
            (target_idx, anchor_idx)
        };
        self.selected_entities.clear();
        self.selected_entities_set.clear();
        for &ent in &ordered[lo..=hi] {
            if self.selected_entities_set.insert(ent) {
                self.selected_entities.push(ent);
            }
        }
        self.selection_anchor = Some(anchor);
    }

    /// Replaces the active selection with a deduplicated slice of entities.
    pub fn set_selection(&mut self, entities: &[Entity]) {
        self.selected_entities.clear();
        self.selected_entities_set.clear();
        for &ent in entities {
            if self.selected_entities_set.insert(ent) {
                self.selected_entities.push(ent);
            }
        }
        self.selection_anchor = self.selected_entities.last().copied();
    }

    /// Remaps an entity handle inside both `selected_entities` and `selected_entities_set`.
    pub fn remap_selection_entity(&mut self, old_id: Entity, new_id: Entity) {
        if self.selected_entities_set.remove(&old_id) {
            self.selected_entities_set.insert(new_id);
        }
        if self.selection_anchor == Some(old_id) {
            self.selection_anchor = Some(new_id);
        }
        for ent in &mut self.selected_entities {
            if *ent == old_id {
                *ent = new_id;
            }
        }
    }
    /// Backs up all entity snapshots in the ECS World before entering Play Mode.
    pub fn backup_scene(&mut self, world: &ae_ecs::World) {
        self.scene_backup.clear();
        for entity in world.iter().map(|e| e.entity()) {
            let snapshot =
                EntitySnapshot::capture_with_registry(world, entity, self.component_registry);
            self.scene_backup.insert(entity, snapshot);
        }
    }

    /// Restores all backed-up entity snapshots when returning from Play Mode to Edit Mode.
    ///
    /// Preserves original scene entity states, including user-configured initial velocities and
    /// extended scene components (`AnimationPlayer`, `Skeleton`, `AudioSource`, `AudioListener`),
    /// while cleanly removing transient components or entities added during gameplay.
    pub fn restore_scene(&self, world: &mut ae_ecs::World) {
        // Despawn temporary entities spawned during gameplay that were not in the scene backup
        let current_entities: Vec<ae_ecs::Entity> = world.iter().map(|e| e.entity()).collect();
        for entity in current_entities {
            if !self.scene_backup.contains_key(&entity) {
                let _ = world.despawn(entity);
            }
        }

        // Restore existing entities to pre-play snapshot state and track `old_id -> new_id`
        // remaps for entities re-spawned after a full Play-mode world wipe.
        let mut entity_remap: HashMap<Entity, Entity> = HashMap::new();
        for (entity, snapshot) in &self.scene_backup {
            if world.contains(*entity) {
                snapshot.apply_with_registry(world, *entity, self.component_registry);
                for handler in self.component_registry.handlers() {
                    let type_name = handler.type_name();
                    if matches!(type_name, "TransformDirty" | "GlobalTransform") {
                        continue;
                    }
                    if handler.has_component(world, *entity) && !snapshot.has_type_name(type_name) {
                        handler.remove_component(world, *entity);
                    }
                }
                let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                let _ = world.remove_one::<ae_plugin_api::GlobalTransform>(*entity);
            } else {
                // Re-spawn entities that were despawned during play mode
                let new_ent = snapshot.spawn_with_registry(world, self.component_registry);
                let _ = world.insert_one(new_ent, ae_plugin_api::TransformDirty);
                let _ = world.remove_one::<ae_plugin_api::GlobalTransform>(new_ent);
                entity_remap.insert(*entity, new_ent);
            }
        }
        if !entity_remap.is_empty() {
            let all_entities: Vec<Entity> = world.iter().map(|e| e.entity()).collect();
            for ent in all_entities {
                if let Ok(parent) = world.get_copied::<ae_plugin_api::Parent>(ent)
                    && let Some(&mapped) = entity_remap.get(&parent.0)
                {
                    let _ = world.insert_one(ent, ae_plugin_api::Parent(mapped));
                }
                if let Ok(children) = world.get_mut::<ae_plugin_api::Children>(ent) {
                    for child in &mut children.0 {
                        if let Some(&mapped) = entity_remap.get(child) {
                            *child = mapped;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{Position, Velocity};

    #[test]
    fn test_editor_scene_backup_and_restore() {
        let mut world = ae_ecs::World::new();
        let e1 = world.spawn((
            Position {
                x: 10.0,
                y: 5.0,
                z: -2.0,
            },
            Velocity {
                x: 1.5,
                y: 2.0,
                z: -3.0,
            },
        ));
        let e2 = world.spawn((Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },));

        let mut editor = EditorState::default();
        editor.backup_scene(&world);

        // Simulate gameplay mutations
        if let Ok(pos) = world.get_mut::<Position>(e1) {
            pos.x = 999.0;
            pos.y = -500.0;
        }
        if let Ok(vel) = world.get_mut::<Velocity>(e1) {
            vel.x = 100.0;
            vel.y = -50.0;
            vel.z = 200.0;
        }
        // Despawn e2 in gameplay
        world
            .despawn(e2)
            .expect("Despawn e2 entity must succeed in test");
        // Spawn temporary gameplay bullet
        let _temp = world.spawn((Position {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },));

        // Restore scene
        editor.restore_scene(&mut world);

        // e1 position restored
        let pos1 = world
            .get_copied::<Position>(e1)
            .expect("e1 Position must exist after scene restore");
        assert_eq!(pos1.x, 10.0);
        assert_eq!(pos1.y, 5.0);
        assert_eq!(pos1.z, -2.0);

        // e1 velocity restored to initial backup value (not zeroed out)
        let vel1 = world
            .get_copied::<Velocity>(e1)
            .expect("e1 Velocity must exist after scene restore");
        assert_eq!(vel1.x, 1.5);
        assert_eq!(vel1.y, 2.0);
        assert_eq!(vel1.z, -3.0);

        // Temporary bullet despawned and e2 re-spawned (total 2 entities)
        assert_eq!(world.iter().count(), 2);
    }

    #[test]
    fn test_editor_select_range_and_anchor_preservation() {
        let mut world = ae_ecs::World::new();
        let entities: Vec<Entity> = (0..5).map(|_| world.spawn(())).collect();
        let mut editor = EditorState::default();

        // Empty ordered list leaves selection unchanged.
        editor.select_single(Some(entities[1]));
        editor.select_range(&[], entities[3]);
        assert_eq!(editor.selected_entities, vec![entities[1]]);

        // Missing target leaves selection unchanged.
        let outside = world.spawn(());
        editor.select_range(&entities, outside);
        assert_eq!(editor.selected_entities, vec![entities[1]]);

        // Forward range 1..=3 preserves anchor = entities[1].
        editor.select_range(&entities, entities[3]);
        assert_eq!(
            editor.selected_entities,
            vec![entities[1], entities[2], entities[3]]
        );
        assert_eq!(editor.selection_anchor, Some(entities[1]));

        // Reverse range from preserved anchor 1 down to 0 selects 0..=1.
        editor.select_range(&entities, entities[0]);
        assert_eq!(editor.selected_entities, vec![entities[0], entities[1]]);
        assert_eq!(editor.selection_anchor, Some(entities[1]));

        // No prior anchor falls back to single-selecting target inside ordered list.
        editor.select_single(None);
        editor.select_range(&entities, entities[2]);
        assert_eq!(editor.selected_entities, vec![entities[2]]);
        assert_eq!(editor.selection_anchor, Some(entities[2]));

        // Ctrl-style toggle removes entities[2] and leaves anchor clear.
        editor.toggle_select(entities[2]);
        assert!(editor.selected_entities.is_empty());
        assert_eq!(editor.selection_anchor, None);

        // Deduplicates repeated entries inside ordered slices.
        editor.select_single(Some(entities[0]));
        let dup_ordered = [entities[0], entities[1], entities[1], entities[2]];
        editor.select_range(&dup_ordered, entities[2]);
        assert_eq!(
            editor.selected_entities,
            vec![entities[0], entities[1], entities[2]]
        );
        assert_eq!(editor.selected_entities_set.len(), 3);
    }

    #[test]
    fn test_restore_scene_remaps_parent_children_after_full_wipe() {
        let mut world = ae_ecs::World::new();
        let parent = world.spawn((Position::default(),));
        let child = world.spawn((Position::default(), ae_plugin_api::Parent(parent)));
        let _ = world.insert_one(parent, ae_plugin_api::Children(vec![child]));

        let mut editor = EditorState::default();
        editor.backup_scene(&world);

        // Simulate Play-mode full wipe (`SceneDespawnTarget::All`) invalidating original IDs.
        let _ = world.despawn(child);
        let _ = world.despawn(parent);
        let _decoy = world.spawn((Position::default(),));
        let _ = world.despawn(_decoy);

        editor.restore_scene(&mut world);
        assert_eq!(world.iter().count(), 2);

        let restored_parent = world
            .iter()
            .find(|e| e.has::<ae_plugin_api::Children>())
            .expect("restored parent")
            .entity();
        let restored_child = world
            .iter()
            .find(|e| e.has::<ae_plugin_api::Parent>())
            .expect("restored child")
            .entity();

        assert_eq!(
            world
                .get_copied::<ae_plugin_api::Parent>(restored_child)
                .ok()
                .map(|p| p.0),
            Some(restored_parent)
        );
        assert_eq!(
            world
                .get_cloned::<ae_plugin_api::Children>(restored_parent)
                .ok()
                .map(|c| c.0),
            Some(vec![restored_child])
        );
    }
}
