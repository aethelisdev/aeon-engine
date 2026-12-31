// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `std::thread::scope` live query dispatch channel, `CallFnOptions` tag container, and
//! compile-time query scan optimization eliminating extra threads on write-only callbacks.

use super::animator::resolve_animator_query;
use super::ops::{
    ActionQueryMode, RhaiCommandSink, RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult,
};
use super::physics_2d::resolve_p2d_query;
use super::scene::resolve_scene_query;
use super::sprite::resolve_sprite_query;
use super::ui::resolve_ui_query;
use crate::timers::{RhaiTimerAction, RhaiTimerTarget};
use crate::types::{BatchTransform, EntityHandle, RhaiRaycastHit, RhaiTimeSnapshot, RhaiVec3};
use ae_plugin_api::EntityGuid;
use ae_scripting::{Physics2DWriteShadow, ScriptHostContext, SpriteWriteShadow, SymbolId};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Query function identifiers whose presence triggers the scoped live query responder thread.
const LIVE_QUERY_IDENTIFIERS: &[&str] = &[
    "is_alive",
    "get_position",
    "get_world_position",
    "get_rotation_quat",
    "get_rotation_euler",
    "get_forward",
    "get_right",
    "get_up",
    "get_scale",
    "get_parent",
    "get_children",
    "get_linear_velocity",
    "get_light_params",
    "get_camera_fov",
    "look_at",
    "physics_raycast",
    "overlap_sphere",
    "find_player",
    "find_by_guid",
    "find_by_tag",
    "get_script_property",
    "is_action_pressed",
    "is_action_just_pressed",
    "is_action_just_released",
    "get_axis",
    "is_key_pressed",
    "is_key_just_pressed",
    "is_mouse_button_pressed",
    "mouse_delta",
    "spawn_empty",
    "spawn_prefab",
    "spawn_prefab_with_rotation",
    "batch_get_transforms",
    "call_script",
    "anim_get_bool",
    "anim_get_int",
    "anim_get_float",
    "anim_get_curve",
    "anim_is_in_state",
    "anim_clip_duration",
    "anim_clip_duration_by_hash",
    "anim_state_effective_duration",
    "anim_state_effective_duration_by_hash",
    "anim_state_name",
    "anim_state_hash",
    "anim_next_state_name",
    "anim_next_state_hash",
    "anim_normalized_time",
    "anim_transition_progress",
    "anim_is_transitioning",
    "anim_loop_count",
    "anim_total_normalized_time",
    "anim_is_paused",
    "anim_is_finished",
    "get_position_2d",
    "get_rotation_2d",
    "get_velocity_2d",
    "get_angular_velocity_2d",
    "is_sleeping_2d",
    "is_grounded_2d",
    "time_since_grounded_2d",
    "get_target_joint_2d",
    "get_joint_reaction_2d",
    "get_collider_2d_enabled",
    "get_collider_2d_size",
    "get_collider_2d_offset",
    "get_gravity_scale_2d",
    "is_joint_2d_alive",
    "attach_joint_2d",
    "raycast_2d",
    "linecast_2d",
    "circle_cast_2d",
    "box_cast_2d",
    "overlap_point_2d",
    "overlap_circle_2d",
    "overlap_box_2d",
    "overlap_capsule_2d",
    "closest_point_2d",
    "distance_2d",
    "is_touching_2d",
    "sprite_set_texture",
    "sprite_get_enabled",
    "sprite_get_texture_id",
    "sprite_get_size",
    "sprite_get_draw_mode",
    "sprite_get_sliced_borders",
    "sprite_get_tint",
    "sprite_get_flip_x",
    "sprite_get_flip_y",
    "sprite_get_sorting_layer",
    "sprite_get_order_in_layer",
    "sprite_get_uv_rect",
    "line_get_enabled",
    "line_get_point_count",
    "line_get_width_multiplier",
    "line_get_closed_loop",
    "line_get_uv_scroll",
    "line_get_emissive_intensity",
    "line_get_sorting_layer",
    "line_get_order_in_layer",
    "is_audio_channel_playing",
    "ui_vm_get_bool",
    "ui_vm_get_int",
    "ui_vm_get_float",
    "ui_vm_get_string",
    "ui_vm_get_color",
    "ui_vm_collection_len",
    "ui_flow_top",
    "ui_flow_depth",
    "ui_flow_is_open",
    "ui_focus_get",
    "ui_widget_get_bool",
    "ui_widget_get_float",
    "ui_widget_get_string",
    "ui_widget_get_color",
    "ui_theme_get",
    "ui_locale_get",
    "scene_load",
    "scene_load_additive",
    "scene_load_async",
    "scene_load_via_transition",
    "scene_reload",
    "scene_unload",
    "scene_op_progress",
    "scene_op_state",
    "scene_op_is_ready",
    "scene_current_name",
    "scene_current_path",
    "scene_current_handle",
    "scene_loaded_count",
    "scene_is_loaded",
    "session_get",
    "session_has",
    "scene_get_travel_param",
];

/// Returns `true` when Rhai source `script_src` references any synchronous host query, spawn, or
/// cross-script call identifier (evaluated once on module compile).
#[must_use]
pub fn ast_may_use_queries(script_src: &str) -> bool {
    let mut token = String::new();
    for ch in script_src.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            token.push(ch);
        } else if !token.is_empty() {
            if LIVE_QUERY_IDENTIFIERS.contains(&token.as_str()) {
                return true;
            }
            token.clear();
        }
    }
    !token.is_empty() && LIVE_QUERY_IDENTIFIERS.contains(&token.as_str())
}

/// Opaque reusable bidirectional query channel endpoint wrapped inside [`RhaiCallTag`].
///
/// Supports both single-shot `mpsc` scoped channels (`watch_repl`) and low-latency spin/park
/// pooled rendezvous slots (`RhaiWorkerPool`).
#[derive(Debug)]
pub struct RhaiQueryClient(RhaiQueryClientInner);

#[derive(Debug)]
enum RhaiQueryClientInner {
    Channel {
        req_tx: mpsc::Sender<RhaiHostQuery>,
        resp_rx: mpsc::Receiver<RhaiHostQueryResult>,
    },
    Pooled(Arc<super::worker::RhaiRendezvous>),
}

impl RhaiQueryClient {
    pub(super) const fn from_rendezvous(rdv: Arc<super::worker::RhaiRendezvous>) -> Self {
        Self(RhaiQueryClientInner::Pooled(rdv))
    }

    fn query(&mut self, req: RhaiHostQuery) -> Result<RhaiHostQueryResult, String> {
        match &mut self.0 {
            RhaiQueryClientInner::Channel { req_tx, resp_rx } => {
                req_tx
                    .send(req)
                    .map_err(|_| "Host query responder closed unexpectedly".to_owned())?;
                resp_rx
                    .recv()
                    .map_err(|_| "Host query responder dropped response channel".to_owned())
            }
            RhaiQueryClientInner::Pooled(rdv) => rdv.query_from_worker(req),
        }
    }
}

/// Per-call runtime tag injected via `rhai::CallFnOptions::with_tag` and accessible from every
/// registered host API via `NativeCallContext::tag()`.
///
/// Contains only `Send + Sync + 'static` handles (zero `unsafe`, zero `RefCell`, zero globals).
#[derive(Debug, Clone)]
pub struct RhaiCallTag {
    /// Calling entity handle (`self_entity`).
    pub self_entity: EntityHandle,
    /// Calling script attachment ID.
    pub self_attachment_id: u64,
    /// Frame timing scalars (`dt`, `fixed_dt`, `elapsed_time`, `frame_count`).
    pub time: RhaiTimeSnapshot,
    /// Shared per-instance deferred command collector flushed into `ScriptHostContext`.
    pub sink: Arc<Mutex<RhaiCommandSink>>,
    /// Per-instance deterministic monotonic counter generating callback timer tokens.
    pub next_timer_id: Arc<AtomicU64>,
    /// Synchronous host query channel (only present when the compiled script issues live queries).
    pub query_client: Option<Arc<Mutex<RhaiQueryClient>>>,
}

impl RhaiCallTag {
    /// Resets per-lane overlap truncation telemetry prior to validating arguments.
    pub fn reset_overlap_telemetry(&self) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.reset_overlap_telemetry();
        }
    }

    /// Records total hit count and truncation status from the latest overlap call on this lane.
    pub fn set_overlap_telemetry(&self, total_count: u32, truncated: bool) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.set_overlap_telemetry(total_count, truncated);
        }
    }

    /// Reads `(total_count, truncated)` recorded by the latest overlap query on this lane.
    #[must_use]
    pub fn overlap_telemetry(&self) -> (u32, bool) {
        self.sink
            .lock()
            .map_or((0, false), |guard| guard.overlap_telemetry())
    }

    /// Queues one deferred write/log/messaging operation into the shared command sink.
    pub fn push_op(&self, op: RhaiDeferredOp) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.push(op);
        }
    }

    /// Allocates or reuses a deterministic timer token, registers its callback, and enqueues a
    /// matching [`ae_scripting::HostScheduler`] timer command.
    pub fn schedule_callback_timer(
        &self,
        target: RhaiTimerTarget,
        delay_sec: f32,
        repeat: bool,
    ) -> String {
        if !delay_sec.is_finite() {
            return String::new();
        }
        let token = match &target {
            RhaiTimerTarget::Closure(_) => {
                let id = self.next_timer_id.fetch_add(1, Ordering::Relaxed);
                format!("__rhai_cb_{id}")
            }
            RhaiTimerTarget::ScriptFn(fn_name) => {
                if fn_name.is_empty() {
                    return String::new();
                }
                fn_name.clone()
            }
        };
        if let Ok(mut guard) = self.sink.lock() {
            guard.push(RhaiDeferredOp::ScheduleTimer {
                timer_name: token.clone(),
                delay_sec,
                repeat,
            });
            guard.push_timer_action(RhaiTimerAction::Register {
                token: token.clone(),
                target,
                repeat,
            });
        }
        token
    }

    /// Cancels both the host scheduler timer and any instance-scoped closure callback for `token`.
    pub fn cancel_callback_timer(&self, token: &str) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.push(RhaiDeferredOp::CancelTimer(token.to_owned()));
            guard.push_timer_action(RhaiTimerAction::Cancel(token.to_owned()));
        }
    }

    /// Executes a synchronous host read query, reserved spawn, or cross-script call cleanly.
    pub fn execute_query(&self, req: RhaiHostQuery) -> Result<RhaiHostQueryResult, String> {
        let Some(client) = &self.query_client else {
            return Err("Live host query invoked in write-only callback context".to_owned());
        };
        let mut guard = client
            .lock()
            .map_err(|_| "Host query channel mutex poisoned".to_owned())?;
        guard.query(req)
    }
}

/// Runs `eval_fn(tag)` cleanly with `ctx`, dispatching deferred writes in causal FIFO order and
/// executing synchronous live queries on `ctx` without cloning `World` or `PhysicsWorld`.
pub fn run_with_host_bridge<T, F>(
    ctx: &mut ScriptHostContext<'_>,
    sink: &Arc<Mutex<RhaiCommandSink>>,
    next_timer_id: &Arc<AtomicU64>,
    uses_live_queries: bool,
    eval_fn: F,
) -> Result<T, String>
where
    T: Send,
    F: FnOnce(RhaiCallTag) -> Result<T, String> + Send,
{
    let time = RhaiTimeSnapshot {
        dt: ctx.read.delta_time,
        fixed_dt: ctx.read.fixed_delta_time,
        elapsed_time: ctx.read.total_time,
        frame_count: ctx.read.frame_count,
    };
    let self_entity = EntityHandle::new(ctx.read.self_entity_bits);
    let self_attachment_id = ctx.read.self_attachment_id;

    if !uses_live_queries {
        let tag = RhaiCallTag {
            self_entity,
            self_attachment_id,
            time,
            sink: Arc::clone(sink),
            next_timer_id: Arc::clone(next_timer_id),
            query_client: None,
        };
        let result = eval_fn(tag);
        finalize_sink_guard(sink, ctx);
        return result;
    }

    let (req_tx, req_rx) = mpsc::channel::<RhaiHostQuery>();
    let (resp_tx, resp_rx) = mpsc::channel::<RhaiHostQueryResult>();
    let client = Arc::new(Mutex::new(RhaiQueryClient(RhaiQueryClientInner::Channel {
        req_tx,
        resp_rx,
    })));
    let worker_sink = Arc::clone(sink);
    let worker_timer_ids = Arc::clone(next_timer_id);

    let outcome = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let tag = RhaiCallTag {
                self_entity,
                self_attachment_id,
                time,
                sink: worker_sink,
                next_timer_id: worker_timer_ids,
                query_client: Some(client),
            };
            eval_fn(tag)
        });

        while let Ok(query) = req_rx.recv() {
            let answer = execute_host_query(query, ctx, sink);
            if resp_tx.send(answer).is_err() {
                break;
            }
        }

        handle
            .join()
            .unwrap_or_else(|_| Err("Rhai script worker panicked unexpectedly".to_owned()))
    });

    finalize_sink_guard(sink, ctx);
    outcome
}

pub(super) fn finalize_sink_guard(
    sink: &Arc<Mutex<RhaiCommandSink>>,
    ctx: &mut ScriptHostContext<'_>,
) {
    if let Ok(mut guard) = sink.lock() {
        guard.flush_into(ctx);
    }
}

pub(super) fn execute_host_query(
    query: RhaiHostQuery,
    ctx: &mut ScriptHostContext<'_>,
    sink: &Arc<Mutex<RhaiCommandSink>>,
) -> RhaiHostQueryResult {
    if let Ok(mut guard) = sink.lock() {
        guard.flush_into(ctx);
        if let RhaiHostQuery::Physics2D(p2d) = query {
            return resolve_p2d_query(p2d, ctx, guard.physics_2d_shadow_mut());
        }
    }
    match query {
        RhaiHostQuery::IsAlive(bits) => RhaiHostQueryResult::Bool(ctx.is_alive(bits)),
        RhaiHostQuery::GetPosition(bits) => RhaiHostQueryResult::OptVec3(ctx.get_position(bits)),
        RhaiHostQuery::GetWorldPosition(bits) => {
            RhaiHostQueryResult::OptVec3(ctx.get_world_position(bits))
        }
        RhaiHostQuery::GetRotationQuat(bits) => {
            RhaiHostQueryResult::OptVec4(ctx.get_rotation_quat(bits))
        }
        RhaiHostQuery::GetRotationEuler(bits) => {
            RhaiHostQueryResult::OptVec3(ctx.get_rotation_euler_deg(bits))
        }
        RhaiHostQuery::GetForward(bits) => RhaiHostQueryResult::OptVec3(ctx.get_forward(bits)),
        RhaiHostQuery::GetRight(bits) => RhaiHostQueryResult::OptVec3(ctx.get_right(bits)),
        RhaiHostQuery::GetUp(bits) => RhaiHostQueryResult::OptVec3(ctx.get_up(bits)),
        RhaiHostQuery::GetScale(bits) => RhaiHostQueryResult::OptVec3(ctx.get_scale(bits)),
        RhaiHostQuery::GetParent(bits) => {
            RhaiHostQueryResult::EntityBits(ctx.get_parent(bits).unwrap_or(0))
        }
        RhaiHostQuery::GetChildren(bits) => RhaiHostQueryResult::EntityList(ctx.get_children(bits)),
        RhaiHostQuery::GetLinearVelocity(bits) => {
            RhaiHostQueryResult::OptVec3(ctx.get_linear_velocity(bits))
        }
        RhaiHostQuery::GetLightParams(bits) => {
            RhaiHostQueryResult::OptLight(ctx.get_light_params(bits))
        }
        RhaiHostQuery::GetCameraFov(bits) => {
            RhaiHostQueryResult::OptFloat(ctx.get_camera_fov(bits))
        }
        RhaiHostQuery::LookAt {
            entity_bits,
            target,
            up_hint,
        } => {
            ctx.look_at(entity_bits, target, up_hint);
            RhaiHostQueryResult::Unit
        }
        RhaiHostQuery::PhysicsRaycast {
            origin,
            direction,
            max_distance,
            exclude_bits,
            exclude_sensors,
        } => {
            let hit = ctx
                .raycast_filtered(
                    origin,
                    direction,
                    max_distance,
                    exclude_bits,
                    exclude_sensors,
                )
                .map_or_else(RhaiRaycastHit::default, |r| RhaiRaycastHit {
                    hit: true,
                    entity: EntityHandle::new(r.entity.to_bits().get()),
                    point: RhaiVec3::from_array(r.point),
                    normal: RhaiVec3::from_array(r.normal),
                    distance: r.distance,
                });
            RhaiHostQueryResult::Raycast(hit)
        }
        RhaiHostQuery::OverlapSphere {
            center,
            radius,
            exclude_sensors,
        } => RhaiHostQueryResult::EntityList(ctx.overlap_sphere(center, radius, exclude_sensors)),
        RhaiHostQuery::FindPlayer => {
            RhaiHostQueryResult::EntityBits(ctx.find_player().unwrap_or(0))
        }
        RhaiHostQuery::FindByGuid(raw) => RhaiHostQueryResult::EntityBits(
            ctx.find_by_guid(EntityGuid::from_raw(raw)).unwrap_or(0),
        ),
        RhaiHostQuery::FindByTag(tag) => {
            let sym = ctx.intern(&tag);
            RhaiHostQueryResult::EntityList(ctx.find_by_tag(sym))
        }
        RhaiHostQuery::GetScriptProperty {
            entity_bits,
            prop_name,
        } => {
            let sym = ctx.intern(&prop_name);
            RhaiHostQueryResult::Property(ctx.get_script_property(entity_bits, sym))
        }
        RhaiHostQuery::ActionState { action, mode } => {
            let sym = ctx.intern(&action);
            let active = match mode {
                ActionQueryMode::Pressed => ctx.is_action_pressed(sym),
                ActionQueryMode::JustPressed => ctx.is_action_just_pressed(sym),
                ActionQueryMode::JustReleased => ctx.is_action_just_released(sym),
            };
            RhaiHostQueryResult::Bool(active)
        }
        RhaiHostQuery::GetAxis(axis) => {
            let sym = ctx.intern(&axis);
            RhaiHostQueryResult::Float(ctx.get_axis(sym))
        }
        RhaiHostQuery::KeyState { key, just_pressed } => {
            let active = if just_pressed {
                ctx.is_key_just_pressed(key)
            } else {
                ctx.is_key_pressed(key)
            };
            RhaiHostQueryResult::Bool(active)
        }
        RhaiHostQuery::MouseButtonPressed(btn) => {
            RhaiHostQueryResult::Bool(ctx.is_mouse_button_pressed(btn))
        }
        RhaiHostQuery::MouseDelta => RhaiHostQueryResult::Vec2(ctx.mouse_delta()),
        RhaiHostQuery::SpawnEmpty => RhaiHostQueryResult::EntityBits(ctx.spawn_empty()),
        RhaiHostQuery::SpawnPrefab {
            path,
            position,
            rotation_quat,
        } => {
            let sym = ctx.intern(&path);
            let spawned = match rotation_quat {
                Some(quat) => ctx.spawn_prefab_with_rotation(sym, position, quat),
                None => ctx.spawn_prefab(sym, position),
            };
            RhaiHostQueryResult::EntityBits(spawned)
        }
        RhaiHostQuery::BatchGetTransforms(entities) => {
            let mut batch = Vec::with_capacity(entities.len());
            for bits in entities {
                if !ctx.is_alive(bits) {
                    continue;
                }
                batch.push(BatchTransform {
                    entity: EntityHandle::new(bits),
                    position: RhaiVec3::from_array(ctx.get_position(bits).unwrap_or([0.0; 3])),
                    rotation_quat: ctx.get_rotation_quat(bits).unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    scale: RhaiVec3::from_array(ctx.get_scale(bits).unwrap_or([1.0, 1.0, 1.0])),
                });
            }
            RhaiHostQueryResult::BatchTransforms(batch)
        }
        RhaiHostQuery::CallScript {
            target_bits,
            script_path,
            fn_name,
            payload,
        } => {
            let script_sym = if script_path.is_empty() {
                SymbolId::INVALID
            } else {
                ctx.intern(&script_path)
            };
            let fn_sym = ctx.intern(&fn_name);
            let ok = ctx.call_script_fn(target_bits, script_sym, fn_sym, &payload);
            RhaiHostQueryResult::Bool(ok)
        }
        RhaiHostQuery::AnimGetBool { entity_bits, param } => {
            RhaiHostQueryResult::Bool(ctx.anim_get_bool(entity_bits, &param).unwrap_or(false))
        }
        RhaiHostQuery::AnimGetInt { entity_bits, param } => RhaiHostQueryResult::Int(i64::from(
            ctx.anim_get_int(entity_bits, &param).unwrap_or(0),
        )),
        RhaiHostQuery::AnimGetFloat { entity_bits, param } => {
            let val = if let Ok(guard) = sink.lock() {
                ctx.anim_get_float_shadowed(entity_bits, &param, Some(guard.animator_shadow()))
            } else {
                ctx.anim_get_float(entity_bits, &param)
            };
            RhaiHostQueryResult::Float(val.unwrap_or(0.0))
        }
        RhaiHostQuery::AnimGetCurve { entity_bits, curve } => {
            RhaiHostQueryResult::Float(ctx.anim_get_curve(entity_bits, &curve).unwrap_or(0.0))
        }
        RhaiHostQuery::AnimIsInState {
            entity_bits,
            layer_id,
            state_name,
        } => RhaiHostQueryResult::Bool(ctx.anim_is_in_state(entity_bits, layer_id, &state_name)),
        RhaiHostQuery::IsAudioChannelPlaying(channel_id) => {
            let playing = if let Ok(guard) = sink.lock() {
                ctx.audio_is_channel_playing(channel_id, Some(guard.audio_shadow()))
            } else {
                ctx.audio_is_channel_playing(channel_id, None)
            };
            RhaiHostQueryResult::Bool(playing)
        }
        RhaiHostQuery::Animator(aq) => {
            if let Ok(guard) = sink.lock() {
                resolve_animator_query(aq, ctx, Some(guard.animator_shadow()))
            } else {
                resolve_animator_query(aq, ctx, None)
            }
        }
        RhaiHostQuery::Physics2D(p2d) => {
            resolve_p2d_query(p2d, ctx, &mut Physics2DWriteShadow::default())
        }
        RhaiHostQuery::Sprite(sq) => {
            if let Ok(mut guard) = sink.lock() {
                resolve_sprite_query(sq, ctx, guard.sprite_shadow_mut())
            } else {
                resolve_sprite_query(sq, ctx, &mut SpriteWriteShadow::default())
            }
        }
        RhaiHostQuery::Line(lq) => {
            let cache = ctx
                .read
                .extensions
                .and_then(|ext| ext.get::<ae_scripting::LineReadCache>());
            let guard = sink.lock().ok();
            let shadow = guard.as_ref().map(|g| g.line_shadow());
            let snap = |e| ae_scripting::resolve_line_snapshot(e, cache, shadow);
            match lq {
                crate::api::line::RhaiLineQuery::Enabled(e) => {
                    RhaiHostQueryResult::OptBool(snap(e).map(|s| s.enabled))
                }
                crate::api::line::RhaiLineQuery::PointCount(e) => {
                    RhaiHostQueryResult::Int(snap(e).map_or(-1, |s| s.point_count as i64))
                }
                crate::api::line::RhaiLineQuery::WidthMultiplier(e) => {
                    RhaiHostQueryResult::OptFloat(snap(e).map(|s| s.width_multiplier))
                }
                crate::api::line::RhaiLineQuery::ClosedLoop(e) => {
                    RhaiHostQueryResult::OptBool(snap(e).map(|s| s.closed_loop))
                }
                crate::api::line::RhaiLineQuery::UvScroll(e) => {
                    RhaiHostQueryResult::OptVec2(snap(e).map(|s| s.uv_scroll))
                }
                crate::api::line::RhaiLineQuery::EmissiveIntensity(e) => {
                    RhaiHostQueryResult::OptFloat(snap(e).map(|s| s.emissive_intensity))
                }
                crate::api::line::RhaiLineQuery::SortingLayer(e) => {
                    RhaiHostQueryResult::OptInt(snap(e).map(|s| s.sorting_layer))
                }
                crate::api::line::RhaiLineQuery::OrderInLayer(e) => {
                    RhaiHostQueryResult::OptInt(snap(e).map(|s| s.order_in_layer))
                }
            }
        }
        RhaiHostQuery::Ui(uq) => {
            if let Ok(guard) = sink.lock() {
                resolve_ui_query(uq, ctx, Some(guard.ui_shadow()))
            } else {
                resolve_ui_query(uq, ctx, None)
            }
        }
        RhaiHostQuery::Scene(sq) => resolve_scene_query(sq, ctx),
        RhaiHostQuery::GetTimeScale => {
            let scale = ctx
                .extension::<ae_scripting::FeelReadCache>()
                .map_or(1.0, |c| c.time_scale);
            RhaiHostQueryResult::Float(scale)
        }
    }
}
