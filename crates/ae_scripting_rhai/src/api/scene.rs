// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for scene lifecycle transitions, async preload gating, persistence policies,
//! cross-scene `SessionStore`, and double-buffered travel parameters using lossless `i64` IDs.

use super::helpers::{push_deferred, query_host, runtime_err};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult};
use crate::types::{EntityHandle, RhaiVec3};
use ae_plugin_api::{PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
use ae_scripting::{
    SceneScriptCommand, SceneTargetRef, SessionValue, parse_scene_target_str, sanitize_session_key,
    sanitize_session_value,
};
use rhai::{Blob, Dynamic, Engine, EvalAltResult, NativeCallContext};

/// Synchronous scene/session query or `op_id`-allocating transition request routed through
/// `RhaiCallTag`'s scoped host responder.
#[derive(Debug, Clone)]
pub enum RhaiSceneQuery {
    /// Allocates a lossless `op_id` and queues [`SceneScriptCommand::Load`].
    Load {
        target: SceneTargetRef,
        mode: SceneLoadMode,
        async_preload: bool,
        allow_activation: bool,
        use_transition_scene: bool,
    },
    /// Allocates a lossless `op_id` and queues [`SceneScriptCommand::Reload`].
    Reload,
    /// Allocates a lossless `op_id` and queues [`SceneScriptCommand::Unload`].
    Unload(SceneHandle),
    /// Reads normalized progress `[0.0, 1.0]` for `op_id`.
    OpProgress(SceneOpId),
    /// Reads numeric ABI state code (`0..=7`, `-1` if unknown) for `op_id`.
    OpState(SceneOpId),
    /// Reads whether `op_id` is in `ReadyToActivate`.
    OpIsReady(SceneOpId),
    /// Reads active scene display alias.
    CurrentName,
    /// Reads active scene VFS path.
    CurrentPath,
    /// Reads active scene handle (`0` when invalid).
    CurrentHandle,
    /// Reads number of loaded scenes.
    LoadedCount,
    /// Checks whether a scene alias or VFS path is currently loaded.
    IsLoaded(String),
    /// Looks up a persistent `SessionStore` entry.
    SessionGet(String),
    /// Checks whether a key exists in `SessionStore`.
    SessionHas(String),
    /// Looks up a committed active travel parameter.
    TravelParamGet(String),
}

pub(super) fn register_scene(engine: &mut Engine) {
    register_scene_loads(engine);
    register_scene_ops_and_queries(engine);
    register_scene_persistence(engine);
    register_session_api(engine);
}

fn parse_target_i64(idx: i64) -> Option<SceneTargetRef> {
    u32::try_from(idx).ok().map(SceneTargetRef::ByBuildIndex)
}

fn push_scene_cmd(
    ctx: &NativeCallContext<'_>,
    cmd: SceneScriptCommand,
) -> Result<bool, Box<EvalAltResult>> {
    push_deferred(ctx, RhaiDeferredOp::Scene(cmd))?;
    Ok(true)
}

fn scene_query_i64(
    ctx: &NativeCallContext<'_>,
    q: RhaiSceneQuery,
) -> Result<i64, Box<EvalAltResult>> {
    match query_host(ctx, RhaiHostQuery::Scene(q))? {
        RhaiHostQueryResult::Int(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Int)",
        )),
    }
}

fn scene_query_bool(
    ctx: &NativeCallContext<'_>,
    q: RhaiSceneQuery,
) -> Result<bool, Box<EvalAltResult>> {
    match query_host(ctx, RhaiHostQuery::Scene(q))? {
        RhaiHostQueryResult::Bool(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Bool)",
        )),
    }
}

fn scene_query_text(
    ctx: &NativeCallContext<'_>,
    q: RhaiSceneQuery,
) -> Result<String, Box<EvalAltResult>> {
    match query_host(ctx, RhaiHostQuery::Scene(q))? {
        RhaiHostQueryResult::Text(s) => Ok(s),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Text)",
        )),
    }
}

fn scene_query_session_or_default(
    ctx: &NativeCallContext<'_>,
    q: RhaiSceneQuery,
    default: Dynamic,
) -> Result<Dynamic, Box<EvalAltResult>> {
    match query_host(ctx, RhaiHostQuery::Scene(q))? {
        RhaiHostQueryResult::OptSessionValue(Some(v)) => Ok(session_value_to_dynamic(v)),
        RhaiHostQueryResult::OptSessionValue(None) => Ok(default),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptSessionValue)",
        )),
    }
}

fn dynamic_to_session_value(val: Dynamic) -> Option<SessionValue> {
    let raw = if val.is::<bool>() {
        SessionValue::Bool(val.cast::<bool>())
    } else if val.is::<i64>() {
        SessionValue::Int(val.cast::<i64>())
    } else if val.is::<f64>() {
        SessionValue::Float(val.cast::<f64>())
    } else if val.is::<rhai::ImmutableString>() {
        SessionValue::String(val.cast::<rhai::ImmutableString>().into_owned())
    } else if val.is::<RhaiVec3>() {
        let v = val.cast::<RhaiVec3>();
        SessionValue::Vec3([v.x, v.y, v.z])
    } else if val.is::<Blob>() {
        SessionValue::Bytes(val.cast::<Blob>())
    } else {
        return None;
    };
    sanitize_session_value(raw)
}

fn session_value_to_dynamic(val: SessionValue) -> Dynamic {
    match val {
        SessionValue::Bool(b) => Dynamic::from(b),
        SessionValue::Int(i) => Dynamic::from(i),
        SessionValue::Float(f) => Dynamic::from(f),
        SessionValue::String(s) => Dynamic::from(s),
        SessionValue::Vec3(v) => Dynamic::from(RhaiVec3::new(v[0], v[1], v[2])),
        SessionValue::Bytes(b) => Dynamic::from(b),
    }
}

fn dispatch_load(
    ctx: &NativeCallContext<'_>,
    target: Option<SceneTargetRef>,
    mode: SceneLoadMode,
    async_preload: bool,
    allow_activation: bool,
    use_transition_scene: bool,
) -> Result<i64, Box<EvalAltResult>> {
    let Some(target) = target else {
        return Ok(0);
    };
    scene_query_i64(
        ctx,
        RhaiSceneQuery::Load {
            target,
            mode,
            async_preload,
            allow_activation,
            use_transition_scene,
        },
    )
}

fn register_scene_loads(engine: &mut Engine) {
    engine.register_fn("scene_load", |ctx: NativeCallContext, target: &str| {
        dispatch_load(
            &ctx,
            parse_scene_target_str(target),
            SceneLoadMode::Single,
            false,
            true,
            false,
        )
    });
    engine.register_fn("scene_load", |ctx: NativeCallContext, index: i64| {
        dispatch_load(
            &ctx,
            parse_target_i64(index),
            SceneLoadMode::Single,
            false,
            true,
            false,
        )
    });
    engine.register_fn(
        "scene_load_additive",
        |ctx: NativeCallContext, target: &str| {
            dispatch_load(
                &ctx,
                parse_scene_target_str(target),
                SceneLoadMode::Additive,
                false,
                true,
                false,
            )
        },
    );
    engine.register_fn(
        "scene_load_additive",
        |ctx: NativeCallContext, index: i64| {
            dispatch_load(
                &ctx,
                parse_target_i64(index),
                SceneLoadMode::Additive,
                false,
                true,
                false,
            )
        },
    );
    engine.register_fn(
        "scene_load_async",
        |ctx: NativeCallContext, target: &str, additive: bool, allow_activation: bool| {
            let mode = if additive {
                SceneLoadMode::Additive
            } else {
                SceneLoadMode::Single
            };
            dispatch_load(
                &ctx,
                parse_scene_target_str(target),
                mode,
                true,
                allow_activation,
                false,
            )
        },
    );
    engine.register_fn(
        "scene_load_async",
        |ctx: NativeCallContext, index: i64, additive: bool, allow_activation: bool| {
            let mode = if additive {
                SceneLoadMode::Additive
            } else {
                SceneLoadMode::Single
            };
            dispatch_load(
                &ctx,
                parse_target_i64(index),
                mode,
                true,
                allow_activation,
                false,
            )
        },
    );
    engine.register_fn(
        "scene_load_via_transition",
        |ctx: NativeCallContext, target: &str| {
            dispatch_load(
                &ctx,
                parse_scene_target_str(target),
                SceneLoadMode::Single,
                true,
                true,
                true,
            )
        },
    );
    engine.register_fn(
        "scene_load_via_transition",
        |ctx: NativeCallContext, index: i64| {
            dispatch_load(
                &ctx,
                parse_target_i64(index),
                SceneLoadMode::Single,
                true,
                true,
                true,
            )
        },
    );
    engine.register_fn("scene_reload", |ctx: NativeCallContext| {
        scene_query_i64(&ctx, RhaiSceneQuery::Reload)
    });
}

fn register_scene_ops_and_queries(engine: &mut Engine) {
    engine.register_fn("scene_unload", |ctx: NativeCallContext, handle: i64| {
        let Some(scene_handle) = SceneHandle::from_i64_lossless(handle).filter(|h| h.is_valid())
        else {
            return Ok(0);
        };
        scene_query_i64(&ctx, RhaiSceneQuery::Unload(scene_handle))
    });
    engine.register_fn("scene_set_active", |ctx: NativeCallContext, handle: i64| {
        let Some(cmd) =
            SceneHandle::from_i64_lossless(handle).and_then(SceneScriptCommand::set_active_scene)
        else {
            return Ok(false);
        };
        push_scene_cmd(&ctx, cmd)
    });
    engine.register_fn(
        "scene_allow_activation",
        |ctx: NativeCallContext, op_id: i64, allow: bool| {
            let Some(cmd) = SceneOpId::from_i64_lossless(op_id)
                .and_then(|id| SceneScriptCommand::set_allow_activation(id, allow))
            else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
    engine.register_fn("scene_cancel", |ctx: NativeCallContext, op_id: i64| {
        let Some(cmd) = SceneOpId::from_i64_lossless(op_id).and_then(SceneScriptCommand::cancel_op)
        else {
            return Ok(false);
        };
        push_scene_cmd(&ctx, cmd)
    });
    engine.register_fn(
        "scene_op_progress",
        |ctx: NativeCallContext, op_id: i64| -> Result<f64, Box<EvalAltResult>> {
            let Some(id) = SceneOpId::from_i64_lossless(op_id).filter(|id| id.is_valid()) else {
                return Ok(0.0);
            };
            match query_host(&ctx, RhaiHostQuery::Scene(RhaiSceneQuery::OpProgress(id)))? {
                RhaiHostQueryResult::Float64(v) => Ok(v),
                RhaiHostQueryResult::Float(v) => Ok(f64::from(v)),
                _ => Err(runtime_err(
                    "Unexpected host query response type (expected Float)",
                )),
            }
        },
    );
    engine.register_fn("scene_op_state", |ctx: NativeCallContext, op_id: i64| {
        let Some(id) = SceneOpId::from_i64_lossless(op_id).filter(|id| id.is_valid()) else {
            return Ok(-1);
        };
        scene_query_i64(&ctx, RhaiSceneQuery::OpState(id))
    });
    engine.register_fn("scene_op_is_ready", |ctx: NativeCallContext, op_id: i64| {
        let Some(id) = SceneOpId::from_i64_lossless(op_id).filter(|id| id.is_valid()) else {
            return Ok(false);
        };
        scene_query_bool(&ctx, RhaiSceneQuery::OpIsReady(id))
    });
    engine.register_fn("scene_current_name", |ctx: NativeCallContext| {
        scene_query_text(&ctx, RhaiSceneQuery::CurrentName)
    });
    engine.register_fn("scene_current_path", |ctx: NativeCallContext| {
        scene_query_text(&ctx, RhaiSceneQuery::CurrentPath)
    });
    engine.register_fn("scene_current_handle", |ctx: NativeCallContext| {
        scene_query_i64(&ctx, RhaiSceneQuery::CurrentHandle)
    });
    engine.register_fn("scene_loaded_count", |ctx: NativeCallContext| {
        scene_query_i64(&ctx, RhaiSceneQuery::LoadedCount)
    });
    engine.register_fn(
        "scene_is_loaded",
        |ctx: NativeCallContext, name_or_path: &str| {
            scene_query_bool(&ctx, RhaiSceneQuery::IsLoaded(name_or_path.to_owned()))
        },
    );
}

fn register_scene_persistence(engine: &mut Engine) {
    engine.register_fn(
        "scene_dont_destroy_on_load",
        |ctx: NativeCallContext, entity: EntityHandle| {
            let Some(cmd) = SceneScriptCommand::set_persist(
                entity.bits,
                true,
                PersistPolicy::UniqueBySourceGuid,
            ) else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
    engine.register_fn(
        "scene_set_persistent",
        |ctx: NativeCallContext, entity: EntityHandle, persist: bool, unique_by_guid: bool| {
            let policy = if unique_by_guid {
                PersistPolicy::UniqueBySourceGuid
            } else {
                PersistPolicy::AllowDuplicateRemap
            };
            let Some(cmd) = SceneScriptCommand::set_persist(entity.bits, persist, policy) else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
    engine.register_fn(
        "scene_move_entity",
        |ctx: NativeCallContext, entity: EntityHandle, handle: i64| {
            let Some(cmd) = SceneHandle::from_i64_lossless(handle)
                .and_then(|h| SceneScriptCommand::move_entity(entity.bits, h))
            else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
}

fn register_session_api(engine: &mut Engine) {
    engine.register_fn(
        "session_set",
        |ctx: NativeCallContext, key: &str, val: Dynamic| {
            let Some(clean_val) = dynamic_to_session_value(val) else {
                return Ok(false);
            };
            let Some(cmd) = SceneScriptCommand::session_set(key, clean_val) else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
    engine.register_fn(
        "session_get",
        |ctx: NativeCallContext, key: &str, default: Dynamic| {
            let Some(clean_key) = sanitize_session_key(key) else {
                return Ok(default);
            };
            scene_query_session_or_default(&ctx, RhaiSceneQuery::SessionGet(clean_key), default)
        },
    );
    engine.register_fn("session_has", |ctx: NativeCallContext, key: &str| {
        let Some(clean_key) = sanitize_session_key(key) else {
            return Ok(false);
        };
        scene_query_bool(&ctx, RhaiSceneQuery::SessionHas(clean_key))
    });
    engine.register_fn("session_remove", |ctx: NativeCallContext, key: &str| {
        let Some(cmd) = SceneScriptCommand::session_remove(key) else {
            return Ok(false);
        };
        push_scene_cmd(&ctx, cmd)
    });
    engine.register_fn("session_clear", |ctx: NativeCallContext| {
        push_scene_cmd(&ctx, SceneScriptCommand::SessionClear)
    });
    engine.register_fn(
        "scene_set_travel_param",
        |ctx: NativeCallContext, key: &str, val: Dynamic| {
            let Some(clean_val) = dynamic_to_session_value(val) else {
                return Ok(false);
            };
            let Some(cmd) = SceneScriptCommand::set_travel_param(key, clean_val) else {
                return Ok(false);
            };
            push_scene_cmd(&ctx, cmd)
        },
    );
    engine.register_fn(
        "scene_get_travel_param",
        |ctx: NativeCallContext, key: &str, default: Dynamic| {
            let Some(clean_key) = sanitize_session_key(key) else {
                return Ok(default);
            };
            scene_query_session_or_default(&ctx, RhaiSceneQuery::TravelParamGet(clean_key), default)
        },
    );
}
