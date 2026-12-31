// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous host read-query resolution shared uniformly across WASM VMs without copying
//! engine world or physics structures.

use super::animator::{HostAnimatorQuery, resolve_wasm_animator_query};
use super::buffers::HostStateBuffer;
use super::physics_2d::{HostPhysics2DQuery, resolve_wasm_p2d_query};
use super::scene::{HostSceneQuery, resolve_wasm_scene_query};
use super::sprite::{HostSpriteQuery, resolve_wasm_sprite_query};
use super::ui::HostUiQuery;
use super::ui_queries::resolve_wasm_ui_query;
use crate::abi_contract::{
    encode_property_assignment, keycode_from_abi, mouse_button_from_abi, read_guest_bytes,
    read_guest_pod_vec, write_guest_bytes, write_guest_pod,
};
use crate::types::{BatchTransformEntry, BatchVelocityEntry, WasmRaycastHit, WasmSandboxLimits};
use ae_plugin_api::EntityGuid;
use ae_scripting::{ScriptHostContext, ScriptReadView, SymbolId, resolve_anim_float};

/// Typed host query request yielded to the Rust stack whenever a synchronous WASM call requires
/// read access to `&World`, `&PhysicsWorld`, `&InputManager`, or cross-script properties.
#[derive(Debug, Clone, Copy)]
pub enum HostWorldQuery {
    /// Checks whether `entity_bits` exists in the live ECS world (`-> i32` bool).
    IsAlive {
        /// Target packed entity identifier.
        entity_bits: u64,
    },
    /// Writes local `Position` `[f32; 3]` to `out_ptr` (`-> i32` bool).
    GetPosition {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 3]`.
        out_ptr: i32,
    },
    /// Writes world translation `[f32; 3]` to `out_ptr` (`-> i32` bool).
    GetWorldPosition {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 3]`.
        out_ptr: i32,
    },
    /// Writes local `Rotation` quaternion `[f32; 4]` to `out_ptr` (`-> i32` bool).
    GetRotationQuat {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 4]`.
        out_ptr: i32,
    },
    /// Writes local `Scale` `[f32; 3]` to `out_ptr` (`-> i32` bool).
    GetScale {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 3]`.
        out_ptr: i32,
    },
    /// Writes `Velocity` `[f32; 3]` to `out_ptr` (`-> i32` bool).
    GetLinearVelocity {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 3]`.
        out_ptr: i32,
    },
    /// Returns packed parent entity bits (`0` if root) (`-> i64`).
    GetParent {
        /// Target packed entity identifier.
        entity_bits: u64,
    },
    /// Writes child entity bit handles (`u64`) to `out_ptr`, returning count written (`-> i32`).
    GetChildren {
        /// Target packed entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[u64; out_cap]`.
        out_ptr: i32,
        /// Destination element capacity (`u64` entries).
        out_cap: i32,
    },
    /// Writes light RGB + intensity (`[f32; 4]`) to `out_ptr` (`-> i32` bool).
    GetLightParams {
        /// Target light entity identifier.
        entity_bits: u64,
        /// Guest destination pointer for `[f32; 4]`.
        out_ptr: i32,
    },
    /// Reads camera vertical FOV in degrees (`-1.0` if missing) (`-> f32`).
    GetCameraFov {
        /// Target camera entity identifier.
        entity_bits: u64,
    },
    /// Populates `[BatchTransformEntry; count]` at `out_ptr` from `[u64; count]` at `ids_ptr` (`-> i32`).
    BatchGetTransforms {
        /// Guest pointer to `[u64; count]`.
        ids_ptr: i32,
        /// Guest destination pointer to `[BatchTransformEntry; count]`.
        out_ptr: i32,
        /// Number of elements in both arrays.
        count: i32,
    },
    /// Batch-reads linear velocities (`[BatchVelocityEntry]`) for `count` entities (`-> i32` live written).
    BatchGetVelocities {
        /// Guest slice pointer `[u64; count]`.
        ids_ptr: i32,
        /// Guest output pointer `[BatchVelocityEntry; count]`.
        out_ptr: i32,
        /// Number of elements in both arrays.
        count: i32,
    },
    /// Casts a physics ray and writes [`WasmRaycastHit`] to `out_hit_ptr` (`-> i32` bool).
    PhysicsRaycast {
        /// World-space ray origin.
        origin: [f32; 3],
        /// World-space ray direction.
        direction: [f32; 3],
        /// Maximum ray length in world units.
        max_dist: f32,
        /// Optional entity excluded from hit testing (`0` = none).
        exclude_entity_bits: u64,
        /// Skip sensor colliders when `true`.
        exclude_sensors: bool,
        /// Guest destination pointer for [`WasmRaycastHit`].
        out_hit_ptr: i32,
    },
    /// Overlaps a physics sphere and writes matching `u64` entity bits (`-> i32` count).
    PhysicsOverlapSphere {
        /// Sphere center in world space.
        center: [f32; 3],
        /// Sphere radius in world units.
        radius: f32,
        /// Skip sensor colliders when `true`.
        exclude_sensors: bool,
        /// Guest destination pointer for `[u64; out_cap]`.
        out_ptr: i32,
        /// Maximum number of `u64` handles writable to `out_ptr`.
        out_cap: i32,
    },
    /// Returns first `PlayerTag` entity bits (`0` if absent) (`-> i64`).
    FindPlayer,
    /// Resolves 128-bit `EntityGuid` (`guid_lo`, `guid_hi`) to packed entity bits (`0` if absent) (`-> i64`).
    FindByGuid {
        /// Low 64 bits of persistent `EntityGuid`.
        guid_lo: u64,
        /// High 64 bits of persistent `EntityGuid`.
        guid_hi: u64,
    },
    /// Writes matching `ScriptTag` entity bits (`u64`) to `out_ptr`, returning count (`-> i32`).
    FindByTag {
        /// Interned tag symbol ID.
        tag_sym: u32,
        /// Guest destination pointer for `[u64; out_cap]`.
        out_ptr: i32,
        /// Maximum number of `u64` handles writable to `out_ptr`.
        out_cap: i32,
    },
    /// Writes encoded tagged property value bytes to `out_ptr`, returning length or `-1`/`0` (`-> i32`).
    GetScriptProperty {
        /// Target entity bits.
        entity_bits: u64,
        /// Interned property symbol ID.
        prop_sym: u32,
        /// Guest destination buffer pointer.
        out_ptr: i32,
        /// Guest destination byte capacity.
        out_cap: i32,
    },
    /// Queries logical `ActionMap` pressed state (`0=held, 1=just_pressed, 2=just_released`) (`-> i32`).
    QueryAction {
        /// Interned logical action symbol ID.
        action_sym: u32,
        /// Query mode discriminant (`0`, `1`, or `2`).
        mode: u8,
    },
    /// Queries `ActionMap` analog axis scalar (`-> f32`).
    GetAxis {
        /// Interned axis symbol ID.
        axis_sym: u32,
    },
    /// Queries raw keyboard key state (`-> i32`).
    QueryKey {
        /// Numeric C-ABI key identifier.
        key_code: u32,
        /// `true` queries edge trigger `just_pressed`; `false` queries held state.
        just_pressed: bool,
    },
    /// Queries mouse button held state (`-> i32`).
    IsMouseButtonPressed {
        /// Numeric C-ABI mouse button identifier.
        button_code: u32,
    },
    /// Reserves an empty entity via `World::reserve_entity_deferred` (`-> i64`).
    SpawnEmpty,
    /// Reserves a prefab root entity at `position` with optional rotation (`-> i64`).
    SpawnPrefab {
        /// Interned VFS asset path symbol.
        path_sym: u32,
        /// World spawn position.
        position: [f32; 3],
        /// Optional normalized initial world rotation quaternion `[x, y, z, w]`.
        rotation: Option<[f32; 4]>,
    },
    /// Applies `look_at` orientation toward world target using live position lookup (`-> ()`).
    LookAt {
        /// Target entity bits.
        entity_bits: u64,
        /// World-space target position.
        target: [f32; 3],
        /// World up vector hint.
        up_hint: [f32; 3],
    },
    /// Enqueues a cross-script custom function call after validating live target and bounds (`-> i32`).
    CallScript {
        /// Target live entity bits.
        target_entity_bits: u64,
        /// Optional exact target script path symbol (`0` matches all enabled scripts on target).
        script_sym: u32,
        /// Interned target function name symbol.
        fn_sym: u32,
        /// Guest payload byte pointer.
        payload_ptr: i32,
        /// Guest payload byte length.
        payload_len: i32,
    },
    /// Reads animator boolean parameter (`-> i32`: 0/1).
    AnimGetBool {
        /// Target entity bits.
        entity_bits: u64,
        /// Interned parameter symbol.
        name_sym: u32,
    },
    /// Reads animator integer parameter (`-> i32`).
    AnimGetInt {
        /// Target entity bits.
        entity_bits: u64,
        /// Interned parameter symbol.
        name_sym: u32,
    },
    /// Reads animator damped float parameter (`-> f32`).
    AnimGetFloat {
        /// Target entity bits.
        entity_bits: u64,
        /// Interned parameter symbol.
        name_sym: u32,
    },
    /// Reads animator scalar curve (`-> f32`).
    AnimGetCurve {
        /// Target entity bits.
        entity_bits: u64,
        /// Interned curve symbol.
        name_sym: u32,
    },
    /// Checks whether `layer_id` rests in `state_sym` (`-> i32`: 0/1).
    AnimIsInState {
        /// Target entity bits.
        entity_bits: u64,
        /// Controller layer ID.
        layer_id: u32,
        /// Interned state name symbol.
        state_sym: u32,
    },
    /// Checks whether deterministic hashed audio channel `channel_id` is playing (`-> i32` bool).
    IsAudioChannelPlaying {
        /// FNV-1a channel key.
        channel_id: u64,
    },
    /// Routes synchronous 2D physics read or spatial query onto `HostPhysics2DQuery`.
    Physics2D(HostPhysics2DQuery),
    /// Routes synchronous `SpriteRenderer` read or non-blocking texture lookup onto `HostSpriteQuery`.
    Sprite(HostSpriteQuery),
    /// Routes synchronous animator duration, state telemetry, and named playback onto `HostAnimatorQuery`.
    Animator(HostAnimatorQuery),
    /// Routes synchronous runtime UI queries onto `HostUiQuery`.
    Ui(HostUiQuery),
    /// Routes synchronous scene/session queries and op-allocating loads onto `HostSceneQuery`.
    Scene(HostSceneQuery),
}

/// Scalar return value fed back into a suspended WASM frame upon resuming [`HostWorldQuery`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HostQueryResult {
    /// Void (`()`) return.
    None,
    /// 32-bit signed integer or boolean result.
    I32(i32),
    /// 32-bit unsigned integer result.
    U32(u32),
    /// 64-bit signed integer or entity bit handle result.
    I64(i64),
    /// 64-bit unsigned integer or hash result.
    U64(u64),
    /// 32-bit floating-point scalar result.
    F32(f32),
    /// 64-bit floating-point scalar result.
    F64(f64),
}

/// Resolves a yielded [`HostWorldQuery`] against live engine read views and `host_buf`.
///
/// Executes uniformly for both single-threaded (`Faz 2A`) and parallel worker (`Faz 2D`) contexts
/// with strict guest-memory bounds checks and zero duplicated engine logic.
pub fn resolve_world_query(
    query: HostWorldQuery,
    guest_mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
    limits: &WasmSandboxLimits,
) -> HostQueryResult {
    let frame_read = ScriptReadView {
        world: read.world,
        physics: read.physics,
        input: read.input,
        properties: read.properties,
        global_symbols: read.global_symbols,
        extensions: read.extensions,
        player_cache: read.player_cache,
        delta_time: read.delta_time,
        fixed_delta_time: read.fixed_delta_time,
        total_time: read.total_time,
        frame_count: read.frame_count,
        self_entity_bits: host_buf.self_entity_bits,
        self_attachment_id: host_buf.self_attachment_id,
        self_lane_idx: read.self_lane_idx,
    };
    if let HostWorldQuery::IsAudioChannelPlaying { channel_id } = query {
        return HostQueryResult::I32(i32::from(
            host_buf.resolve_audio_channel_playing(&frame_read, channel_id),
        ));
    }
    if let HostWorldQuery::Physics2D(p2d) = query {
        return resolve_wasm_p2d_query(p2d, guest_mem, &frame_read, host_buf);
    }
    if let HostWorldQuery::Sprite(sq) = query {
        return resolve_wasm_sprite_query(sq, guest_mem, &frame_read, host_buf);
    }
    if let HostWorldQuery::Animator(aq) = query {
        return resolve_wasm_animator_query(aq, guest_mem, &frame_read, host_buf);
    }
    if let HostWorldQuery::Ui(uq) = query {
        return resolve_wasm_ui_query(uq, guest_mem, &frame_read, host_buf);
    }
    if let HostWorldQuery::Scene(sq) = query {
        return resolve_wasm_scene_query(
            sq,
            guest_mem,
            &frame_read,
            host_buf,
            limits.max_string_bytes,
        );
    }
    if let HostWorldQuery::AnimGetFloat {
        entity_bits,
        name_sym,
    } = query
    {
        let cache = frame_read
            .extensions
            .and_then(|e| e.get::<ae_scripting::AnimatorReadCache>());
        let val = host_buf
            .resolve_sym(frame_read.global_symbols, SymbolId(name_sym))
            .and_then(|n| {
                resolve_anim_float(entity_bits, n, cache, Some(&host_buf.animator_shadow))
            })
            .unwrap_or(0.0);
        return HostQueryResult::F32(val);
    }
    let mut ctx = host_buf.as_host_context(frame_read);
    dispatch_query_inner(query, guest_mem, &mut ctx, limits)
}

fn dispatch_query_inner(
    query: HostWorldQuery,
    mem: &mut [u8],
    ctx: &mut ScriptHostContext<'_>,
    limits: &WasmSandboxLimits,
) -> HostQueryResult {
    match query {
        HostWorldQuery::IsAlive { entity_bits } => {
            HostQueryResult::I32(i32::from(ctx.is_alive(entity_bits)))
        }
        HostWorldQuery::GetPosition {
            entity_bits,
            out_ptr,
        } => write_opt_pod_bool(mem, out_ptr, ctx.get_position(entity_bits).as_ref()),
        HostWorldQuery::GetWorldPosition {
            entity_bits,
            out_ptr,
        } => write_opt_pod_bool(mem, out_ptr, ctx.get_world_position(entity_bits).as_ref()),
        HostWorldQuery::GetRotationQuat {
            entity_bits,
            out_ptr,
        } => write_opt_pod_bool(mem, out_ptr, ctx.get_rotation_quat(entity_bits).as_ref()),
        HostWorldQuery::GetScale {
            entity_bits,
            out_ptr,
        } => write_opt_pod_bool(mem, out_ptr, ctx.get_scale(entity_bits).as_ref()),
        HostWorldQuery::GetLinearVelocity {
            entity_bits,
            out_ptr,
        } => write_opt_pod_bool(mem, out_ptr, ctx.get_linear_velocity(entity_bits).as_ref()),
        HostWorldQuery::GetParent { entity_bits } => {
            HostQueryResult::I64(ctx.get_parent(entity_bits).unwrap_or(0) as i64)
        }
        HostWorldQuery::GetChildren {
            entity_bits,
            out_ptr,
            out_cap,
        } => write_u64_slice_result(mem, out_ptr, out_cap, &ctx.get_children(entity_bits)),
        HostWorldQuery::GetLightParams {
            entity_bits,
            out_ptr,
        } => {
            let val = ctx
                .get_light_params(entity_bits)
                .map(|(rgb, intensity)| [rgb[0], rgb[1], rgb[2], intensity]);
            write_opt_pod_bool(mem, out_ptr, val.as_ref())
        }
        HostWorldQuery::GetCameraFov { entity_bits } => {
            HostQueryResult::F32(ctx.get_camera_fov(entity_bits).unwrap_or(-1.0))
        }
        HostWorldQuery::BatchGetTransforms {
            ids_ptr,
            out_ptr,
            count,
        } => resolve_batch_get_transforms(mem, ctx, ids_ptr, out_ptr, count, limits),
        HostWorldQuery::BatchGetVelocities {
            ids_ptr,
            out_ptr,
            count,
        } => resolve_batch_get_velocities(mem, ctx, ids_ptr, out_ptr, count, limits),
        HostWorldQuery::PhysicsRaycast {
            origin,
            direction,
            max_dist,
            exclude_entity_bits,
            exclude_sensors,
            out_hit_ptr,
        } => resolve_raycast(
            mem,
            ctx,
            RaycastArgs {
                origin,
                direction,
                max_dist,
                exclude_entity_bits,
                exclude_sensors,
                out_hit_ptr,
            },
        ),
        HostWorldQuery::PhysicsOverlapSphere {
            center,
            radius,
            exclude_sensors,
            out_ptr,
            out_cap,
        } => write_u64_slice_result(
            mem,
            out_ptr,
            out_cap,
            &ctx.overlap_sphere(center, radius, exclude_sensors),
        ),
        HostWorldQuery::FindPlayer => HostQueryResult::I64(ctx.find_player().unwrap_or(0) as i64),
        HostWorldQuery::FindByGuid { guid_lo, guid_hi } => {
            let raw = u128::from(guid_lo) | (u128::from(guid_hi) << 64);
            HostQueryResult::I64(ctx.find_by_guid(EntityGuid::from_raw(raw)).unwrap_or(0) as i64)
        }
        HostWorldQuery::FindByTag {
            tag_sym,
            out_ptr,
            out_cap,
        } => write_u64_slice_result(mem, out_ptr, out_cap, &ctx.find_by_tag(SymbolId(tag_sym))),
        HostWorldQuery::GetScriptProperty {
            entity_bits,
            prop_sym,
            out_ptr,
            out_cap,
        } => resolve_get_script_property(mem, ctx, entity_bits, prop_sym, out_ptr, out_cap),
        HostWorldQuery::QueryAction { action_sym, mode } => {
            let sym = SymbolId(action_sym);
            let pressed = match mode {
                0 => ctx.is_action_pressed(sym),
                1 => ctx.is_action_just_pressed(sym),
                _ => ctx.is_action_just_released(sym),
            };
            HostQueryResult::I32(i32::from(pressed))
        }
        HostWorldQuery::GetAxis { axis_sym } => {
            HostQueryResult::F32(ctx.get_axis(SymbolId(axis_sym)))
        }
        HostWorldQuery::QueryKey {
            key_code,
            just_pressed,
        } => {
            let res = keycode_from_abi(key_code).is_some_and(|kc| {
                if just_pressed {
                    ctx.is_key_just_pressed(kc)
                } else {
                    ctx.is_key_pressed(kc)
                }
            });
            HostQueryResult::I32(i32::from(res))
        }
        HostWorldQuery::IsMouseButtonPressed { button_code } => {
            let res = mouse_button_from_abi(button_code)
                .is_some_and(|btn| ctx.is_mouse_button_pressed(btn));
            HostQueryResult::I32(i32::from(res))
        }
        HostWorldQuery::SpawnEmpty => HostQueryResult::I64(ctx.spawn_empty() as i64),
        HostWorldQuery::SpawnPrefab {
            path_sym,
            position,
            rotation,
        } => {
            let bits = match rotation {
                Some(quat) => ctx.spawn_prefab_with_rotation(SymbolId(path_sym), position, quat),
                None => ctx.spawn_prefab(SymbolId(path_sym), position),
            };
            HostQueryResult::I64(bits as i64)
        }
        HostWorldQuery::LookAt {
            entity_bits,
            target,
            up_hint,
        } => {
            ctx.look_at(entity_bits, target, up_hint);
            HostQueryResult::None
        }
        HostWorldQuery::CallScript {
            target_entity_bits,
            script_sym,
            fn_sym,
            payload_ptr,
            payload_len,
        } => resolve_call_script(
            mem,
            ctx,
            CallScriptArgs {
                target_entity_bits,
                script_sym,
                fn_sym,
                payload_ptr,
                payload_len,
            },
            limits,
        ),
        HostWorldQuery::AnimGetBool {
            entity_bits,
            name_sym,
        } => {
            let val = ctx
                .resolve_symbol(SymbolId(name_sym))
                .and_then(|n| ctx.anim_get_bool(entity_bits, n))
                .unwrap_or(false);
            HostQueryResult::I32(i32::from(val))
        }
        HostWorldQuery::AnimGetInt {
            entity_bits,
            name_sym,
        } => {
            let val = ctx
                .resolve_symbol(SymbolId(name_sym))
                .and_then(|n| ctx.anim_get_int(entity_bits, n))
                .unwrap_or(0);
            HostQueryResult::I32(val)
        }
        HostWorldQuery::AnimGetFloat {
            entity_bits,
            name_sym,
        } => {
            let val = ctx
                .resolve_symbol(SymbolId(name_sym))
                .and_then(|n| ctx.anim_get_float(entity_bits, n))
                .unwrap_or(0.0);
            HostQueryResult::F32(val)
        }
        HostWorldQuery::AnimGetCurve {
            entity_bits,
            name_sym,
        } => {
            let val = ctx
                .resolve_symbol(SymbolId(name_sym))
                .and_then(|n| ctx.anim_get_curve(entity_bits, n))
                .unwrap_or(0.0);
            HostQueryResult::F32(val)
        }
        HostWorldQuery::AnimIsInState {
            entity_bits,
            layer_id,
            state_sym,
        } => {
            let active = ctx
                .resolve_symbol(SymbolId(state_sym))
                .is_some_and(|n| ctx.anim_is_in_state(entity_bits, layer_id, n));
            HostQueryResult::I32(i32::from(active))
        }
        HostWorldQuery::Physics2D(_)
        | HostWorldQuery::Sprite(_)
        | HostWorldQuery::Animator(_)
        | HostWorldQuery::Ui(_)
        | HostWorldQuery::Scene(_)
        | HostWorldQuery::IsAudioChannelPlaying { .. } => HostQueryResult::I32(0),
    }
}

struct RaycastArgs {
    origin: [f32; 3],
    direction: [f32; 3],
    max_dist: f32,
    exclude_entity_bits: u64,
    exclude_sensors: bool,
    out_hit_ptr: i32,
}

struct CallScriptArgs {
    target_entity_bits: u64,
    script_sym: u32,
    fn_sym: u32,
    payload_ptr: i32,
    payload_len: i32,
}

fn resolve_raycast(
    mem: &mut [u8],
    ctx: &ScriptHostContext<'_>,
    args: RaycastArgs,
) -> HostQueryResult {
    let exclude = (args.exclude_entity_bits != 0).then_some(args.exclude_entity_bits);
    let Some(hit) = ctx.raycast_filtered(
        args.origin,
        args.direction,
        args.max_dist,
        exclude,
        args.exclude_sensors,
    ) else {
        return HostQueryResult::I32(0);
    };
    let packed = WasmRaycastHit {
        entity_bits: hit.entity.to_bits().get(),
        point: hit.point,
        normal: hit.normal,
        distance: hit.distance,
        _pad0: 0.0,
    };
    HostQueryResult::I32(i32::from(
        write_guest_pod(mem, args.out_hit_ptr, &packed).is_ok(),
    ))
}

fn resolve_call_script(
    mem: &[u8],
    ctx: &mut ScriptHostContext<'_>,
    args: CallScriptArgs,
    limits: &WasmSandboxLimits,
) -> HostQueryResult {
    let Ok(bytes) = read_guest_bytes(
        mem,
        args.payload_ptr,
        args.payload_len,
        limits.max_string_bytes,
    ) else {
        return HostQueryResult::I32(0);
    };
    let copied = bytes.to_vec();
    let ok = ctx.call_script_fn(
        args.target_entity_bits,
        SymbolId(args.script_sym),
        SymbolId(args.fn_sym),
        &copied,
    );
    HostQueryResult::I32(i32::from(ok))
}

fn write_opt_pod_bool<T: bytemuck::Pod>(
    mem: &mut [u8],
    out_ptr: i32,
    value: Option<&T>,
) -> HostQueryResult {
    match value {
        Some(v) => HostQueryResult::I32(i32::from(write_guest_pod(mem, out_ptr, v).is_ok())),
        None => HostQueryResult::I32(0),
    }
}

fn write_u64_slice_result(
    mem: &mut [u8],
    out_ptr: i32,
    out_cap: i32,
    items: &[u64],
) -> HostQueryResult {
    let Ok(cap) = usize::try_from(out_cap) else {
        return HostQueryResult::I32(-1);
    };
    let count = items.len().min(cap);
    let mut cursor = out_ptr;
    for &id in &items[..count] {
        if write_guest_pod(mem, cursor, &id).is_err() {
            return HostQueryResult::I32(-1);
        }
        cursor = cursor.saturating_add(8);
    }
    HostQueryResult::I32(i32::try_from(count).unwrap_or(i32::MAX))
}

fn resolve_batch_get_transforms(
    mem: &mut [u8],
    ctx: &ScriptHostContext<'_>,
    ids_ptr: i32,
    out_ptr: i32,
    count: i32,
    limits: &WasmSandboxLimits,
) -> HostQueryResult {
    let Ok(ids) = read_guest_pod_vec::<u64>(mem, ids_ptr, count, limits.max_batch_items) else {
        return HostQueryResult::I32(-1);
    };
    let mut cursor = out_ptr;
    let mut live_written = 0i32;
    for entity_bits in ids {
        let entry = if ctx.is_alive(entity_bits) {
            live_written = live_written.saturating_add(1);
            BatchTransformEntry {
                entity_bits,
                position: ctx.get_position(entity_bits).unwrap_or([0.0, 0.0, 0.0]),
                rotation_quat: ctx
                    .get_rotation_quat(entity_bits)
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]),
                scale: ctx.get_scale(entity_bits).unwrap_or([1.0, 1.0, 1.0]),
            }
        } else {
            BatchTransformEntry::default()
        };
        if write_guest_pod(mem, cursor, &entry).is_err() {
            return HostQueryResult::I32(-1);
        }
        cursor = cursor.saturating_add(core::mem::size_of::<BatchTransformEntry>() as i32);
    }
    HostQueryResult::I32(live_written)
}

fn resolve_batch_get_velocities(
    mem: &mut [u8],
    ctx: &ScriptHostContext<'_>,
    ids_ptr: i32,
    out_ptr: i32,
    count: i32,
    limits: &WasmSandboxLimits,
) -> HostQueryResult {
    let Ok(ids) = read_guest_pod_vec::<u64>(mem, ids_ptr, count, limits.max_batch_items) else {
        return HostQueryResult::I32(-1);
    };
    let mut cursor = out_ptr;
    let mut live_written = 0i32;
    for entity_bits in ids {
        let entry = if ctx.is_alive(entity_bits) {
            live_written = live_written.saturating_add(1);
            BatchVelocityEntry {
                entity_bits,
                velocity: ctx
                    .get_linear_velocity(entity_bits)
                    .unwrap_or([0.0, 0.0, 0.0]),
                _pad0: 0,
            }
        } else {
            BatchVelocityEntry::default()
        };
        if write_guest_pod(mem, cursor, &entry).is_err() {
            return HostQueryResult::I32(-1);
        }
        cursor = cursor.saturating_add(core::mem::size_of::<BatchVelocityEntry>() as i32);
    }
    HostQueryResult::I32(live_written)
}

fn resolve_get_script_property(
    mem: &mut [u8],
    ctx: &ScriptHostContext<'_>,
    entity_bits: u64,
    prop_sym: u32,
    out_ptr: i32,
    out_cap: i32,
) -> HostQueryResult {
    let Ok(cap) = usize::try_from(out_cap) else {
        return HostQueryResult::I32(-1);
    };
    let Some(val) = ctx.get_script_property(entity_bits, SymbolId(prop_sym)) else {
        return HostQueryResult::I32(0);
    };
    let wire = encode_property_assignment("", &val);
    let value_only = wire.get(2..).unwrap_or(&[]);
    if value_only.len() > cap || write_guest_bytes(mem, out_ptr, value_only).is_err() {
        return HostQueryResult::I32(-1);
    }
    HostQueryResult::I32(i32::try_from(value_only.len()).unwrap_or(-1))
}
