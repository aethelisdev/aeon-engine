// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular, zero-unsafe scripting host core uniting deterministic cross-entity scheduling,
//! integer symbol interning, host-side timers and signals, schema-resilient reload snapshots,
//! and subsystem command flushing across runtime backends.

pub mod backend;
pub mod command_flush;
pub mod extensions;
pub mod host_bridge;
pub mod manager;
pub mod scheduler;
pub mod shard;
pub mod symbols;
pub mod types;

#[cfg(test)]
mod animator_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod tests;

pub use ae_plugin_api::MIN_COLLIDER_EXTENT_2D;
pub use backend::{ScriptBackend, ScriptInstance};
pub use command_flush::{
    PlatformSpawnOutcome, ScriptFlushReport, ScriptPlatformExecutor, flush_script_commands,
};
pub use extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
pub use host_bridge::{
    AnimationWindowPhase, AnimatorBlend1DSample, AnimatorDirectChannelSample, AnimatorReadCache,
    AnimatorScriptAction, AnimatorScriptCommand, AnimatorScriptEvent, AnimatorStateDurationSource,
    AnimatorStatePhase, AnimatorStateTimingSnapshot, AnimatorSymbolAction, AnimatorWriteShadow,
    AudioReadCache, AudioScriptCommand, AudioWriteShadow, DynamicJointKind2D,
    DynamicJointScriptSpec2D, EntityAnimatorSnapshot, EntityAwakeEvent, EntityDestroyEvent,
    FeelReadCache, FeelScriptCommand, LayerAnimatorStateSnapshot, LineEntityShadow, LineReadCache,
    LineScriptCommand, LineSnapshot, LineWriteShadow, MAX_DYNAMIC_JOINT_EPOCH,
    MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ, MAX_LINE_POINTS_PER_CALL,
    MAX_RECYCLED_LINE_POINT_BUFFERS, MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS,
    MAX_SESSION_STORE_BYTES, MAX_SESSION_VALUE_BYTES, MAX_TRACKED_SCENE_OPS, MAX_UI_FOCUS_PLAYERS,
    Physics2DBodyShadow, Physics2DBodySnapshot, Physics2DColliderShadow, Physics2DColliderSnapshot,
    Physics2DOverlapHit, Physics2DQueryBackend, Physics2DQueryFilter, Physics2DRayHit,
    Physics2DReadCache, Physics2DScriptCommand, Physics2DWriteShadow, PlayerLookupCache, QUERY_ALL,
    QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY, QueuedAnimatorCommand, ResolvedSpriteTexture,
    SPRITE_MAX_HDR_RGB, SPRITE_UV_DEGENERATE_EPSILON, SceneErrorCode, SceneLoadRequest,
    SceneOpSnapshot, SceneOpState, SceneReadCache, SceneScriptCommand, SceneScriptEvent,
    SceneSummary, SceneTargetRef, ScriptCommand, ScriptDirectOutput, ScriptHostContext,
    ScriptHostOutput, ScriptReadView, SessionStore, SessionValue, SessionValueRef,
    SpriteEntityShadow, SpriteReadCache, SpriteScriptCommand, SpriteSnapshot,
    SpriteTextureResolver, SpriteWriteShadow, UiReadCache, UiScriptCommand, UiScriptDragKind,
    UiScriptEvent, UiScriptLayerKind, UiScriptPropKind, UiScriptValue, UiVirtualListSnapshot,
    UiWriteShadow, allocate_dynamic_joint_token, animator_name_hash, audio_channel_hash,
    decode_asset_handle_u64, encode_asset_handle_u64, is_valid_sensor_mode,
    pack_dynamic_joint_token, parse_scene_target_str, resolve_anim_clip_duration,
    resolve_anim_effective_duration, resolve_anim_float, resolve_anim_is_paused,
    resolve_audio_channel_playing, resolve_body_snapshot, resolve_collider_enabled,
    resolve_collider_offset, resolve_collider_size, resolve_collider_snapshot,
    resolve_gravity_scale, resolve_joint_alive, resolve_line_snapshot, resolve_sprite_snapshot,
    resolve_ui_collection_len, resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale,
    resolve_ui_screen_depth, resolve_ui_theme, resolve_ui_top_screen,
    resolve_ui_virtual_list_count, resolve_ui_vm_prop, resolve_ui_vm_prop_ref,
    resolve_ui_widget_prop, resolve_ui_widget_prop_ref, sanitize_audio_pitch,
    sanitize_audio_volume, sanitize_camera_shake, sanitize_hitstop, sanitize_line_emissive,
    sanitize_line_point, sanitize_line_points_2d, sanitize_line_points_3d, sanitize_line_tolerance,
    sanitize_line_uv_scroll, sanitize_line_width, sanitize_scene_alias,
    sanitize_scene_load_request, sanitize_scene_path, sanitize_scene_target, sanitize_session_key,
    sanitize_session_value, sanitize_sprite_tint, sanitize_time_scale, sanitize_ui_color,
    validate_line_points_2d, validate_line_points_3d, validate_sprite_draw_mode,
    validate_sprite_size, validate_sprite_uv_rect,
};
pub use manager::{
    EntityScriptAttachmentSnapshot, ScriptHostRuntime, ScriptManager, ScriptTickInputs,
};
pub use scheduler::{HostScheduler, HostSignal, HostTimer, ScriptScheduleKey};
pub use shard::{
    InstanceOutputSpan, InstanceSpanOutcome, ShardMergeTarget, ShardSignalOp, ShardSpanCursor,
    ShardTimerOp, WorkerOutputShard, merge_worker_shards,
};
pub use symbols::{SHARD_LOCAL_SYMBOL_BIT, SymbolId, SymbolInterner};
pub use types::{
    ContactPhase, JointBrokenScriptEvent2D, MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptBudgetSnapshot,
    ScriptCollisionEvent, ScriptCustomCall, ScriptDebugShape, ScriptLifecyclePhase, ScriptLogEntry,
    ScriptLogLevel, ScriptPerFileTelemetry, ScriptPropertyDescriptor, ScriptPropertyKind,
    ScriptRuntimeStatus, ScriptStateSnapshot, ScriptTriggerEvent, WasmVmPreference,
};
