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

/// Records an atomic batch of serialized component modifications onto the undo stack.
///
/// Entries where `old_data == new_data` are skipped; an empty filtered batch leaves history
/// untouched.
pub fn record_component_modify_batch(
    editor: &mut EditorState,
    entries: Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)>,
) {
    let mut batch: Vec<Command> = entries
        .into_iter()
        .filter(|(_, _, old_data, new_data)| old_data != new_data)
        .map(|(entity, type_name, old_data, new_data)| {
            Command::Modify(
                entity,
                crate::undo_redo::Property::Component {
                    type_name: type_name.to_string(),
                    old_data,
                    new_data,
                },
            )
        })
        .collect();
    if batch.is_empty() {
        return;
    }
    let cmd = if batch.len() == 1 {
        batch.remove(0)
    } else {
        Command::Batch(batch)
    };
    crate::history::push_undo(editor, cmd);
    editor.redo_stack.clear();
}

/// Pushes an atomic command batch and immediately undoes it against `world`.
pub fn undo_batch(editor: &mut EditorState, world: &mut ae_ecs::World, batch: Vec<Command>) {
    crate::history::push_undo(editor, Command::Batch(batch));
    crate::history::undo(editor, world);
}

/// Automatically aligns `Joint2D` `local_anchor_b` (and auto-distance / relative offsets) in
/// world space for `entity`, pushing an atomic `Command::Modify` onto editor undo history.
pub fn auto_configure_selected_joint_2d(
    world: &mut ae_ecs::World,
    editor: &mut EditorState,
    entity: ae_ecs::Entity,
) -> bool {
    let Some(tf_a) = ae_2d_physics::resolve_entity_planar_transform(world, entity) else {
        return false;
    };
    let Ok(before) = world.inspect::<ae_plugin_api::Joint2D, _>(entity, Clone::clone) else {
        return false;
    };
    let tf_b = before
        .connected_entity
        .and_then(|guid| crate::interactions::find_entity_by_guid(world, guid))
        .and_then(|target_ent| ae_2d_physics::resolve_entity_planar_transform(world, target_ent));

    let mut updated = before.clone();
    if !ae_2d_physics::auto_configure_joint_connected_anchor_ecs(&mut updated, tf_a, tf_b) {
        return false;
    }
    let old_bytes = postcard::to_stdvec(&before).unwrap_or_default();
    let new_bytes = postcard::to_stdvec(&updated).unwrap_or_default();
    let _ = world.insert_one(entity, updated);
    if old_bytes != new_bytes {
        crate::history::push_undo(
            editor,
            Command::Modify(
                entity,
                crate::undo_redo::Property::Component {
                    type_name: "Joint2D".to_string(),
                    old_data: old_bytes,
                    new_data: new_bytes,
                },
            ),
        );
        editor.redo_stack.clear();
    }
    true
}

/// Applies `new_shape` onto `entity`'s [`ae_plugin_api::Collider2D`], recording an atomic
/// `Command::Modify` entry onto `editor.undo_stack` when the shape actually changed.
pub fn apply_collider_2d_shape_with_undo(
    world: &mut ae_ecs::World,
    editor: &mut EditorState,
    entity: ae_ecs::Entity,
    new_shape: ae_plugin_api::ColliderShape2D,
) -> bool {
    let Ok(before) = world.inspect::<ae_plugin_api::Collider2D, _>(entity, Clone::clone) else {
        return false;
    };
    if before.shape == new_shape {
        return false;
    }
    let mut updated = before.clone();
    updated.shape = new_shape;
    let Ok(old_bytes) = postcard::to_stdvec(&before) else {
        return false;
    };
    let Ok(new_bytes) = postcard::to_stdvec(&updated) else {
        return false;
    };
    let _ = world.insert_one(entity, updated);
    if old_bytes != new_bytes {
        crate::history::push_undo(
            editor,
            Command::Modify(
                entity,
                crate::undo_redo::Property::Component {
                    type_name: "Collider2D".to_string(),
                    old_data: old_bytes,
                    new_data: new_bytes,
                },
            ),
        );
        editor.redo_stack.clear();
    }
    true
}

/// Captures world, camera, and pure CPU scene metadata snapshots prior to entering Play mode.
pub fn begin_play_session(
    editor: &mut EditorState,
    world: &ae_ecs::World,
    camera: &ae_camera::Camera,
    meta: crate::editor_state::PlaySessionBackupMeta,
) {
    editor.backup_scene(world);
    editor.camera_backup = Some(camera.clone());
    editor.play_backup_meta = Some(meta);
}

/// Restores the backed-up Edit scene and viewport camera when exiting Play mode, returning the
/// captured [`crate::editor_state::PlaySessionBackupMeta`] so host layers can restore dimension
/// mode, world GUID, and streaming directories.
pub fn end_play_session(
    editor: &mut EditorState,
    world: &mut ae_ecs::World,
    camera: &mut ae_camera::Camera,
) -> Option<crate::editor_state::PlaySessionBackupMeta> {
    editor.restore_scene(world);
    if let Some(cam_backup) = editor.camera_backup.take() {
        *camera = cam_backup;
    }
    let meta = editor.play_backup_meta.take();
    if let Some(ref m) = meta {
        editor.is_2d = m.dimension_is_2d;
        editor.active_scene_path = m.active_scene_path.clone();
    }
    meta
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{EntityGuid, Joint2D, JointKind2D, RigidBody2D, Velocity2D};

    #[test]
    fn test_play_edit_session_restores_2d_physics_components_and_auto_anchor_undo() {
        let mut world = ae_ecs::World::new();
        let mut editor = EditorState::default();

        let anchor_guid = EntityGuid(90);
        let _partner = world.spawn((
            anchor_guid,
            Position {
                x: 6.0,
                y: 2.0,
                z: 0.0,
            },
        ));
        let mover = world.spawn((
            Position {
                x: 1.0,
                y: 2.0,
                z: 0.0,
            },
            RigidBody2D::default(),
            Velocity2D {
                linear: [0.0, 0.0],
                angular: 0.0,
            },
            Joint2D {
                connected_entity: Some(anchor_guid),
                auto_configure_connected_anchor: true,
                kind: JointKind2D::Spring {
                    local_anchor_a: [1.0, 0.0],
                    local_anchor_b: [99.0, 99.0],
                    rest_length: 1.0,
                    frequency_hz: 4.0,
                    damping_ratio: 0.5,
                    auto_configure_distance: true,
                },
                ..Default::default()
            },
        ));

        assert!(auto_configure_selected_joint_2d(
            &mut world,
            &mut editor,
            mover
        ));
        let j_aligned = world.get_cloned::<Joint2D>(mover).unwrap();
        let JointKind2D::Spring {
            local_anchor_b,
            rest_length,
            ..
        } = j_aligned.kind
        else {
            panic!("spring expected");
        };
        assert!((local_anchor_b[0] - (-4.0)).abs() < 1e-4 && local_anchor_b[1].abs() < 1e-4);
        assert!(rest_length.abs() < 1e-4);
        assert_eq!(editor.undo_stack.len(), 1);

        let mut cam = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 0.0, 10.0),
            yaw: cgmath::Rad(0.0),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Orthographic,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
        };
        let backup_meta = crate::editor_state::PlaySessionBackupMeta {
            dimension_is_2d: true,
            active_world_guid: EntityGuid(777),
            active_scene_path: Some(std::path::PathBuf::from("Content/Worlds/ep1.aeworld")),
            saved_world_dir: Some(std::path::PathBuf::from("Content/Worlds/Ep1")),
            cell_size: 256.0,
            environment: ae_plugin_api::SceneEnvironmentSettings::default(),
        };
        begin_play_session(&mut editor, &world, &cam, backup_meta.clone());

        // Simulate cross-dimension Play transition mutating editor metadata.
        editor.is_2d = false;
        editor.active_scene_path = Some(std::path::PathBuf::from("Content/Worlds/ep3.aeworld"));
        let _ = world.mutate::<Position, _>(mover, |p| p.y = -50.0);
        let _ = world.mutate::<Velocity2D, _>(mover, |v| v.linear = [12.0, -30.0]);
        let _ = world.mutate::<Joint2D, _>(mover, |j| j.broken = true);

        let restored_meta = end_play_session(&mut editor, &mut world, &mut cam);
        assert_eq!(restored_meta, Some(backup_meta));
        assert!(editor.is_2d);
        assert_eq!(
            editor.active_scene_path,
            Some(std::path::PathBuf::from("Content/Worlds/ep1.aeworld"))
        );
        assert!(editor.play_backup_meta.is_none());

        assert!((world.get_copied::<Position>(mover).unwrap().y - 2.0).abs() < 1e-5);
        assert_eq!(
            world.get_copied::<Velocity2D>(mover).unwrap().linear,
            [0.0, 0.0]
        );
        assert!(!world.get_cloned::<Joint2D>(mover).unwrap().broken);
    }
}
