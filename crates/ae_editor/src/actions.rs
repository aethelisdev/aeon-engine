// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::editor_state::EditorState;
use crate::undo_redo::{Command, EntitySnapshot};
use ae_plugin_api::{Children, GlobalTransform, Name, Parent, Position, TransformDirty};

/// Deletes all currently selected entities from the ECS world.
///
/// Captures an `EntitySnapshot` for each entity before despawning to enable undo.
pub fn delete_selected(world: &mut ae_ecs::World, editor: &mut EditorState) {
    if editor.selected_entities.is_empty() {
        return;
    }

    let mut batch = Vec::new();
    let to_delete = std::mem::take(&mut editor.selected_entities);

    for ent in to_delete {
        if world.contains(ent) {
            // 1. Clean up parent's children list and prevent stale/stuck positions
            let parent_opt = world.get_copied::<Parent>(ent).ok().map(|p| p.0);

            if let Some(parent) = parent_opt {
                let mut remove_parent_children = false;

                if let Ok(children_ref) = world.get_mut::<Children>(parent) {
                    children_ref.0.retain(|&e| e != ent);
                    if children_ref.0.is_empty() {
                        remove_parent_children = true;
                    }
                }

                let remove_parent_gt = remove_parent_children && !world.has::<Parent>(parent);

                if remove_parent_children {
                    let _ = world.remove_one::<Children>(parent);
                }
                if remove_parent_gt {
                    let _ = world.remove_one::<GlobalTransform>(parent);
                }
            }

            // 2. Unparent any children first to prevent stale hierarchy components and stuck GlobalTransforms
            let children_list = world
                .inspect::<Children, _>(ent, |children_ref| children_ref.0.clone())
                .unwrap_or_default();

            for child in children_list {
                let _ = world.remove_one::<Parent>(child);
                let _ = world.remove_one::<GlobalTransform>(child);
            }

            let snap = EntitySnapshot::capture_with_registry(world, ent, editor.component_registry);
            batch.push(Command::Delete(ent, snap));
            let _ = world.despawn(ent);
        }
    }

    if !batch.is_empty() {
        if batch.len() == 1 {
            editor.undo_stack.push(batch.remove(0));
        } else {
            editor.undo_stack.push(Command::Batch(batch));
        }
        editor.redo_stack.clear();
    }

    // Clean up all selection and interaction states to avoid "ghost" references
    editor.selected_entities.clear();
    editor.selected_entities_set.clear();
    editor.current_edit_snapshots.clear();
    editor.multi_start_positions.clear();
    editor.multi_start_rotations.clear();
    editor.multi_start_scales.clear();
    editor.gizmo_dragging = false;

    log::info!("Deleted selected entities and cleared selection state.");
}

/// Duplicates all currently selected entities with a position offset.
pub fn duplicate_selected(world: &mut ae_ecs::World, editor: &mut EditorState) {
    if editor.selected_entities.is_empty() {
        return;
    }

    let mut batch = Vec::new();
    let to_duplicate = std::mem::take(&mut editor.selected_entities);

    // Prepare new selection
    editor.selected_entities_set.clear();

    for ent in to_duplicate {
        if world.contains(ent) {
            let source_snap =
                EntitySnapshot::capture_with_registry(world, ent, editor.component_registry)
                    .without_types(&[
                        "EntityGuid",
                        "Parent",
                        "Children",
                        "GlobalTransform",
                        "TransformDirty",
                    ]);
            let new_ent = source_snap.spawn_with_registry(world, editor.component_registry);

            if let Ok(name) = world.get_mut::<Name>(new_ent) {
                if !name.0.ends_with("(Copy)") {
                    name.0 = format!("{} (Copy)", name.0);
                }
            } else {
                let _ = world.insert_one(new_ent, Name("Entity (Copy)".to_string()));
            }

            if let Ok(pos) = world.get_mut::<Position>(new_ent) {
                pos.x += 0.5;
                pos.y += 0.5;
            }
            let _ = world.insert_one(new_ent, TransformDirty);

            let snap =
                EntitySnapshot::capture_with_registry(world, new_ent, editor.component_registry);
            batch.push(Command::Spawn(new_ent, snap));

            editor.selected_entities.push(new_ent);
            editor.selected_entities_set.insert(new_ent);
        }
    }

    if !batch.is_empty() {
        if batch.len() == 1 {
            editor.undo_stack.push(batch.remove(0));
        } else {
            editor.undo_stack.push(Command::Batch(batch));
        }
        editor.redo_stack.clear();
    }

    log::info!("Duplicated {} entities.", editor.selected_entities.len());
}

/// Captures a spawn undo command for `entity`, clears redo history, and selects `entity`.
pub fn record_spawn(world: &ae_ecs::World, editor: &mut EditorState, entity: ae_ecs::Entity) {
    let snap = EntitySnapshot::capture_with_registry(world, entity, editor.component_registry);
    crate::history::push_undo(editor, Command::Spawn(entity, snap));
    editor.redo_stack.clear();
    editor.select_single(Some(entity));
}

/// Pushes an atomic command batch and immediately undoes it against `world`.
pub fn undo_batch(editor: &mut EditorState, world: &mut ae_ecs::World, batch: Vec<Command>) {
    crate::history::push_undo(editor, Command::Batch(batch));
    crate::history::undo(editor, world);
}

/// Captures world and camera snapshots prior to entering Play mode.
pub fn begin_play_session(
    editor: &mut EditorState,
    world: &ae_ecs::World,
    camera: &ae_camera::Camera,
) {
    editor.backup_scene(world);
    editor.camera_backup = Some(camera.clone());
}

/// Restores the backed-up Edit scene and viewport camera when exiting Play mode.
pub fn end_play_session(
    editor: &mut EditorState,
    world: &mut ae_ecs::World,
    camera: &mut ae_camera::Camera,
) {
    editor.restore_scene(world);
    if let Some(cam_backup) = editor.camera_backup.take() {
        *camera = cam_backup;
    }
}
