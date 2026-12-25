// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dynamic Undo/Redo and Entity Snapshot architecture for the editor.
//!
//! Integrates with the central `ComponentRegistry` to provide 100% automated,
//! extensible entity state capture, restoration, serialization, and undo history.
#![deny(clippy::unwrap_used)]

use ae_ecs::ComponentRegistry;
use ae_light::Light;
use ae_plugin_api::{Color, Name, Position, Rotation, Scale};
use serde::{Deserialize, Serialize};

/// Serialized component entry stored within an `EntitySnapshot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedComponent {
    /// Human-readable type identifier corresponding to a registered `ComponentHandler`.
    pub type_name: String,
    /// Serialized binary `postcard` component payload.
    pub data: Vec<u8>,
}

/// Complete dynamic snapshot of an entity's components at a point in time.
///
/// Automatically captures all registered components via `ComponentRegistry` without
/// requiring hardcoded struct fields. Fully extensible for new components and custom plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySnapshot {
    /// Dynamic list of captured component payloads.
    pub components: Vec<SerializedComponent>,
}

impl EntitySnapshot {
    /// Creates an empty entity snapshot.
    pub fn new() -> Self {
        Self {
            components: Vec::new(),
        }
    }

    /// Captures the current state of all registered components on `entity` using the global registry.
    pub fn capture(world: &ae_ecs::World, entity: ae_ecs::Entity) -> Self {
        Self::capture_with_registry(world, entity, ae_plugin_api::engine_component_registry())
    }

    /// Captures all components present on `entity` registered in the provided `registry`.
    pub fn capture_with_registry(
        world: &ae_ecs::World,
        entity: ae_ecs::Entity,
        registry: &ComponentRegistry,
    ) -> Self {
        let mut components = Vec::new();
        for handler in registry.handlers() {
            if let Some(data) = handler.capture(world, entity) {
                components.push(SerializedComponent {
                    type_name: handler.type_name().to_string(),
                    data,
                });
            }
        }
        Self { components }
    }

    /// Restores all captured components onto an existing entity using the global registry.
    pub fn apply(&self, world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
        self.apply_with_registry(world, entity, ae_plugin_api::engine_component_registry());
    }

    /// Restores all captured components onto an existing entity using the provided `registry`.
    pub fn apply_with_registry(
        &self,
        world: &mut ae_ecs::World,
        entity: ae_ecs::Entity,
        registry: &ComponentRegistry,
    ) {
        for comp in &self.components {
            if let Some(handler) = registry.get_by_name(&comp.type_name) {
                let _ = handler.apply(world, entity, &comp.data);
            }
        }
    }

    /// Spawns a new entity in the world and applies this snapshot's components.
    ///
    /// Returns the new entity handle. Used by undo-delete to re-create
    /// a previously destroyed entity with all its original components.
    pub fn spawn(&self, world: &mut ae_ecs::World) -> ae_ecs::Entity {
        self.spawn_with_registry(world, ae_plugin_api::engine_component_registry())
    }

    /// Spawns a new entity in `world` and applies components using the provided `registry`.
    pub fn spawn_with_registry(
        &self,
        world: &mut ae_ecs::World,
        registry: &ComponentRegistry,
    ) -> ae_ecs::Entity {
        let entity = world.spawn(());
        self.apply_with_registry(world, entity, registry);
        entity
    }

    /// Filters out transient or identity component entries named in `excluded`.
    #[must_use]
    pub fn without_types(mut self, excluded: &[&str]) -> Self {
        self.components
            .retain(|c| !excluded.iter().any(|&skip| skip == c.type_name));
        self
    }

    /// Returns `true` if `type_name` is stored in this snapshot.
    #[must_use]
    pub fn has_type_name(&self, type_name: &str) -> bool {
        self.components.iter().any(|c| c.type_name == type_name)
    }

    /// Deserializes and returns component `T` from the snapshot using the provided `registry`.
    pub fn get_with_registry<T: ae_ecs::Component + serde::de::DeserializeOwned>(
        &self,
        registry: &ComponentRegistry,
    ) -> Option<T> {
        let type_id = std::any::TypeId::of::<T>();
        let handler = registry.get_by_type_id(type_id)?;
        let name = handler.type_name();
        for comp in &self.components {
            if comp.type_name == name {
                return postcard::from_bytes(&comp.data).ok();
            }
        }
        None
    }

    /// Deserializes and returns a specific component `T` if present in the snapshot.
    pub fn get<T: ae_ecs::Component + serde::de::DeserializeOwned>(&self) -> Option<T> {
        self.get_with_registry::<T>(ae_plugin_api::engine_component_registry())
    }

    /// Returns `true` if component `T` registered in `registry` is stored in this snapshot.
    pub fn has_with_registry<T: ae_ecs::Component>(&self, registry: &ComponentRegistry) -> bool {
        let type_id = std::any::TypeId::of::<T>();
        if let Some(handler) = registry.get_by_type_id(type_id) {
            self.has_type_name(handler.type_name())
        } else {
            false
        }
    }

    /// Returns true if a component of type `T` is stored in the snapshot.
    pub fn has<T: ae_ecs::Component>(&self) -> bool {
        self.has_with_registry::<T>(ae_plugin_api::engine_component_registry())
    }

    /// Returns the total number of components captured in the snapshot.
    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    /// Returns true if no components are stored in the snapshot.
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }
}

/// Undoable/redoable command representing a single atomic operation.
///
/// Four variants:
/// - `Spawn`: entity creation (undo = despawn, redo = re-spawn)
/// - `Delete`: entity destruction (undo = re-spawn, redo = despawn)
/// - `Modify`: single property change (undo = restore old, redo = apply new)
/// - `Batch`: groups multiple commands for atomic multi-entity operations
///
/// Entity ID remapping is handled via `remap_entity()` when undo/redo
/// produces a different entity handle (since the ECS world may reuse or assign new IDs).
#[derive(Clone, Debug)]
pub enum Command {
    Spawn(ae_ecs::Entity, EntitySnapshot),
    Delete(ae_ecs::Entity, EntitySnapshot),
    Modify(ae_ecs::Entity, Property),
    Batch(Vec<Command>),
}

impl Command {
    /// Reverses this command using `registry`. Returns `Some((old_id, new_id))` if the operation
    /// changed an entity's ID (e.g., re-spawning a deleted entity produces a new handle).
    pub fn undo(
        &mut self,
        world: &mut ae_ecs::World,
        registry: &ComponentRegistry,
    ) -> Option<(ae_ecs::Entity, ae_ecs::Entity)> {
        match self {
            Command::Spawn(entity, _snapshot) => {
                let _ = world.despawn(*entity);
                None
            }
            Command::Delete(entity, snapshot) => {
                let old_entity = *entity;
                let new_entity = snapshot.spawn_with_registry(world, registry);
                *entity = new_entity;
                if old_entity != new_entity {
                    Some((old_entity, new_entity))
                } else {
                    None
                }
            }
            Command::Modify(entity, property) => {
                match property {
                    Property::Component {
                        type_name,
                        old_data,
                        ..
                    } => {
                        if let Some(handler) = registry.get_by_name(type_name) {
                            let _ = handler.apply(world, *entity, old_data);
                        }
                        let _ = world.insert(
                            *entity,
                            (ae_plugin_api::TransformDirty, ae_plugin_api::VisualDirty),
                        );
                    }
                    Property::Position(old, _) => {
                        let _ = world.insert_one(*entity, *old);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Rotation(old, _) => {
                        let _ = world.insert_one(*entity, *old);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Scale(old, _) => {
                        let _ = world.insert_one(*entity, *old);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Name(old, _) => {
                        let _ = world.insert_one(*entity, Name(old.clone()));
                    }
                    Property::Light(old, _) => {
                        let _ = world.insert_one(*entity, *old);
                    }
                    Property::Hidden(old_hidden, _) => {
                        apply_hidden_state(world, *entity, *old_hidden);
                    }
                    Property::Parent(old_parent, _) => {
                        apply_parent_state(world, *entity, *old_parent);
                    }
                    Property::ComponentPresence {
                        type_name,
                        old_data,
                        ..
                    } => {
                        apply_component_presence(world, registry, *entity, type_name, old_data);
                    }
                    Property::Color(old, _) => {
                        let _ = world.insert(*entity, (*old, ae_plugin_api::VisualDirty));
                    }
                }
                None
            }
            Command::Batch(cmds) => {
                let mut remap = None;
                for cmd in cmds.iter_mut().rev() {
                    if let Some(r) = cmd.undo(world, registry) {
                        remap = Some(r);
                    }
                }
                remap
            }
        }
    }

    /// Executes the redo command using `registry`. If an Entity ID change occurred, returns `Some((old_id, new_id))`.
    pub fn redo(
        &mut self,
        world: &mut ae_ecs::World,
        registry: &ComponentRegistry,
    ) -> Option<(ae_ecs::Entity, ae_ecs::Entity)> {
        match self {
            Command::Spawn(entity, snapshot) => {
                if !world.contains(*entity) {
                    let old_entity = *entity;
                    let new_entity = snapshot.spawn_with_registry(world, registry);
                    *entity = new_entity;
                    if old_entity != new_entity {
                        return Some((old_entity, new_entity));
                    }
                }
                None
            }
            Command::Delete(entity, _snapshot) => {
                let _ = world.despawn(*entity);
                None
            }
            Command::Modify(entity, property) => {
                match property {
                    Property::Component {
                        type_name,
                        new_data,
                        ..
                    } => {
                        if let Some(handler) = registry.get_by_name(type_name) {
                            let _ = handler.apply(world, *entity, new_data);
                        }
                        let _ = world.insert(
                            *entity,
                            (ae_plugin_api::TransformDirty, ae_plugin_api::VisualDirty),
                        );
                    }
                    Property::Position(_, new) => {
                        let _ = world.insert_one(*entity, *new);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Rotation(_, new) => {
                        let _ = world.insert_one(*entity, *new);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Scale(_, new) => {
                        let _ = world.insert_one(*entity, *new);
                        let _ = world.insert_one(*entity, ae_plugin_api::TransformDirty);
                    }
                    Property::Name(_, new) => {
                        let _ = world.insert_one(*entity, Name(new.clone()));
                    }
                    Property::Light(_, new) => {
                        let _ = world.insert_one(*entity, *new);
                    }
                    Property::Hidden(_, new_hidden) => {
                        apply_hidden_state(world, *entity, *new_hidden);
                    }
                    Property::Parent(_, new_parent) => {
                        apply_parent_state(world, *entity, *new_parent);
                    }
                    Property::ComponentPresence {
                        type_name,
                        new_data,
                        ..
                    } => {
                        apply_component_presence(world, registry, *entity, type_name, new_data);
                    }
                    Property::Color(_, new) => {
                        let _ = world.insert(*entity, (*new, ae_plugin_api::VisualDirty));
                    }
                }
                None
            }
            Command::Batch(cmds) => {
                let mut remap = None;
                for cmd in cmds.iter_mut() {
                    if let Some(r) = cmd.redo(world, registry) {
                        remap = Some(r);
                    }
                }
                remap
            }
        }
    }

    /// Updates the entity reference within the command (old → new ID).
    /// Applied to all commands in the stack when an entity ID changes during undo/redo.
    pub fn remap_entity(&mut self, old: ae_ecs::Entity, new: ae_ecs::Entity) {
        match self {
            Command::Spawn(entity, _) | Command::Delete(entity, _) | Command::Modify(entity, _) => {
                if *entity == old {
                    *entity = new;
                }
            }
            Command::Batch(cmds) => {
                for cmd in cmds {
                    cmd.remap_entity(old, new);
                }
            }
        }
    }
}

fn apply_hidden_state(world: &mut ae_ecs::World, entity: ae_ecs::Entity, hidden: bool) {
    if hidden {
        let _ = world.insert_one(entity, ae_plugin_api::Hidden);
    } else {
        let _ = world.remove_one::<ae_plugin_api::Hidden>(entity);
    }
    let _ = world.insert_one(entity, ae_plugin_api::TransformDirty);
}

fn apply_parent_state(
    world: &mut ae_ecs::World,
    entity: ae_ecs::Entity,
    parent: Option<ae_ecs::Entity>,
) {
    if let Some(p) = parent {
        let _ = ae_transform::parent_entity_keep_world_transform(world, entity, p);
    } else {
        let _ = ae_transform::unparent_entity_keep_world_transform(world, entity);
    }
}

fn apply_component_presence(
    world: &mut ae_ecs::World,
    registry: &ComponentRegistry,
    entity: ae_ecs::Entity,
    type_name: &str,
    data: &Option<Vec<u8>>,
) {
    let Some(handler) = registry.get_by_name(type_name) else {
        return;
    };
    if let Some(bytes) = data {
        let _ = handler.apply(world, entity, bytes);
    } else {
        let _ = handler.remove_component(world, entity);
    }
    let _ = world.insert(
        entity,
        (ae_plugin_api::TransformDirty, ae_plugin_api::VisualDirty),
    );
}

/// Trackable entity property for single-field undo/redo.
///
/// Each variant stores `(old_value, new_value)` to enable bidirectional
/// restore. Used by `Command::Modify` for inspector-driven property edits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Property {
    /// Generic component modification for any registered component type
    Component {
        type_name: String,
        old_data: Vec<u8>,
        new_data: Vec<u8>,
    },
    Position(Position, Position),
    Rotation(Rotation, Rotation),
    Scale(Scale, Scale),
    Name(String, String),
    /// Toggles the `Hidden` marker component (`old_hidden`, `new_hidden`).
    Hidden(bool, bool),
    /// Updates hierarchy parenting (`old_parent`, `new_parent`).
    Parent(Option<ae_ecs::Entity>, Option<ae_ecs::Entity>),
    /// Adds or removes a registered component (`old_data`, `new_data`).
    ComponentPresence {
        type_name: String,
        old_data: Option<Vec<u8>>,
        new_data: Option<Vec<u8>>,
    },
    Light(Light, Light),
    Color(Color, Color),
}

impl Property {
    /// Creates a generic component modification property for any registered component type.
    pub fn from_component<T: ae_ecs::Component + serde::Serialize>(
        old: &T,
        new: &T,
    ) -> Result<Self, String> {
        let full_name = std::any::type_name::<T>();
        let type_name = full_name
            .rsplit("::")
            .next()
            .unwrap_or(full_name)
            .to_string();
        let old_data = postcard::to_stdvec(old).map_err(|e| e.to_string())?;
        let new_data = postcard::to_stdvec(new).map_err(|e| e.to_string())?;
        Ok(Self::Component {
            type_name,
            old_data,
            new_data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{
        CharacterController, Collider, ColliderShape, Parent, RigidBody, RigidBodyType,
    };

    /// Tests that EntitySnapshot captures and restores CharacterController correctly.
    #[test]
    fn test_entity_snapshot_character_controller_retention() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Position::new(1.0, 2.0, 3.0),
            CharacterController {
                radius: 0.4,
                height: 1.8,
                center_y: 0.0,
                max_slope_climb_angle: 45.0,
                step_height: 0.3,
                is_grounded: true,
                ..Default::default()
            },
        ));

        let snapshot = EntitySnapshot::capture(&world, entity);
        assert!(snapshot.has::<CharacterController>());
        assert_eq!(snapshot.component_count(), 2);

        let restored_ent = snapshot.spawn(&mut world);
        let cc = world.get_copied::<CharacterController>(restored_ent);
        assert!(cc.is_ok());
        let cc = cc.expect("character controller component should exist");
        assert_eq!(cc.radius, 0.4);
        assert_eq!(cc.height, 1.8);
    }

    /// Tests that EntitySnapshot captures complex hierarchies and physics components dynamically.
    #[test]
    fn test_entity_snapshot_dynamic_hierarchy_and_physics() {
        let mut world = ae_ecs::World::new();
        let parent_entity = world.spawn((
            Name("ParentEntity".to_string()),
            Position::new(0.0, 5.0, 0.0),
        ));

        let child_entity = world.spawn((
            Name("ChildEntity".to_string()),
            Position::new(1.0, 2.0, 3.0),
            Rotation::identity(),
            Scale::new(2.0, 2.0, 2.0),
            Parent(parent_entity),
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 15.0,
                gravity_scale: 1.0,
            },
            Collider {
                shape: ColliderShape::Box {
                    half_extents: [1.0, 1.0, 1.0],
                },
                friction: 0.7,
                restitution: 0.3,
                is_sensor: false,
            },
        ));

        let snapshot = EntitySnapshot::capture(&world, child_entity);
        assert_eq!(snapshot.component_count(), 7);
        assert!(snapshot.has::<Name>());
        assert!(snapshot.has::<Position>());
        assert!(snapshot.has::<Rotation>());
        assert!(snapshot.has::<Scale>());
        assert!(snapshot.has::<Parent>());
        assert!(snapshot.has::<RigidBody>());
        assert!(snapshot.has::<Collider>());

        let restored_ent = snapshot.spawn(&mut world);
        assert_eq!(
            world
                .inspect::<Name, _>(restored_ent, |n| n.0.clone())
                .expect("restored entity name should exist"),
            "ChildEntity"
        );
        assert_eq!(
            world
                .get_copied::<Parent>(restored_ent)
                .expect("restored entity parent should exist")
                .0,
            parent_entity
        );
        assert_eq!(
            world
                .get_copied::<RigidBody>(restored_ent)
                .expect("restored entity rigid body should exist")
                .mass,
            15.0
        );
    }

    /// Tests that Property::from_component enables generic single-field undo and redo.
    #[test]
    fn test_generic_property_component_undo_redo() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            RigidBody {
                body_type: RigidBodyType::Static,
                mass: 10.0,
                gravity_scale: 0.0,
            },
        ));

        let old_rb = RigidBody {
            body_type: RigidBodyType::Static,
            mass: 10.0,
            gravity_scale: 0.0,
        };
        let new_rb = RigidBody {
            body_type: RigidBodyType::Dynamic,
            mass: 50.0,
            gravity_scale: 2.0,
        };

        let prop = Property::from_component(&old_rb, &new_rb)
            .expect("serialization of rigid body property should succeed");
        let mut cmd = Command::Modify(entity, prop);

        let reg = ae_plugin_api::engine_component_registry();
        // Apply change (redo)
        cmd.redo(&mut world, reg);
        {
            let current_rb = world
                .get_copied::<RigidBody>(entity)
                .expect("entity rigid body should exist");
            assert_eq!(current_rb.mass, 50.0);
            assert_eq!(current_rb.body_type, RigidBodyType::Dynamic);
        }

        // Revert change (undo)
        cmd.undo(&mut world, reg);
        {
            let current_rb = world
                .get_copied::<RigidBody>(entity)
                .expect("entity rigid body should exist after undo");
            assert_eq!(current_rb.mass, 10.0);
            assert_eq!(current_rb.body_type, RigidBodyType::Static);
        }
    }

    /// Tests that Property::Component for Velocity correctly undos, redos, and marks TransformDirty.
    #[test]
    fn test_generic_velocity_component_undo_redo() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            ae_plugin_api::Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        ));

        let old_vel = ae_plugin_api::Velocity {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let new_vel = ae_plugin_api::Velocity {
            x: 5.0,
            y: 10.0,
            z: -2.5,
        };

        let prop = Property::from_component(&old_vel, &new_vel)
            .expect("serialization of velocity property should succeed");
        let mut cmd = Command::Modify(entity, prop);

        let reg = ae_plugin_api::engine_component_registry();
        // Apply change (redo)
        cmd.redo(&mut world, reg);
        {
            let current_vel = world
                .get_copied::<ae_plugin_api::Velocity>(entity)
                .expect("entity velocity should exist");
            assert_eq!(current_vel.x, 5.0);
            assert_eq!(current_vel.y, 10.0);
            assert_eq!(current_vel.z, -2.5);
            assert!(world.has::<ae_plugin_api::TransformDirty>(entity));
        }

        // Revert change (undo)
        let _ = world.remove_one::<ae_plugin_api::TransformDirty>(entity);
        cmd.undo(&mut world, reg);
        {
            let current_vel = world
                .get_copied::<ae_plugin_api::Velocity>(entity)
                .expect("entity velocity should exist after undo");
            assert_eq!(current_vel.x, 0.0);
            assert_eq!(current_vel.y, 0.0);
            assert_eq!(current_vel.z, 0.0);
            assert!(world.has::<ae_plugin_api::TransformDirty>(entity));
        }
    }
}
