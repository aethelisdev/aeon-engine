// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single canonical table of all synchronous-world `"aeon"` C-ABI queries compiled uniformly
//! into either `Wasmi` resumable traps (`yield_query`) or `Wasmtime` async fiber waits.

/// Registers every `"aeon"` world/physics/input/script/animator query binding on `Wasmi` or
/// `Wasmtime` from one single table (`0` duplicate query definitions).
#[macro_export]
macro_rules! bind_aeon_query_imports {
    (
        backend: wasmi,
        linker: $linker:expr,
        caller: $caller_ty:ident,
        error: $err_ty:ty,
        state: $state_ty:ty,
        yield_fn: $yield_fn:path
    ) => {{
        $crate::aeon_query_catalog!(@wasmi $linker, $caller_ty, $err_ty, $state_ty, $yield_fn)
    }};
    (
        backend: wasmtime,
        linker: $linker:expr,
        await_unit: $await_unit:path,
        await_i32: $await_i32:path,
        await_u32: $await_u32:path,
        await_i64: $await_i64:path,
        await_u64: $await_u64:path,
        await_f32: $await_f32:path,
        await_f64: $await_f64:path
    ) => {{
        $crate::aeon_query_catalog!(
            @wasmtime $linker, $await_unit, $await_i32, $await_u32, $await_i64, $await_u64, $await_f32, $await_f64
        )
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_query_catalog {
    (@$mode:ident $($rest:tt)+) => {
        $crate::aeon_query_catalog_impl!(
            @$mode $($rest)+ ;
            queries {
                (
                    unit,
                    "ae_look_at",
                    (entity_bits: u64, tx: f32, ty: f32, tz: f32, ux: f32, uy: f32, uz: f32),
                    HostWorldQuery::LookAt {
                        entity_bits,
                        target: [tx, ty, tz],
                        up_hint: [ux, uy, uz],
                    }
                ),
                (i32, "ae_get_position", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetPosition { entity_bits, out_ptr }),
                (i32, "ae_get_world_position", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetWorldPosition { entity_bits, out_ptr }),
                (i32, "ae_get_rotation_quat", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetRotationQuat { entity_bits, out_ptr }),
                (i32, "ae_get_scale", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetScale { entity_bits, out_ptr }),
                (i64, "ae_get_parent", (entity_bits: u64), HostWorldQuery::GetParent { entity_bits }),
                (i32, "ae_get_children", (entity_bits: u64, out_ptr: i32, out_cap: i32), HostWorldQuery::GetChildren { entity_bits, out_ptr, out_cap }),
                (i32, "ae_batch_get_transforms", (ids_ptr: i32, out_ptr: i32, count: i32), HostWorldQuery::BatchGetTransforms { ids_ptr, out_ptr, count }),
                (i32, "ae_batch_get_velocities", (ids_ptr: i32, out_ptr: i32, count: i32), HostWorldQuery::BatchGetVelocities { ids_ptr, out_ptr, count }),
                (i32, "ae_get_linear_velocity", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetLinearVelocity { entity_bits, out_ptr }),
                (
                    i32,
                    "ae_physics_raycast",
                    (ox: f32, oy: f32, oz: f32, dx: f32, dy: f32, dz: f32, max_dist: f32, exclude_entity_bits: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::PhysicsRaycast {
                        origin: [ox, oy, oz],
                        direction: [dx, dy, dz],
                        max_dist,
                        exclude_entity_bits,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    }
                ),
                (
                    i32,
                    "ae_physics_overlap_sphere",
                    (cx: f32, cy: f32, cz: f32, radius: f32, exclude_sensors: i32, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::PhysicsOverlapSphere {
                        center: [cx, cy, cz],
                        radius,
                        exclude_sensors: exclude_sensors != 0,
                        out_ptr,
                        out_cap,
                    }
                ),
                (i32, "ae_get_light_params", (entity_bits: u64, out_ptr: i32), HostWorldQuery::GetLightParams { entity_bits, out_ptr }),
                (f32, "ae_get_camera_fov", (entity_bits: u64), HostWorldQuery::GetCameraFov { entity_bits }),
                (i32, "ae_is_alive", (entity_bits: u64), HostWorldQuery::IsAlive { entity_bits }),
                (i64, "ae_spawn_empty", (), HostWorldQuery::SpawnEmpty),
                (
                    i64,
                    "ae_spawn_prefab",
                    (path_sym: u32, x: f32, y: f32, z: f32),
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: None,
                    }
                ),
                (
                    i64,
                    "ae_instantiate_prefab",
                    (path_sym: u32, x: f32, y: f32, z: f32, qx: f32, qy: f32, qz: f32, qw: f32),
                    HostWorldQuery::SpawnPrefab {
                        path_sym,
                        position: [x, y, z],
                        rotation: Some([qx, qy, qz, qw]),
                    }
                ),
                (i64, "ae_find_player", (), HostWorldQuery::FindPlayer),
                (i64, "ae_find_by_guid", (guid_lo: u64, guid_hi: u64), HostWorldQuery::FindByGuid { guid_lo, guid_hi }),
                (i32, "ae_find_by_tag", (tag_sym: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::FindByTag { tag_sym, out_ptr, out_cap }),
                (i32, "ae_get_script_property", (entity_bits: u64, prop_sym: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::GetScriptProperty { entity_bits, prop_sym, out_ptr, out_cap }),
                (i32, "ae_call_script", (target_entity_bits: u64, script_sym: u32, fn_sym: u32, payload_ptr: i32, payload_len: i32), HostWorldQuery::CallScript { target_entity_bits, script_sym, fn_sym, payload_ptr, payload_len }),
                (i32, "ae_is_action_pressed", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 0 }),
                (i32, "ae_is_action_just_pressed", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 1 }),
                (i32, "ae_is_action_just_released", (action_sym: u32), HostWorldQuery::QueryAction { action_sym, mode: 2 }),
                (f32, "ae_get_axis", (axis_sym: u32), HostWorldQuery::GetAxis { axis_sym }),
                (i32, "ae_is_key_pressed", (key_code: u32), HostWorldQuery::QueryKey { key_code, just_pressed: false }),
                (i32, "ae_is_key_just_pressed", (key_code: u32), HostWorldQuery::QueryKey { key_code, just_pressed: true }),
                (i32, "ae_is_mouse_button_pressed", (button_code: u32), HostWorldQuery::IsMouseButtonPressed { button_code }),
                (i32, "ae_anim_get_bool", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetBool { entity_bits, name_sym }),
                (i32, "ae_anim_get_int", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetInt { entity_bits, name_sym }),
                (f32, "ae_anim_get_float", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetFloat { entity_bits, name_sym }),
                (f32, "ae_anim_get_curve", (entity_bits: u64, name_sym: u32), HostWorldQuery::AnimGetCurve { entity_bits, name_sym }),
                (i32, "ae_anim_is_in_state", (entity_bits: u64, layer_id: u32, state_sym: u32), HostWorldQuery::AnimIsInState { entity_bits, layer_id, state_sym }),
                (f32, "ae_anim_clip_duration_by_hash", (entity_bits: u64, layer_id: u32, state_hash: u64), HostWorldQuery::Animator(HostAnimatorQuery::ClipDurationByHash { entity_bits, layer_id, state_hash })),
                (f32, "ae_anim_state_effective_duration_by_hash", (entity_bits: u64, layer_id: u32, state_hash: u64), HostWorldQuery::Animator(HostAnimatorQuery::StateEffectiveDurationByHash { entity_bits, layer_id, state_hash })),
                (f32, "ae_anim_clip_duration", (entity_bits: u64, layer_id: u32, name_ptr: i32, name_len: i32), HostWorldQuery::Animator(HostAnimatorQuery::ClipDuration { entity_bits, layer_id, name_ptr, name_len })),
                (f32, "ae_anim_state_effective_duration", (entity_bits: u64, layer_id: u32, name_ptr: i32, name_len: i32), HostWorldQuery::Animator(HostAnimatorQuery::StateEffectiveDuration { entity_bits, layer_id, name_ptr, name_len })),
                (u64, "ae_anim_state_hash", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::StateHash { entity_bits, layer_id })),
                (u64, "ae_anim_next_state_hash", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::NextStateHash { entity_bits, layer_id })),
                (u32, "ae_anim_loop_count", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::LoopCount { entity_bits, layer_id })),
                (f64, "ae_anim_total_normalized_time", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::TotalNormalizedTime { entity_bits, layer_id })),
                (f32, "ae_anim_normalized_time", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::NormalizedTime { entity_bits, layer_id })),
                (f32, "ae_anim_transition_progress", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::TransitionProgress { entity_bits, layer_id })),
                (i32, "ae_anim_is_transitioning", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::IsTransitioning { entity_bits, layer_id })),
                (i32, "ae_anim_is_paused", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::IsPaused { entity_bits, layer_id })),
                (i32, "ae_anim_is_finished", (entity_bits: u64, layer_id: u32), HostWorldQuery::Animator(HostAnimatorQuery::IsFinished { entity_bits, layer_id })),
                (i32, "ae_anim_state_name", (entity_bits: u64, layer_id: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::Animator(HostAnimatorQuery::StateName { entity_bits, layer_id, out_ptr, out_cap })),
                (i32, "ae_anim_next_state_name", (entity_bits: u64, layer_id: u32, out_ptr: i32, out_cap: i32), HostWorldQuery::Animator(HostAnimatorQuery::NextStateName { entity_bits, layer_id, out_ptr, out_cap })),
                (i32, "ae_anim_play", (entity_bits: u64, layer_id: u32, name_ptr: i32, name_len: i32, normalized_time: f32), HostWorldQuery::Animator(HostAnimatorQuery::PlayState { entity_bits, layer_id, name_ptr, name_len, normalized_time })),
                (i32, "ae_anim_crossfade", (entity_bits: u64, layer_id: u32, name_ptr: i32, name_len: i32, duration_secs: f32), HostWorldQuery::Animator(HostAnimatorQuery::CrossfadeState { entity_bits, layer_id, name_ptr, name_len, duration_secs })),
                (i32, "ae_p2d_get_position", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetPosition { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_rotation", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetRotation { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_velocity", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetVelocity { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_angular_velocity", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetAngularVelocity { entity_bits, out_ptr })),
                (i32, "ae_p2d_is_sleeping", (entity_bits: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::IsSleeping { entity_bits })),
                (i32, "ae_p2d_is_grounded", (entity_bits: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::IsGrounded { entity_bits })),
                (f32, "ae_p2d_time_since_grounded", (entity_bits: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::TimeSinceGrounded { entity_bits })),
                (i32, "ae_p2d_get_target_joint", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetTargetJoint { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_joint_reaction", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetJointReaction { entity_bits, out_ptr })),
                (
                    i32,
                    "ae_p2d_raycast",
                    (ox: f32, oy: f32, dx: f32, dy: f32, max_dist: f32, layer_mask: u32, exclude_entity: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::Raycast {
                        origin: [ox, oy],
                        direction: [dx, dy],
                        max_dist,
                        layer_mask,
                        exclude_entity,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    })
                ),
                (
                    i32,
                    "ae_p2d_linecast",
                    (sx: f32, sy: f32, ex: f32, ey: f32, layer_mask: u32, exclude_entity: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::Linecast {
                        start: [sx, sy],
                        end: [ex, ey],
                        layer_mask,
                        exclude_entity,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    })
                ),
                (
                    i32,
                    "ae_p2d_circle_cast",
                    (ox: f32, oy: f32, radius: f32, dx: f32, dy: f32, max_dist: f32, layer_mask: u32, exclude_entity: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::CircleCast {
                        origin: [ox, oy],
                        radius,
                        direction: [dx, dy],
                        max_dist,
                        layer_mask,
                        exclude_entity,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    })
                ),
                (
                    i32,
                    "ae_p2d_box_cast",
                    (ox: f32, oy: f32, hx: f32, hy: f32, angle_rad: f32, dx: f32, dy: f32, max_dist: f32, layer_mask: u32, exclude_entity: u64, exclude_sensors: i32, out_hit_ptr: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::BoxCast {
                        origin: [ox, oy],
                        half_extents: [hx, hy],
                        angle_rad,
                        direction: [dx, dy],
                        max_dist,
                        layer_mask,
                        exclude_entity,
                        exclude_sensors: exclude_sensors != 0,
                        out_hit_ptr,
                    })
                ),
                (i32, "ae_p2d_get_collider_enabled", (entity_bits: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetColliderEnabled { entity_bits })),
                (i32, "ae_p2d_get_collider_size", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetColliderSize { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_collider_offset", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetColliderOffset { entity_bits, out_ptr })),
                (i32, "ae_p2d_get_gravity_scale", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::GetGravityScale { entity_bits, out_ptr })),
                (i64, "ae_p2d_attach_joint", (owner_bits: u64, target_bits: u64, desc_ptr: i32, desc_len: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::AttachDynamicJoint { owner_bits, target_bits, desc_ptr, desc_len })),
                (i32, "ae_p2d_is_joint_alive", (owner_bits: u64, slot_token: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::IsJointAlive { owner_bits, slot_token })),
                (
                    i32,
                    "ae_p2d_overlap_point",
                    (px: f32, py: f32, layer_mask: u32, sensor_mode: i32, exclude_entity: u64, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::OverlapPoint {
                        point: [px, py],
                        layer_mask,
                        sensor_mode,
                        exclude_entity,
                        out_ptr,
                        out_cap,
                    })
                ),
                (
                    i32,
                    "ae_p2d_overlap_circle",
                    (cx: f32, cy: f32, radius: f32, layer_mask: u32, sensor_mode: i32, exclude_entity: u64, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::OverlapCircle {
                        center: [cx, cy],
                        radius,
                        layer_mask,
                        sensor_mode,
                        exclude_entity,
                        out_ptr,
                        out_cap,
                    })
                ),
                (
                    i32,
                    "ae_p2d_overlap_box",
                    (cx: f32, cy: f32, hx: f32, hy: f32, angle_rad: f32, layer_mask: u32, sensor_mode: i32, exclude_entity: u64, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::OverlapBox {
                        center: [cx, cy],
                        half_extents: [hx, hy],
                        angle_rad,
                        layer_mask,
                        sensor_mode,
                        exclude_entity,
                        out_ptr,
                        out_cap,
                    })
                ),
                (
                    i32,
                    "ae_p2d_overlap_capsule",
                    (x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, layer_mask: u32, sensor_mode: i32, exclude_entity: u64, out_ptr: i32, out_cap: i32),
                    HostWorldQuery::Physics2D(HostPhysics2DQuery::OverlapCapsule {
                        p0: [x0, y0],
                        p1: [x1, y1],
                        radius,
                        layer_mask,
                        sensor_mode,
                        exclude_entity,
                        out_ptr,
                        out_cap,
                    })
                ),
                (i32, "ae_p2d_closest_point", (entity_bits: u64, px: f32, py: f32, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::ClosestPoint { entity_bits, point: [px, py], out_ptr })),
                (i32, "ae_p2d_distance", (entity_a: u64, entity_b: u64, out_ptr: i32), HostWorldQuery::Physics2D(HostPhysics2DQuery::Distance { entity_a, entity_b, out_ptr })),
                (i32, "ae_p2d_is_touching", (entity_a: u64, entity_b: u64), HostWorldQuery::Physics2D(HostPhysics2DQuery::IsTouching { entity_a, entity_b })),
                (i32, "ae_is_audio_channel_playing", (channel_id: u64), HostWorldQuery::IsAudioChannelPlaying { channel_id }),
                (i32, "ae_sprite_get_enabled", (entity_bits: u64), HostWorldQuery::Sprite(HostSpriteQuery::GetEnabled { entity_bits })),
                (i64, "ae_sprite_get_texture_id", (entity_bits: u64), HostWorldQuery::Sprite(HostSpriteQuery::GetTextureId { entity_bits })),
                (i32, "ae_sprite_get_size", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetSize { entity_bits, out_ptr })),
                (i32, "ae_sprite_get_draw_mode", (entity_bits: u64), HostWorldQuery::Sprite(HostSpriteQuery::GetDrawMode { entity_bits })),
                (i32, "ae_sprite_get_sliced_borders", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetSlicedBorders { entity_bits, out_ptr })),
                (i32, "ae_sprite_get_tint", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetTint { entity_bits, out_ptr })),
                (i32, "ae_sprite_get_flip_x", (entity_bits: u64), HostWorldQuery::Sprite(HostSpriteQuery::GetFlipX { entity_bits })),
                (i32, "ae_sprite_get_flip_y", (entity_bits: u64), HostWorldQuery::Sprite(HostSpriteQuery::GetFlipY { entity_bits })),
                (i32, "ae_sprite_get_sorting_layer", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetSortingLayer { entity_bits, out_ptr })),
                (i32, "ae_sprite_get_order_in_layer", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetOrderInLayer { entity_bits, out_ptr })),
                (i32, "ae_sprite_get_uv_rect", (entity_bits: u64, out_ptr: i32), HostWorldQuery::Sprite(HostSpriteQuery::GetUvRect { entity_bits, out_ptr })),
                (i32, "ae_sprite_set_texture", (entity_bits: u64, ptr: i32, len: i32), HostWorldQuery::Sprite(HostSpriteQuery::SetTexture { entity_bits, ptr, len })),
                (i32, "ae_ui_vm_get_bool", (vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32), HostWorldQuery::Ui(HostUiQuery::VmGetBool { vm_ptr, vm_len, prop_ptr, prop_len })),
                (i32, "ae_ui_vm_get_int", (vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, out_ptr: i32), HostWorldQuery::Ui(HostUiQuery::VmGetInt { vm_ptr, vm_len, prop_ptr, prop_len, out_ptr })),
                (i32, "ae_ui_vm_get_float", (vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, out_ptr: i32), HostWorldQuery::Ui(HostUiQuery::VmGetFloat { vm_ptr, vm_len, prop_ptr, prop_len, out_ptr })),
                (i32, "ae_ui_vm_get_string", (vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Ui(HostUiQuery::VmGetString { vm_ptr, vm_len, prop_ptr, prop_len, out_ptr, out_cap })),
                (i32, "ae_ui_vm_get_color", (vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, out_ptr: i32), HostWorldQuery::Ui(HostUiQuery::VmGetColor { vm_ptr, vm_len, prop_ptr, prop_len, out_ptr })),
                (i32, "ae_ui_vm_collection_len", (vm_ptr: i32, vm_len: i32, col_ptr: i32, col_len: i32), HostWorldQuery::Ui(HostUiQuery::VmCollectionLen { vm_ptr, vm_len, col_ptr, col_len })),
                (i32, "ae_ui_flow_top", (out_ptr: i32, out_cap: i32), HostWorldQuery::Ui(HostUiQuery::FlowTop { out_ptr, out_cap })),
                (i32, "ae_ui_flow_depth", (), HostWorldQuery::Ui(HostUiQuery::FlowDepth)),
                (i32, "ae_ui_flow_is_open", (ptr: i32, len: i32), HostWorldQuery::Ui(HostUiQuery::FlowIsOpen { ptr, len })),
                (u64, "ae_ui_focus_get", (player: u32), HostWorldQuery::Ui(HostUiQuery::FocusGet { player })),
                (i32, "ae_ui_widget_get_bool", (entity_bits: u64, prop_ptr: i32, prop_len: i32), HostWorldQuery::Ui(HostUiQuery::WidgetGetBool { entity_bits, prop_ptr, prop_len })),
                (i32, "ae_ui_widget_get_float", (entity_bits: u64, prop_ptr: i32, prop_len: i32, out_ptr: i32), HostWorldQuery::Ui(HostUiQuery::WidgetGetFloat { entity_bits, prop_ptr, prop_len, out_ptr })),
                (i32, "ae_ui_widget_get_string", (entity_bits: u64, prop_ptr: i32, prop_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Ui(HostUiQuery::WidgetGetString { entity_bits, prop_ptr, prop_len, out_ptr, out_cap })),
                (i32, "ae_ui_widget_get_color", (entity_bits: u64, prop_ptr: i32, prop_len: i32, out_ptr: i32), HostWorldQuery::Ui(HostUiQuery::WidgetGetColor { entity_bits, prop_ptr, prop_len, out_ptr })),
                (i32, "ae_ui_theme_get", (out_ptr: i32, out_cap: i32), HostWorldQuery::Ui(HostUiQuery::ThemeGet { out_ptr, out_cap })),
                (i32, "ae_ui_locale_get", (out_ptr: i32, out_cap: i32), HostWorldQuery::Ui(HostUiQuery::LocaleGet { out_ptr, out_cap })),
                (i64, "ae_scene_load", (ptr: i32, len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByStr { ptr, len, mode_additive: false, async_preload: false, allow_activation: true, use_transition: false })),
                (i64, "ae_scene_load_index", (build_index: u32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByIndex { build_index, mode_additive: false, async_preload: false, allow_activation: true, use_transition: false })),
                (i64, "ae_scene_load_additive", (ptr: i32, len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByStr { ptr, len, mode_additive: true, async_preload: false, allow_activation: true, use_transition: false })),
                (i64, "ae_scene_load_additive_index", (build_index: u32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByIndex { build_index, mode_additive: true, async_preload: false, allow_activation: true, use_transition: false })),
                (i64, "ae_scene_load_async", (ptr: i32, len: i32, additive: i32, allow_activation: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByStr { ptr, len, mode_additive: additive != 0, async_preload: true, allow_activation: allow_activation != 0, use_transition: false })),
                (i64, "ae_scene_load_async_index", (build_index: u32, additive: i32, allow_activation: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByIndex { build_index, mode_additive: additive != 0, async_preload: true, allow_activation: allow_activation != 0, use_transition: false })),
                (i64, "ae_scene_load_via_transition", (ptr: i32, len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByStr { ptr, len, mode_additive: false, async_preload: true, allow_activation: true, use_transition: true })),
                (i64, "ae_scene_load_via_transition_index", (build_index: u32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadByIndex { build_index, mode_additive: false, async_preload: true, allow_activation: true, use_transition: true })),
                (i64, "ae_scene_reload", (), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::Reload)),
                (i64, "ae_scene_unload", (scene_handle: i64), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::Unload { scene_handle })),
                (f32, "ae_scene_op_progress", (op_id: i64), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::OpProgress { op_id })),
                (i32, "ae_scene_op_state", (op_id: i64), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::OpState { op_id })),
                (i32, "ae_scene_op_is_ready", (op_id: i64), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::OpIsReady { op_id })),
                (i32, "ae_scene_current_name", (out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::CurrentName { out_ptr, out_cap })),
                (i32, "ae_scene_current_path", (out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::CurrentPath { out_ptr, out_cap })),
                (i64, "ae_scene_current_handle", (), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::CurrentHandle)),
                (i32, "ae_scene_loaded_count", (), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::LoadedCount)),
                (i32, "ae_scene_is_loaded", (ptr: i32, len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::IsLoaded { ptr, len })),
                (i32, "ae_session_has", (key_ptr: i32, key_len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::SessionHas { key_ptr, key_len })),
                (i32, "ae_session_get_bool", (key_ptr: i32, key_len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetBool { key_ptr, key_len, travel: false })),
                (i32, "ae_scene_get_travel_bool", (key_ptr: i32, key_len: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetBool { key_ptr, key_len, travel: true })),
                (i32, "ae_session_get_int", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetInt { key_ptr, key_len, out_ptr, travel: false })),
                (i32, "ae_scene_get_travel_int", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetInt { key_ptr, key_len, out_ptr, travel: true })),
                (i32, "ae_session_get_float", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetFloat { key_ptr, key_len, out_ptr, travel: false })),
                (i32, "ae_scene_get_travel_float", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetFloat { key_ptr, key_len, out_ptr, travel: true })),
                (i32, "ae_session_get_vec3", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetVec3 { key_ptr, key_len, out_ptr, travel: false })),
                (i32, "ae_scene_get_travel_vec3", (key_ptr: i32, key_len: i32, out_ptr: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetVec3 { key_ptr, key_len, out_ptr, travel: true })),
                (i32, "ae_session_get_string", (key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetString { key_ptr, key_len, out_ptr, out_cap, travel: false })),
                (i32, "ae_scene_get_travel_string", (key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetString { key_ptr, key_len, out_ptr, out_cap, travel: true })),
                (i32, "ae_session_get_bytes", (key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetBytes { key_ptr, key_len, out_ptr, out_cap, travel: false })),
                (i32, "ae_scene_get_travel_bytes", (key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32), HostWorldQuery::Scene($crate::host_dispatch::HostSceneQuery::KvGetBytes { key_ptr, key_len, out_ptr, out_cap, travel: true })),
            }
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_query_catalog_impl {
    (
        @wasmi $linker:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $yield_fn:path ;
        queries { $( ($kind:ident, $name:literal, ($($arg:ident : $aty:ty),*), $query:expr) ),* $(,)? }
    ) => {{
        use $crate::host_dispatch::{
            HostAnimatorQuery, HostPhysics2DQuery, HostSpriteQuery, HostUiQuery, HostWorldQuery,
        };
        let l = $linker;
        $(
            l.func_wrap(
                $crate::abi_contract::AEON_IMPORT_MODULE,
                $name,
                |_c: $caller_ty<'_, $state_ty>, $($arg: $aty),*| -> Result<$crate::aeon_ret_ty!($kind), $err_ty> {
                    Err($yield_fn($query))
                },
            )
            .map_err(|e| e.to_string())?;
        )*
        Ok::<(), String>(())
    }};
    (
        @wasmtime $linker:expr, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path ;
        queries { $( ($kind:ident, $name:literal, ($($arg:ident : $aty:ty),*), $query:expr) ),* $(,)? }
    ) => {{
        use $crate::host_dispatch::{
            HostAnimatorQuery, HostPhysics2DQuery, HostSpriteQuery, HostUiQuery, HostWorldQuery,
        };
        let l = $linker;
        $(
            $crate::aeon_bind_wasmtime_one!(
                l, $kind, $name, ($($arg : $aty),*), $query,
                $await_unit, $await_i32, $await_u32, $await_i64, $await_u64, $await_f32, $await_f64
            )?;
        )*
        Ok::<(), String>(())
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_ret_ty {
    (unit) => {
        ()
    };
    (i32) => {
        i32
    };
    (u32) => {
        u32
    };
    (i64) => {
        i64
    };
    (u64) => {
        u64
    };
    (f32) => {
        f32
    };
    (f64) => {
        f64
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_bind_wasmtime_one {
    ($l:expr, $kind:ident, $name:literal, (), $query:expr, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $l.func_wrap_async($crate::abi_contract::AEON_IMPORT_MODULE, $name, |caller, (): ()| {
            Box::new($crate::aeon_await_fn!($kind, $await_unit, $await_i32, $await_u32, $await_i64, $await_u64, $await_f32, $await_f64)(caller, $query))
        })
        .map_err(|e| e.to_string())
    };
    ($l:expr, $kind:ident, $name:literal, ($($arg:ident : $aty:ty),+), $query:expr, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $l.func_wrap_async(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            $name,
            |caller, ($($arg,)+): ($($aty,)+)| {
                Box::new($crate::aeon_await_fn!($kind, $await_unit, $await_i32, $await_u32, $await_i64, $await_u64, $await_f32, $await_f64)(caller, $query))
            },
        )
        .map_err(|e| e.to_string())
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! aeon_await_fn {
    (unit, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_unit
    };
    (i32, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_i32
    };
    (u32, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_u32
    };
    (i64, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_i64
    };
    (u64, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_u64
    };
    (f32, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_f32
    };
    (f64, $await_unit:path, $await_i32:path, $await_u32:path, $await_i64:path, $await_u64:path, $await_f32:path, $await_f64:path) => {
        $await_f64
    };
}
