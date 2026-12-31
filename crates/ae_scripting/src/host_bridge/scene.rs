// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular scene lifecycle and cross-scene session scripting extension boundary
//! (`SceneReadCache`, `SceneScriptCommand`, `SceneScriptEvent`, `SessionStore`) riding solely
//! on `ExtensionReadRegistry`, `ExtensionCommandQueue`, and `invoke_extension_hook`.

pub mod cache;
pub mod commands;
pub mod events;
pub mod session;
#[cfg(test)]
mod tests;
pub mod types;

pub use cache::{MAX_TRACKED_SCENE_OPS, SceneReadCache};
pub use commands::SceneScriptCommand;
pub use events::{EntityAwakeEvent, EntityDestroyEvent, SceneScriptEvent};
pub use session::SessionStore;
pub use types::{
    MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES,
    MAX_SESSION_VALUE_BYTES, SceneErrorCode, SceneLoadRequest, SceneOpSnapshot, SceneOpState,
    SceneSummary, SceneTargetRef, SessionValue, SessionValueRef, parse_scene_target_str,
    sanitize_scene_alias, sanitize_scene_load_request, sanitize_scene_path, sanitize_scene_target,
    sanitize_session_key, sanitize_session_value,
};
