// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe engine read/command bridge exposed to all scripting backends without raw ECS pointers.

pub mod animator;
pub mod audio;
pub mod commands;
pub mod feel;
pub mod line;
pub mod physics_2d;
pub mod read_queries;
pub mod scene;
pub(crate) mod sorted_table;
pub mod sprite;
pub mod ui;
pub mod write_context;

pub use animator::{
    AnimationWindowPhase, AnimatorBlend1DSample, AnimatorDirectChannelSample, AnimatorReadCache,
    AnimatorScriptAction, AnimatorScriptCommand, AnimatorScriptEvent, AnimatorStateDurationSource,
    AnimatorStatePhase, AnimatorStateTimingSnapshot, AnimatorSymbolAction, AnimatorWriteShadow,
    EntityAnimatorSnapshot, LayerAnimatorStateSnapshot, QueuedAnimatorCommand, animator_name_hash,
    resolve_anim_clip_duration, resolve_anim_effective_duration, resolve_anim_float,
    resolve_anim_is_paused,
};
pub use audio::{
    AudioReadCache, AudioScriptCommand, AudioWriteShadow, audio_channel_hash,
    resolve_audio_channel_playing, sanitize_audio_pitch, sanitize_audio_volume,
};
pub use commands::{PlayerLookupCache, ScriptCommand, ScriptPropertyLookup, ScriptReadView};
pub use feel::{
    FeelReadCache, FeelScriptCommand, sanitize_camera_shake, sanitize_hitstop, sanitize_time_scale,
};
pub use line::{
    LineEntityShadow, LineReadCache, LineScriptCommand, LineSnapshot, LineWriteShadow,
    MAX_LINE_POINTS_PER_CALL, MAX_RECYCLED_LINE_POINT_BUFFERS, resolve_line_snapshot,
    sanitize_line_emissive, sanitize_line_point, sanitize_line_points_2d, sanitize_line_points_3d,
    sanitize_line_tolerance, sanitize_line_uv_scroll, sanitize_line_width, validate_line_points_2d,
    validate_line_points_3d,
};
pub use physics_2d::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, MAX_DYNAMIC_JOINT_EPOCH, MAX_DYNAMIC_JOINT_LANE,
    MAX_DYNAMIC_JOINT_SEQ, Physics2DBodyShadow, Physics2DBodySnapshot, Physics2DColliderShadow,
    Physics2DColliderSnapshot, Physics2DOverlapHit, Physics2DQueryBackend, Physics2DQueryFilter,
    Physics2DRayHit, Physics2DReadCache, Physics2DScriptCommand, Physics2DWriteShadow, QUERY_ALL,
    QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY, allocate_dynamic_joint_token, is_valid_sensor_mode,
    pack_dynamic_joint_token, resolve_body_snapshot, resolve_collider_enabled,
    resolve_collider_offset, resolve_collider_size, resolve_collider_snapshot,
    resolve_gravity_scale, resolve_joint_alive,
};
pub use scene::{
    EntityAwakeEvent, EntityDestroyEvent, MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN,
    MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES, MAX_SESSION_VALUE_BYTES, MAX_TRACKED_SCENE_OPS,
    SceneErrorCode, SceneLoadRequest, SceneOpSnapshot, SceneOpState, SceneReadCache,
    SceneScriptCommand, SceneScriptEvent, SceneSummary, SceneTargetRef, SessionStore, SessionValue,
    SessionValueRef, parse_scene_target_str, sanitize_scene_alias, sanitize_scene_load_request,
    sanitize_scene_path, sanitize_scene_target, sanitize_session_key, sanitize_session_value,
};
pub use sprite::{
    ResolvedSpriteTexture, SPRITE_MAX_HDR_RGB, SPRITE_UV_DEGENERATE_EPSILON, SpriteEntityShadow,
    SpriteReadCache, SpriteScriptCommand, SpriteSnapshot, SpriteTextureResolver, SpriteWriteShadow,
    decode_asset_handle_u64, encode_asset_handle_u64, resolve_sprite_snapshot,
    sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size, validate_sprite_uv_rect,
};
pub use ui::{
    MAX_UI_FOCUS_PLAYERS, UiReadCache, UiScriptCommand, UiScriptDragKind, UiScriptEvent,
    UiScriptLayerKind, UiScriptPropKind, UiScriptValue, UiVirtualListSnapshot, UiWriteShadow,
    resolve_ui_collection_len, resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale,
    resolve_ui_screen_depth, resolve_ui_theme, resolve_ui_top_screen,
    resolve_ui_virtual_list_count, resolve_ui_vm_prop, resolve_ui_vm_prop_ref,
    resolve_ui_widget_prop, resolve_ui_widget_prop_ref, sanitize_ui_color,
};
pub use write_context::{ScriptDirectOutput, ScriptHostContext, ScriptHostOutput};
