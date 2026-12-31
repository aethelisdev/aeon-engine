// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `#![no_std]` WebAssembly guest scripting SDK for Aeon Engine.
//!
//! Provides zero-ABI `FrameContext` slab reads, batched transform exchange, deterministic host
//! timers (`timer::after`, `timer::every`, `#[aeon_sequence]`), physics/scene queries,
//! `#[track_caller]` logging, debug geometry drawing, and binary snapshot codecs.

#![no_std]

extern crate alloc;
extern crate self as aeon_wasm_sdk;

pub mod animator;
pub mod ffi;
pub mod gameplay;
pub mod line;
pub mod physics_2d;
pub mod prelude;
pub mod runtime;
pub mod scene;
pub mod session;
pub mod sprite;
pub mod timer;
pub mod ui;
pub mod wire;
pub mod world;

pub use aeon_wasm_sdk_macros::aeon_sequence;
pub use animator::{
    AnimationWindowPhase, anim_clear_warp_target, anim_clip_duration, anim_clip_duration_by_hash,
    anim_crossfade, anim_get_bool, anim_get_curve, anim_get_float, anim_get_int, anim_is_finished,
    anim_is_in_state, anim_is_paused, anim_is_transitioning, anim_loop_count, anim_name_hash,
    anim_next_state_hash, anim_next_state_name_into, anim_normalized_time, anim_play,
    anim_reset_trigger, anim_set_bool, anim_set_float, anim_set_int, anim_set_speed,
    anim_set_trigger, anim_set_warp_target, anim_state_effective_duration,
    anim_state_effective_duration_by_hash, anim_state_hash, anim_state_name_into,
    anim_total_normalized_time, anim_transition_progress, montage_jump_to_section, montage_play,
    montage_set_next_section, montage_stop,
};
pub use ffi::{
    BatchTransformEntry, BatchVelocityEntry, FrameContext, LightParams, RaycastHit, RaycastHit2D,
};
pub use gameplay::{
    KeyCode, MouseButton, add_force, apply_impulse, debug, emit_named_event, get_axis,
    get_camera_fov, get_light_params, get_linear_velocity, is_action_just_pressed,
    is_action_just_released, is_action_pressed, is_key_just_pressed, is_key_pressed,
    is_mouse_button_pressed, log_error, log_info, log_warn, move_character, physics_overlap_sphere,
    physics_raycast, play_audio, set_angular_velocity, set_camera_fov, set_cursor_locked,
    set_light_params, set_pbr_params, set_ui_progress, set_ui_text, set_velocity, set_visible,
};
pub use line::{
    line_bake_to_collider_2d, line_bake_to_model, line_set_closed_loop,
    line_set_emissive_intensity, line_set_enabled, line_set_point, line_set_points,
    line_set_points_2d, line_set_sorting, line_set_uv_scroll, line_set_width_multiplier,
};
pub use physics_2d::{
    Physics2DFilter, add_force_2d, add_force_at_point_2d, add_torque_2d, apply_angular_impulse_2d,
    apply_impulse_2d, apply_impulse_at_point_2d, box_cast_2d, break_joint_2d, circle_cast_2d,
    closest_point_2d, distance_2d, get_angular_velocity_2d, get_joint_reaction_2d, get_position_2d,
    get_rotation_2d, get_target_joint_2d, get_velocity_2d, ignore_collision_2d, is_grounded_2d,
    is_sleeping_2d, is_touching_2d, linecast_2d, move_character_2d, move_pose_2d, move_position_2d,
    move_rotation_2d, overlap_circle_2d, overlap_point_2d, physics_2d_step, raycast_2d,
    set_drop_through_2d, set_simulated_2d, set_target_joint_2d, set_velocity_2d, sleep_2d,
    time_since_grounded_2d, wake_up_2d,
};
pub use runtime::{WasmHeapAllocator, on_wasm_panic};
pub use sprite::{
    SpriteDrawMode, sprite_get_draw_mode, sprite_get_enabled, sprite_get_flip_x, sprite_get_flip_y,
    sprite_get_order_in_layer, sprite_get_size, sprite_get_sliced_borders,
    sprite_get_sorting_layer, sprite_get_texture_id, sprite_get_tint, sprite_get_uv_rect,
    sprite_set_draw_mode, sprite_set_enabled, sprite_set_flip, sprite_set_flip_x,
    sprite_set_flip_y, sprite_set_order_in_layer, sprite_set_size, sprite_set_sorting,
    sprite_set_sorting_layer, sprite_set_texture, sprite_set_texture_raw, sprite_set_tint,
    sprite_set_uv_rect,
};
pub use ui::{
    ui_action_trigger, ui_anim_play, ui_anim_stop, ui_flow_depth, ui_flow_is_open, ui_flow_pop,
    ui_flow_push, ui_flow_replace, ui_flow_top, ui_focus_get, ui_focus_set, ui_focus_set_player,
    ui_layer_pop, ui_layer_push, ui_list_scroll_to, ui_list_set_count, ui_locale_get,
    ui_locale_set, ui_theme_get, ui_theme_set, ui_vm_collection_clear, ui_vm_collection_len,
    ui_vm_collection_push, ui_vm_collection_remove, ui_vm_get_bool, ui_vm_get_color,
    ui_vm_get_float, ui_vm_get_int, ui_vm_get_string, ui_vm_get_string_into, ui_vm_set_bool,
    ui_vm_set_color, ui_vm_set_float, ui_vm_set_int, ui_vm_set_string, ui_widget_get_bool,
    ui_widget_get_float, ui_widget_get_string, ui_widget_set_bool, ui_widget_set_color,
    ui_widget_set_float, ui_widget_set_string, ui_widget_set_visible,
};
pub use wire::{
    PropertyDescriptor, PropertyKind, PropertySchemaEncoder, PropertyValue, StateSnapshotReader,
    StateSnapshotWriter,
};
pub use world::{
    Entity, Symbol, batch_get_transforms, batch_get_velocities, batch_set_transforms,
    batch_set_velocities, call_script, despawn, find_by_guid, find_by_tag, find_player,
    frame_context, frame_context_ptr, get_children, get_parent, get_position, get_rotation_quat,
    get_scale, get_script_property, get_world_position, host_scratch_ptr, instantiate_prefab,
    intern, is_alive, look_at, set_parent, set_position, set_rotation_euler, set_rotation_quat,
    set_scale, set_tick_hooks, spawn_empty, spawn_prefab, translate,
};
