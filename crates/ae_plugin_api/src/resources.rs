// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Type-safe dynamic resource container for dependency injection.

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Type-safe, dynamic resource container (dependency injection map).
pub struct Resources {
    map: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Resources {
    /// Creates a new empty `Resources` container.
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    /// Inserts a typed resource into the container.
    pub fn insert<T: Any + Send + Sync>(&mut self, resource: T) {
        self.map.insert(TypeId::of::<T>(), Box::new(resource));
    }

    /// Retrieves an immutable reference to a typed resource if present.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.map
            .get(&TypeId::of::<T>())
            .and_then(|any| any.downcast_ref::<T>())
    }

    /// Retrieves a mutable reference to a typed resource if present.
    pub fn get_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.map
            .get_mut(&TypeId::of::<T>())
            .and_then(|any| any.downcast_mut::<T>())
    }

    /// Removes and returns a typed resource from the container if present.
    pub fn remove<T: Any + Send + Sync>(&mut self) -> Option<T> {
        self.map
            .remove(&TypeId::of::<T>())
            .and_then(|any| any.downcast::<T>().ok().map(|boxed| *boxed))
    }
}

impl Default for Resources {
    fn default() -> Self {
        Self::new()
    }
}

/// A resource containing the list of entity IDs that were visible in the previous frame.
#[derive(Debug, Clone, Default)]
pub struct VisibleEntities {
    /// Inner list of visible entity generational IDs.
    pub entities: Vec<ae_ecs::Entity>,
}

/// Configurable input action/axis names and fallback planar speeds used by the built-in
/// gameplay simulation host.
///
/// Games can override this resource via `CoreWorld::resources` to rename virtual input bindings,
/// adjust legacy `PlayerTag`-only 2D speeds, or disable built-in locomotion/combat entirely.
#[derive(Debug, Clone, PartialEq)]
pub struct GameplayConfig {
    /// Enables built-in [`crate::CharacterController`] / 2D [`crate::PlayerTag`] locomotion.
    pub enable_builtin_movement: bool,
    /// Enables built-in [`crate::CharacterAction`] input polling.
    pub enable_builtin_actions: bool,
    /// Virtual axis name used for forward/vertical planar movement (default `"MoveForward"`).
    pub forward_axis: String,
    /// Virtual axis name used for lateral movement (default `"MoveRight"`).
    pub right_axis: String,
    /// Virtual action name held to sprint (default `"Run"`).
    pub sprint_action: String,
    /// Virtual action name pressed to jump (default `"Jump"`).
    pub jump_action: String,
    /// Virtual action name pressed to trigger [`crate::CharacterAction`] (default `"Fire"`).
    pub fire_action: String,
    /// Virtual action name pressed to toggle Play-mode pause (default `"Pause"`).
    pub pause_action: String,
    /// Walk speed for 2D `PlayerTag` entities without a [`crate::CharacterController`].
    pub planar_walk_speed: f32,
    /// Sprint speed for 2D `PlayerTag` entities without a [`crate::CharacterController`].
    pub planar_sprint_speed: f32,
}

impl Default for GameplayConfig {
    fn default() -> Self {
        Self {
            enable_builtin_movement: true,
            enable_builtin_actions: true,
            forward_axis: "MoveForward".to_string(),
            right_axis: "MoveRight".to_string(),
            sprint_action: "Run".to_string(),
            jump_action: "Jump".to_string(),
            fire_action: "Fire".to_string(),
            pause_action: "Pause".to_string(),
            planar_walk_speed: 5.0,
            planar_sprint_speed: 10.0,
        }
    }
}
