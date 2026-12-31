// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Type-erased scene lifecycle and entity awake/destroy extension hook payloads dispatched via
//! [`crate::ScriptInstance::invoke_extension_hook`] (`Rule 17.1`).

use super::types::SceneErrorCode;
use ae_plugin_api::{SceneHandle, SceneLoadMode, SceneOpId};

/// Broadcast scene lifecycle notification routed to all active script instances in deterministic
/// `(execution_order, entity_bits, stack_index)` order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneScriptEvent {
    /// Fired after `Awake` and Gate 2 cache sync so persistent managers inspect the new scene
    /// prior to `Start` (`on_scene_loaded`).
    Loaded {
        /// Newly loaded runtime scene handle.
        handle: SceneHandle,
        /// Scene display alias.
        name: String,
        /// `Single` replacement or `Additive` overlay mode.
        mode: SceneLoadMode,
    },
    /// Fired immediately before despawning entities belonging to `handle` (`on_scene_unloading`).
    Unloading {
        /// Scene about to unload.
        handle: SceneHandle,
        /// Scene display alias.
        name: String,
    },
    /// Fired immediately after entity teardown and selective subsystem pruning (`on_scene_unloaded`).
    Unloaded {
        /// Unloaded runtime scene handle.
        handle: SceneHandle,
        /// Scene display alias.
        name: String,
    },
    /// Fired whenever the authoritative `active_scene` handle changes (`on_active_scene_changed`).
    ActiveSceneChanged {
        /// Previous active scene handle (`SceneHandle::INVALID` on initial load).
        prev: SceneHandle,
        /// New active scene handle.
        next: SceneHandle,
    },
    /// Fired when a scene operation fails safely without destroying the live scene (`on_scene_load_failed`).
    LoadFailed {
        /// Failed operation identifier.
        op_id: SceneOpId,
        /// Target alias, path, or query string.
        target: String,
        /// Typed error classification.
        error_code: SceneErrorCode,
    },
}

/// Extension hook payload delivered to newly spawned entities during canonical step `(h)`
/// (`on_awake`) immediately after Gate 2 cache sync and before `on_scene_loaded`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityAwakeEvent {
    /// Packed `Entity::to_bits().get()` identifier of the waking entity.
    pub entity_bits: u64,
}

/// Extension hook payload representing an entity about to be destroyed while its ECS components
/// remain readable (`on_destroy`).
///
/// Note: `ScriptManager::dispatch_destroy_hooks` drives standard
/// [`crate::ScriptLifecyclePhase::Destroy`] callbacks directly; subsystems routing custom
/// extension listeners may additionally dispatch [`EntityDestroyEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityDestroyEvent {
    /// Packed `Entity::to_bits().get()` identifier of the entity slated for despawn.
    pub entity_bits: u64,
}
