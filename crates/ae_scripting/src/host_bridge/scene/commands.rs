// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred FIFO scene lifecycle and session commands ([`SceneScriptCommand`]) routed strictly
//! through [`ExtensionCommandQueue`] without modifying [`crate::ScriptCommand`] (`Rule 17.1`).

use super::types::{
    SceneErrorCode, SceneLoadRequest, SceneTargetRef, SessionValue, sanitize_scene_load_request,
    sanitize_scene_target, sanitize_session_key, sanitize_session_value,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use ae_plugin_api::{PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};

/// Deferred scene/session mutation emitted by scripts and executed by the runtime host at the
/// safe end-of-frame transition boundary in strict FIFO order.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneScriptCommand {
    /// Loads a scene synchronously (deferred to end-of-frame) or asynchronously via preload.
    Load {
        /// Lossless monotonic operation identifier (`1..=i64::MAX`).
        op_id: SceneOpId,
        /// Target alias, build index, or sanitized VFS `.aeworld` path.
        target: SceneTargetRef,
        /// Replacement (`Single`) or overlay (`Additive`) semantics.
        mode: SceneLoadMode,
        /// When `true`, runs background VFS preload and time-sliced GPU upload.
        async_preload: bool,
        /// Activation gate controlling entry into GPU upload / activation for async preloads.
        allow_activation: bool,
        /// When `true` and manifest configures `transition_scene`, routes `A -> Transition -> B`.
        use_transition_scene: bool,
    },
    /// Reloads the currently active scene from its recorded path.
    Reload {
        /// Lossless monotonic operation identifier (`1..=i64::MAX`).
        op_id: SceneOpId,
        /// When `true`, reloads asynchronously via background VFS preload.
        async_preload: bool,
        /// Activation gate for async reloads.
        allow_activation: bool,
    },
    /// Unloads a loaded scene (or cancels an in-flight operation targeting it).
    Unload {
        /// Lossless monotonic operation identifier (`1..=i64::MAX`).
        op_id: SceneOpId,
        /// Target loaded scene handle.
        scene_handle: SceneHandle,
    },
    /// Promotes an already-loaded scene to the authoritative `active_scene`.
    SetActiveScene {
        /// Target loaded scene handle.
        scene_handle: SceneHandle,
    },
    /// Updates the activation gate flag on an in-flight async scene operation.
    SetAllowActivation {
        /// Target operation identifier.
        op_id: SceneOpId,
        /// `true` to allow GPU upload and activation once preload finishes.
        allow: bool,
    },
    /// Cancels an active preload/upload operation, releasing staging pins immediately.
    CancelOp {
        /// Target operation identifier.
        op_id: SceneOpId,
    },
    /// Marks or unmarks an entity's full `Children` subtree as persistent across transitions.
    SetPersistAcrossScenes {
        /// Packed entity handle bits of the subtree root.
        entity_bits: u64,
        /// `true` to persist across `Single` transitions/unloads; `false` to clear.
        persist: bool,
        /// Deduplication policy used when `persist == true`.
        policy: PersistPolicy,
    },
    /// Moves an entity's full `Children` subtree into a loaded destination scene.
    MoveEntityToScene {
        /// Packed entity handle bits of the subtree root.
        entity_bits: u64,
        /// Loaded target scene handle (or [`SceneHandle::PERSISTENT`]).
        target_scene: SceneHandle,
    },
    /// Writes or replaces a persistent `SessionStore` key (flushed at Gate 1 after `on_destroy`).
    SessionSet {
        /// Validated session key.
        key: String,
        /// Validated finite typed value.
        value: SessionValue,
    },
    /// Removes a key from `SessionStore` (flushed at Gate 1 after `on_destroy`).
    SessionRemove {
        /// Validated session key.
        key: String,
    },
    /// Clears all entries in `SessionStore` (flushed at Gate 1 after `on_destroy`).
    SessionClear,
    /// Writes a pending travel parameter consumed on final `Single` target activation.
    SetTravelParam {
        /// Validated parameter key.
        key: String,
        /// Validated finite typed value.
        value: SessionValue,
    },
}

impl SceneScriptCommand {
    /// Returns `true` for session/travel-parameter mutations flushed immediately at Intermediate
    /// Gate 1 after `on_destroy`, bypassing structural re-entrancy deferral.
    #[inline]
    #[must_use]
    pub const fn is_session_mutation(&self) -> bool {
        matches!(
            self,
            Self::SessionSet { .. }
                | Self::SessionRemove { .. }
                | Self::SessionClear
                | Self::SetTravelParam { .. }
        )
    }

    /// Builds a validated [`Self::Load`] command from `request`, returning `None` if `op_id` or
    /// `target` fails sanitization.
    #[must_use]
    pub fn from_load_request(request: SceneLoadRequest) -> Option<Self> {
        let clean = sanitize_scene_load_request(request)?;
        Some(Self::Load {
            op_id: clean.op_id,
            target: clean.target,
            mode: clean.mode,
            async_preload: clean.async_preload,
            allow_activation: clean.allow_activation,
            use_transition_scene: clean.use_transition_scene,
        })
    }

    /// Builds a validated [`Self::SessionSet`] command, rejecting invalid keys, non-finite values,
    /// or payloads exceeding byte limits.
    #[must_use]
    pub fn session_set(key: &str, value: SessionValue) -> Option<Self> {
        Some(Self::SessionSet {
            key: sanitize_session_key(key)?,
            value: sanitize_session_value(value)?,
        })
    }

    /// Builds a validated [`Self::SessionRemove`] command, rejecting empty/oversized keys.
    #[must_use]
    pub fn session_remove(key: &str) -> Option<Self> {
        Some(Self::SessionRemove {
            key: sanitize_session_key(key)?,
        })
    }

    /// Builds a validated [`Self::SetTravelParam`] command, rejecting invalid keys or values.
    #[must_use]
    pub fn set_travel_param(key: &str, value: SessionValue) -> Option<Self> {
        Some(Self::SetTravelParam {
            key: sanitize_session_key(key)?,
            value: sanitize_session_value(value)?,
        })
    }

    /// Validates an entity-targeted persistence mutation, rejecting zero entity bits.
    #[must_use]
    pub const fn set_persist(
        entity_bits: u64,
        persist: bool,
        policy: PersistPolicy,
    ) -> Option<Self> {
        if entity_bits == 0 {
            return None;
        }
        Some(Self::SetPersistAcrossScenes {
            entity_bits,
            persist,
            policy,
        })
    }

    /// Validates an entity-subtree move mutation, rejecting zero entity bits or invalid handles.
    #[must_use]
    pub const fn move_entity(entity_bits: u64, target_scene: SceneHandle) -> Option<Self> {
        if entity_bits == 0 || !target_scene.is_valid() {
            return None;
        }
        Some(Self::MoveEntityToScene {
            entity_bits,
            target_scene,
        })
    }

    /// Builds a validated [`Self::Reload`] command, rejecting invalid operation identifiers.
    #[must_use]
    pub const fn reload(
        op_id: SceneOpId,
        async_preload: bool,
        allow_activation: bool,
    ) -> Option<Self> {
        if !op_id.is_valid() {
            return None;
        }
        Some(Self::Reload {
            op_id,
            async_preload,
            allow_activation,
        })
    }

    /// Builds a validated [`Self::Unload`] command, rejecting invalid op IDs or scene handles.
    #[must_use]
    pub const fn unload(op_id: SceneOpId, scene_handle: SceneHandle) -> Option<Self> {
        if !op_id.is_valid() || !scene_handle.is_valid() {
            return None;
        }
        Some(Self::Unload {
            op_id,
            scene_handle,
        })
    }

    /// Builds a validated [`Self::SetActiveScene`] command, rejecting invalid handles.
    #[must_use]
    pub const fn set_active_scene(scene_handle: SceneHandle) -> Option<Self> {
        if !scene_handle.is_valid() {
            return None;
        }
        Some(Self::SetActiveScene { scene_handle })
    }

    /// Builds a validated [`Self::SetAllowActivation`] command, rejecting invalid op IDs.
    #[must_use]
    pub const fn set_allow_activation(op_id: SceneOpId, allow: bool) -> Option<Self> {
        if !op_id.is_valid() {
            return None;
        }
        Some(Self::SetAllowActivation { op_id, allow })
    }

    /// Builds a validated [`Self::CancelOp`] command, rejecting invalid op IDs.
    #[must_use]
    pub const fn cancel_op(op_id: SceneOpId) -> Option<Self> {
        if !op_id.is_valid() {
            return None;
        }
        Some(Self::CancelOp { op_id })
    }

    /// Validates and normalizes `self` at consumer boundaries so direct enum literals cannot
    /// bypass path, ID, key, or value sanitization rules.
    ///
    /// # Errors
    /// Returns the corresponding [`SceneErrorCode`] when any field fails validation.
    pub fn validate_and_normalize(self) -> Result<Self, SceneErrorCode> {
        match self {
            Self::Load {
                op_id,
                target,
                mode,
                async_preload,
                allow_activation,
                use_transition_scene,
            } => {
                if !op_id.is_valid() {
                    return Err(SceneErrorCode::InvalidPath);
                }
                let target = sanitize_scene_target(target).ok_or(SceneErrorCode::InvalidPath)?;
                Ok(Self::Load {
                    op_id,
                    target,
                    mode,
                    async_preload,
                    allow_activation,
                    use_transition_scene,
                })
            }
            Self::Reload {
                op_id,
                async_preload,
                allow_activation,
            } => Self::reload(op_id, async_preload, allow_activation)
                .ok_or(SceneErrorCode::InvalidPath),
            Self::Unload {
                op_id,
                scene_handle,
            } => {
                if !op_id.is_valid() || !scene_handle.is_valid() {
                    return Err(SceneErrorCode::SceneNotLoaded);
                }
                Ok(Self::Unload {
                    op_id,
                    scene_handle,
                })
            }
            Self::SetActiveScene { scene_handle } => {
                Self::set_active_scene(scene_handle).ok_or(SceneErrorCode::SceneNotLoaded)
            }
            Self::SetAllowActivation { op_id, allow } => {
                Self::set_allow_activation(op_id, allow).ok_or(SceneErrorCode::Cancelled)
            }
            Self::CancelOp { op_id } => Self::cancel_op(op_id).ok_or(SceneErrorCode::Cancelled),
            Self::SetPersistAcrossScenes {
                entity_bits,
                persist,
                policy,
            } => Self::set_persist(entity_bits, persist, policy)
                .ok_or(SceneErrorCode::SceneNotLoaded),
            Self::MoveEntityToScene {
                entity_bits,
                target_scene,
            } => Self::move_entity(entity_bits, target_scene).ok_or(SceneErrorCode::SceneNotLoaded),
            Self::SessionSet { key, value } => {
                Self::session_set(&key, value).ok_or(SceneErrorCode::QuotaExceeded)
            }
            Self::SessionRemove { key } => {
                Self::session_remove(&key).ok_or(SceneErrorCode::QuotaExceeded)
            }
            Self::SessionClear => Ok(Self::SessionClear),
            Self::SetTravelParam { key, value } => {
                Self::set_travel_param(&key, value).ok_or(SceneErrorCode::QuotaExceeded)
            }
        }
    }
}

impl ExtensionCommand for SceneScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
