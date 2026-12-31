// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standard prelude re-exporting all common SDK types, functions, and buffer export macro.

pub use crate::aeon_sequence;
pub use crate::animator::{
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
pub use crate::export_runtime_buffers;
pub use crate::ffi::{
    BatchTransformEntry, BatchVelocityEntry, FrameContext, LightParams, RaycastHit, RaycastHit2D,
};
pub use crate::gameplay::{
    KeyCode, MouseButton, add_force, apply_impulse, audio_channel_id, debug, emit_named_event,
    get_axis, get_camera_fov, get_light_params, get_linear_velocity, is_action_just_pressed,
    is_action_just_released, is_action_pressed, is_audio_channel_playing, is_key_just_pressed,
    is_key_pressed, is_mouse_button_pressed, log_error, log_info, log_warn, move_character,
    physics_overlap_sphere, physics_raycast, play_audio, play_audio_channel, set_angular_velocity,
    set_audio_channel_pitch, set_audio_channel_volume, set_camera_fov, set_cursor_locked,
    set_light_params, set_pbr_params, set_ui_progress, set_ui_text, set_velocity, set_visible,
    stop_audio_channel,
};
pub use crate::line::{
    line_bake_to_collider_2d, line_bake_to_model, line_set_closed_loop,
    line_set_emissive_intensity, line_set_enabled, line_set_point, line_set_points,
    line_set_points_2d, line_set_sorting, line_set_uv_scroll, line_set_width_multiplier,
};
pub use crate::physics_2d::{
    JointAttachDescV1, Physics2DFilter, QUERY_ALL, QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY,
    WASM_JOINT_DESC_V1_BYTES, WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_BREAK_TORQUE,
    WASM_JOINT_FLAG_DISTANCE_BOUNDS, WASM_JOINT_FLAG_LIMITS, WASM_JOINT_FLAG_LOCAL_ANCHOR_B,
    WASM_JOINT_FLAG_MOTOR, WASM_JOINT_FLAG_SPRING, WASM_JOINT_FLAG_TARGET_POINT,
    WASM_JOINT_KIND_DISTANCE, WASM_JOINT_KIND_FIXED, WASM_JOINT_KIND_REVOLUTE,
    WASM_JOINT_KIND_SPRING, WASM_JOINT_KIND_TARGET, add_force_2d, add_force_at_point_2d,
    add_torque_2d, apply_angular_impulse_2d, apply_impulse_2d, apply_impulse_at_point_2d,
    attach_joint_2d, box_cast_2d, break_joint_2d, circle_cast_2d, closest_point_2d,
    detach_joint_2d, distance_2d, get_angular_velocity_2d, get_collider_2d_enabled,
    get_collider_2d_offset, get_collider_2d_size, get_gravity_scale_2d, get_joint_reaction_2d,
    get_position_2d, get_rotation_2d, get_target_joint_2d, get_velocity_2d, ignore_collision_2d,
    is_grounded_2d, is_joint_2d_alive, is_sleeping_2d, is_touching_2d, linecast_2d,
    move_character_2d, move_pose_2d, move_position_2d, move_rotation_2d, overlap_box_2d,
    overlap_capsule_2d, overlap_circle_2d, overlap_point_2d, physics_2d_step, raycast_2d,
    set_collider_2d_enabled, set_collider_2d_offset, set_collider_2d_size, set_drop_through_2d,
    set_gravity_scale_2d, set_joint_motor_2d, set_simulated_2d, set_target_joint_2d,
    set_target_joint_slot_2d, set_velocity_2d, sleep_2d, time_since_grounded_2d, wake_up_2d,
};
pub use crate::runtime::{WasmHeapAllocator, on_wasm_panic};
pub use crate::scene;
pub use crate::session;
pub use crate::sprite::{
    SpriteDrawMode, sprite_get_draw_mode, sprite_get_enabled, sprite_get_flip_x, sprite_get_flip_y,
    sprite_get_order_in_layer, sprite_get_size, sprite_get_sliced_borders,
    sprite_get_sorting_layer, sprite_get_texture_id, sprite_get_tint, sprite_get_uv_rect,
    sprite_set_draw_mode, sprite_set_enabled, sprite_set_flip, sprite_set_flip_x,
    sprite_set_flip_y, sprite_set_order_in_layer, sprite_set_size, sprite_set_sorting,
    sprite_set_sorting_layer, sprite_set_texture, sprite_set_texture_raw, sprite_set_tint,
    sprite_set_uv_rect,
};
pub use crate::timer::{self, SequenceState};
pub use crate::ui::{
    ui_flow_depth, ui_flow_is_open, ui_flow_pop, ui_flow_push, ui_flow_replace, ui_flow_top,
    ui_flow_top_into, ui_focus_get, ui_focus_set, ui_focus_set_player, ui_layer_pop, ui_layer_push,
    ui_list_scroll_to, ui_list_set_count, ui_locale_get, ui_locale_set, ui_theme_get, ui_theme_set,
    ui_vm_collection_clear, ui_vm_collection_len, ui_vm_collection_push, ui_vm_collection_remove,
    ui_vm_get_bool, ui_vm_get_color, ui_vm_get_float, ui_vm_get_int, ui_vm_get_string,
    ui_vm_get_string_into, ui_vm_set_bool, ui_vm_set_color, ui_vm_set_float, ui_vm_set_int,
    ui_vm_set_string, ui_widget_get_bool, ui_widget_get_float, ui_widget_get_string,
    ui_widget_get_string_into, ui_widget_set_bool, ui_widget_set_color, ui_widget_set_float,
    ui_widget_set_string, ui_widget_set_visible,
};
pub use crate::wire::{
    PropertyDescriptor, PropertyKind, PropertySchemaEncoder, PropertyValue, StateSnapshotReader,
    StateSnapshotWriter, decode_property_assignment, decode_property_assignment_ptr,
    read_guest_str, write_property_value_into_guest,
};
pub use crate::world::{
    Entity, Symbol, batch_get_transforms, batch_get_velocities, batch_set_transforms,
    batch_set_velocities, call_script, despawn, find_by_guid, find_by_tag, find_player,
    frame_context, frame_context_ptr, get_children, get_parent, get_position, get_rotation_quat,
    get_scale, get_script_property, get_world_position, host_scratch_ptr, instantiate_prefab,
    intern, is_alive, look_at, set_parent, set_position, set_rotation_euler, set_rotation_quat,
    set_scale, set_tick_hooks, spawn_empty, spawn_prefab, translate,
};

/// Exports `ae_frame_context_ptr` and `ae_host_scratch_ptr` in guest scripts using the SDK's
/// zero-copy `FrameContext` slab and `16 KiB` host scratch buffer, and installs the `wasm32`
/// guest `#![no_std]` heap allocator and trap panic handler.
#[macro_export]
macro_rules! export_runtime_buffers {
    () => {
        #[cfg(target_arch = "wasm32")]
        #[global_allocator]
        static AE_WASM_ALLOCATOR: $crate::WasmHeapAllocator = $crate::WasmHeapAllocator::new();

        #[cfg(target_arch = "wasm32")]
        #[panic_handler]
        fn ae_wasm_panic_handler(info: &core::panic::PanicInfo<'_>) -> ! {
            $crate::on_wasm_panic(info)
        }

        /// Returns guest linear-memory pointer to the 48-byte zero-copy `FrameContext` slab.
        #[unsafe(no_mangle)]
        pub extern "C" fn ae_frame_context_ptr() -> i32 {
            $crate::frame_context_ptr()
        }

        /// Returns guest linear-memory pointer to the `16 KiB` host-guest transfer buffer.
        #[unsafe(no_mangle)]
        pub extern "C" fn ae_host_scratch_ptr() -> i32 {
            $crate::host_scratch_ptr()
        }
    };
}
