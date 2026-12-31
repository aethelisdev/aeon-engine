// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared scene transition state/error codes, read snapshots, typed session values, and input
//! sanitizers decoupled from concrete `ae_app` runtime hosts (`Rule 17.1`).

use ae_plugin_api::{SceneHandle, SceneLoadMode, SceneOpId};
use ae_world::{SceneTarget, sanitize_scene_virtual_path};
use serde::{Deserialize, Serialize};

/// Canonical scene target alias reused directly from `ae_world` to prevent enum duplication.
pub type SceneTargetRef = SceneTarget;

/// Maximum UTF-8 byte length permitted for a virtual scene path or alias from scripts.
pub const MAX_SCENE_PATH_LEN: usize = 512;

/// Maximum UTF-8 byte length permitted for a single session or travel-parameter key.
pub const MAX_SESSION_KEY_LEN: usize = 128;

/// Maximum number of distinct keys stored inside [`super::SessionStore`].
pub const MAX_SESSION_KEYS: usize = 4_096;

/// Maximum byte length allowed for a single `Bytes` or `String` session value (`64 KiB`).
pub const MAX_SESSION_VALUE_BYTES: usize = 65_536;

/// Maximum cumulative byte footprint permitted across entries in [`super::SessionStore`] (`4 MiB`).
pub const MAX_SESSION_STORE_BYTES: usize = 4 * 1024 * 1024;

/// Lifecycle state of an asynchronous or synchronous scene operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneOpState {
    /// Queued and awaiting execution at the next end-of-frame flush boundary.
    Pending,
    /// Decoding `.aeworld` and missing assets on background `rayon` workers (`0.00..0.90`).
    Preloading,
    /// Background decode finished and `StagingAssetPins` are acquired (`0.90`).
    ReadyToActivate,
    /// Uploading buffers/textures and compiling sliced shaders on the main thread (`0.90..0.98`).
    UploadingGpu,
    /// Executing canonical teardown, dimension/env sync, spawn, and lifecycle hooks (`0.98..1.00`).
    Activating,
    /// Scene load or unload completed cleanly (`1.00`).
    Completed,
    /// Preempted by `last-Single-wins`, explicit `CancelOp`, or unload-during-preload.
    Cancelled,
    /// Terminated with a typed error without tearing down the live scene.
    Failed(SceneErrorCode),
}

impl SceneOpState {
    /// Returns `true` if the operation is still active (not `Completed`, `Cancelled`, or `Failed`).
    #[inline]
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Pending
                | Self::Preloading
                | Self::ReadyToActivate
                | Self::UploadingGpu
                | Self::Activating
        )
    }

    /// Returns a compact numeric ABI tag (`0..=7`) for lossless C-ABI/WASM status queries.
    #[inline]
    #[must_use]
    pub const fn to_abi_code(self) -> u32 {
        match self {
            Self::Pending => 0,
            Self::Preloading => 1,
            Self::ReadyToActivate => 2,
            Self::UploadingGpu => 3,
            Self::Activating => 4,
            Self::Completed => 5,
            Self::Cancelled => 6,
            Self::Failed(_) => 7,
        }
    }
}

/// Typed failure codes surfaced by scene resolution, validation, unloading, and session quotas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneErrorCode {
    /// Requested alias, build index, or VFS archive was not found.
    NotFound,
    /// Target path failed traversal, length, or `.aeworld` extension validation.
    InvalidPath,
    /// Archive failed header, CRC32, entity limit, or binary decode checks.
    DecodeFailed,
    /// Scene domain (`is_2d`) conflicted with an explicit dimension expectation.
    DimensionMismatch,
    /// Attempted to unload the final remaining loaded scene.
    CannotUnloadLastScene,
    /// Referenced [`SceneHandle`] is invalid or not currently loaded.
    SceneNotLoaded,
    /// Operation was cancelled prior to activation.
    Cancelled,
    /// `SessionStore` or `travel_params` exceeded configured key or byte quotas.
    QuotaExceeded,
}

/// Typed cross-scene value retained inside [`super::SessionStore`] and travel parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionValue {
    /// Boolean flag.
    Bool(bool),
    /// Lossless signed 64-bit integer.
    Int(i64),
    /// IEEE-754 finite double-precision float.
    Float(f64),
    /// UTF-8 string value (bounded by [`MAX_SESSION_VALUE_BYTES`]).
    String(String),
    /// Finite 3D float vector value.
    Vec3([f32; 3]),
    /// Raw opaque byte slice (bounded by [`MAX_SESSION_VALUE_BYTES`]).
    Bytes(Vec<u8>),
}

impl SessionValue {
    /// Returns the approximate byte footprint accounted against [`MAX_SESSION_STORE_BYTES`].
    #[must_use]
    pub fn byte_len(&self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::Int(_) | Self::Float(_) => 8,
            Self::Vec3(_) => 12,
            Self::String(s) => s.len(),
            Self::Bytes(b) => b.len(),
        }
    }

    /// Validates that variable-length payloads stay within [`MAX_SESSION_VALUE_BYTES`].
    #[must_use]
    pub fn is_within_value_limit(&self) -> bool {
        self.byte_len() <= MAX_SESSION_VALUE_BYTES
    }

    /// Returns a zero-copy borrowed [`SessionValueRef`] view over `self`.
    #[must_use]
    pub fn as_ref(&self) -> SessionValueRef<'_> {
        match self {
            Self::Bool(v) => SessionValueRef::Bool(*v),
            Self::Int(v) => SessionValueRef::Int(*v),
            Self::Float(v) => SessionValueRef::Float(*v),
            Self::String(s) => SessionValueRef::String(s.as_str()),
            Self::Vec3(v) => SessionValueRef::Vec3(*v),
            Self::Bytes(b) => SessionValueRef::Bytes(b.as_slice()),
        }
    }
}

/// Zero-copy borrowed view over a [`SessionValue`] inside read caches without heap cloning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SessionValueRef<'a> {
    /// Boolean flag.
    Bool(bool),
    /// Lossless signed 64-bit integer.
    Int(i64),
    /// IEEE-754 double-precision float.
    Float(f64),
    /// Borrowed UTF-8 string slice.
    String(&'a str),
    /// 3D float vector value.
    Vec3([f32; 3]),
    /// Borrowed opaque byte slice.
    Bytes(&'a [u8]),
}

impl<'a> SessionValueRef<'a> {
    /// Materializes an owned [`SessionValue`] copy when callers need to persist or mutate the value.
    #[must_use]
    pub fn to_owned_value(self) -> SessionValue {
        match self {
            Self::Bool(v) => SessionValue::Bool(v),
            Self::Int(v) => SessionValue::Int(v),
            Self::Float(v) => SessionValue::Float(v),
            Self::String(s) => SessionValue::String(s.to_owned()),
            Self::Vec3(v) => SessionValue::Vec3(v),
            Self::Bytes(b) => SessionValue::Bytes(b.to_vec()),
        }
    }
}

/// Validated descriptor for queuing a scene load command from scripting backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneLoadRequest {
    /// Lossless monotonic operation identifier (`1..=i64::MAX`).
    pub op_id: SceneOpId,
    /// Target alias, build index, or sanitized VFS `.aeworld` path.
    pub target: SceneTargetRef,
    /// Replacement (`Single`) or overlay (`Additive`) load semantics.
    pub mode: SceneLoadMode,
    /// When `true`, decodes off-thread via background VFS preload + sliced GPU upload.
    pub async_preload: bool,
    /// Activation gate controlling entry into GPU upload / activation for async preloads.
    pub allow_activation: bool,
    /// Routes `A -> TransitionScene -> B` when manifest defines `transition_scene`.
    pub use_transition_scene: bool,
}

/// Read-only operation snapshot exposed to scripts through [`super::SceneReadCache`].
#[derive(Debug, Clone, PartialEq)]
pub struct SceneOpSnapshot {
    /// Lossless monotonic operation identifier (`1..=i64::MAX`).
    pub op_id: SceneOpId,
    /// Current lifecycle state.
    pub state: SceneOpState,
    /// Normalized progress across `[0.0, 1.0]`.
    pub progress: f32,
    /// Whether the operation may enter GPU upload / activation once preloaded.
    pub allow_activation: bool,
    /// Populated when `state` is [`SceneOpState::Failed`].
    pub error_code: Option<SceneErrorCode>,
    /// Resolved VFS-relative target path (or raw query text when resolution failed).
    pub target_path: String,
    /// Assigned runtime scene handle once activated (`SceneHandle::INVALID` until then).
    pub scene_handle: SceneHandle,
}

/// Compact read-only summary of one loaded scene exposed through [`super::SceneReadCache`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneSummary {
    /// Unique lossless runtime handle (`1..=i64::MAX`).
    pub handle: SceneHandle,
    /// Logical scene alias or filename stem.
    pub name: String,
    /// Sanitized VFS-relative `.aeworld` path.
    pub path: String,
    /// `true` for 2D scenes, `false` for 3D scenes.
    pub is_2d: bool,
    /// `true` when this scene is currently the active scene.
    pub is_active: bool,
    /// Number of non-persistent entities currently spawned in this scene.
    pub entity_count: usize,
}

/// Validates and normalizes a script-supplied VFS `.aeworld` path against length, control-char,
/// traversal, absolute-root, and extension rules.
///
/// Returns `None` if `raw` exceeds [`MAX_SCENE_PATH_LEN`] or fails [`sanitize_scene_virtual_path`].
#[must_use]
pub fn sanitize_scene_path(raw: &str) -> Option<String> {
    if raw.len() > MAX_SCENE_PATH_LEN {
        return None;
    }
    sanitize_scene_virtual_path(raw).ok()
}

/// Validates a script-supplied logical scene alias name, rejecting empty inputs, control
/// characters, and strings exceeding [`MAX_SCENE_PATH_LEN`].
#[must_use]
pub fn sanitize_scene_alias(raw: &str) -> Option<String> {
    if raw.len() > MAX_SCENE_PATH_LEN || raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Validates a [`SceneTargetRef`] across alias, VFS path, and build-index variants.
#[must_use]
pub fn sanitize_scene_target(target: SceneTargetRef) -> Option<SceneTargetRef> {
    match target {
        SceneTarget::ByName(name) => sanitize_scene_alias(&name).map(SceneTarget::ByName),
        SceneTarget::ByPath(path) => sanitize_scene_path(&path).map(SceneTarget::ByPath),
        SceneTarget::ByBuildIndex(idx) => Some(SceneTarget::ByBuildIndex(idx)),
    }
}

/// Parses a script-supplied scene target string into [`SceneTarget::ByPath`] when ending in
/// `.aeworld` (ASCII case-insensitive) or [`SceneTarget::ByName`] otherwise, returning `None`
/// if validation fails.
#[must_use]
pub fn parse_scene_target_str(raw: &str) -> Option<SceneTargetRef> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.to_ascii_lowercase().ends_with(".aeworld") {
        sanitize_scene_path(trimmed).map(SceneTarget::ByPath)
    } else {
        sanitize_scene_alias(trimmed).map(SceneTarget::ByName)
    }
}

/// Validates a session or travel-parameter key against emptiness, whitespace-only input, control
/// characters, and [`MAX_SESSION_KEY_LEN`], trimming leading and trailing whitespace consistently
/// with [`sanitize_scene_alias`].
#[must_use]
pub fn sanitize_session_key(raw: &str) -> Option<String> {
    if raw.len() > MAX_SESSION_KEY_LEN || raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Validates a [`SessionValue`] against byte limits ([`MAX_SESSION_VALUE_BYTES`]) and
/// non-finite IEEE-754 floating-point values (`NaN`/`Inf`).
#[must_use]
pub fn sanitize_session_value(value: SessionValue) -> Option<SessionValue> {
    if !value.is_within_value_limit() {
        return None;
    }
    match value {
        SessionValue::Float(v) if !v.is_finite() => None,
        SessionValue::Vec3(v) if !(v[0].is_finite() && v[1].is_finite() && v[2].is_finite()) => {
            None
        }
        other => Some(other),
    }
}

/// Validates a [`SceneLoadRequest`], requiring a valid lossless `op_id` and sanitized `target`.
#[must_use]
pub fn sanitize_scene_load_request(req: SceneLoadRequest) -> Option<SceneLoadRequest> {
    if !req.op_id.is_valid() {
        return None;
    }
    let target = sanitize_scene_target(req.target)?;
    Some(SceneLoadRequest { target, ..req })
}
