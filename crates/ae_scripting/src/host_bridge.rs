// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe engine read/command bridge exposed to all scripting backends without raw ECS pointers.

pub mod animator;
pub mod audio;
pub mod commands;
pub mod physics_2d;
pub mod read_queries;
pub(crate) mod sorted_table;
pub mod sprite;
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
pub use sprite::{
    ResolvedSpriteTexture, SPRITE_MAX_HDR_RGB, SPRITE_UV_DEGENERATE_EPSILON, SpriteEntityShadow,
    SpriteReadCache, SpriteScriptCommand, SpriteSnapshot, SpriteTextureResolver, SpriteWriteShadow,
    decode_asset_handle_u64, encode_asset_handle_u64, resolve_sprite_snapshot,
    sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size, validate_sprite_uv_rect,
};
pub use write_context::{ScriptDirectOutput, ScriptHostContext, ScriptHostOutput};
