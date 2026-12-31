// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous Rhai host query resolution over [`SceneReadCache`] and lossless `op_id` allocation
//! emitting [`SceneScriptCommand`] entries onto `ctx.ext_commands`.

use super::query_types::RhaiHostQueryResult;
use crate::api::scene::RhaiSceneQuery;
use ae_scripting::{SceneReadCache, SceneScriptCommand, ScriptHostContext};

pub(super) fn resolve_scene_query(
    q: RhaiSceneQuery,
    ctx: &mut ScriptHostContext<'_>,
) -> RhaiHostQueryResult {
    let cache = ctx.read.extensions.and_then(|e| e.get::<SceneReadCache>());
    match q {
        RhaiSceneQuery::Load {
            target,
            mode,
            async_preload,
            allow_activation,
            use_transition_scene,
        } => {
            let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
                return RhaiHostQueryResult::Int(0);
            };
            let Some(raw_i64) = op_id.to_i64_lossless() else {
                return RhaiHostQueryResult::Int(0);
            };
            ctx.push_extension_command(SceneScriptCommand::Load {
                op_id,
                target,
                mode,
                async_preload,
                allow_activation,
                use_transition_scene,
            });
            RhaiHostQueryResult::Int(raw_i64)
        }
        RhaiSceneQuery::Reload => {
            let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
                return RhaiHostQueryResult::Int(0);
            };
            let Some(raw_i64) = op_id.to_i64_lossless() else {
                return RhaiHostQueryResult::Int(0);
            };
            ctx.push_extension_command(SceneScriptCommand::Reload {
                op_id,
                async_preload: false,
                allow_activation: true,
            });
            RhaiHostQueryResult::Int(raw_i64)
        }
        RhaiSceneQuery::Unload(scene_handle) => {
            let Some(op_id) = cache.and_then(SceneReadCache::allocate_op_id) else {
                return RhaiHostQueryResult::Int(0);
            };
            let Some(raw_i64) = op_id.to_i64_lossless() else {
                return RhaiHostQueryResult::Int(0);
            };
            ctx.push_extension_command(SceneScriptCommand::Unload {
                op_id,
                scene_handle,
            });
            RhaiHostQueryResult::Int(raw_i64)
        }
        RhaiSceneQuery::OpProgress(op_id) => {
            let p = cache.map_or(0.0, |c| f64::from(c.op_progress(op_id)));
            RhaiHostQueryResult::Float64(p)
        }
        RhaiSceneQuery::OpState(op_id) => {
            let code = cache
                .and_then(|c| c.op_state(op_id))
                .map_or(-1, |s| i64::from(s.to_abi_code()));
            RhaiHostQueryResult::Int(code)
        }
        RhaiSceneQuery::OpIsReady(op_id) => {
            RhaiHostQueryResult::Bool(cache.is_some_and(|c| c.op_is_ready(op_id)))
        }
        RhaiSceneQuery::CurrentName => RhaiHostQueryResult::Text(
            cache.map_or_else(String::new, |c| c.active_name().to_owned()),
        ),
        RhaiSceneQuery::CurrentPath => RhaiHostQueryResult::Text(
            cache.map_or_else(String::new, |c| c.active_path().to_owned()),
        ),
        RhaiSceneQuery::CurrentHandle => RhaiHostQueryResult::Int(
            cache.map_or(0, |c| c.active_scene().to_i64_lossless().unwrap_or(0)),
        ),
        RhaiSceneQuery::LoadedCount => RhaiHostQueryResult::Int(
            cache.map_or(0, |c| i64::try_from(c.loaded_count()).unwrap_or(i64::MAX)),
        ),
        RhaiSceneQuery::IsLoaded(needle) => {
            RhaiHostQueryResult::Bool(cache.is_some_and(|c| c.is_scene_loaded(&needle)))
        }
        RhaiSceneQuery::SessionGet(key) => {
            RhaiHostQueryResult::OptSessionValue(cache.and_then(|c| c.session_value(&key).cloned()))
        }
        RhaiSceneQuery::SessionHas(key) => {
            RhaiHostQueryResult::Bool(cache.is_some_and(|c| c.has_session_key(&key)))
        }
        RhaiSceneQuery::TravelParamGet(key) => {
            RhaiHostQueryResult::OptSessionValue(cache.and_then(|c| c.travel_param(&key).cloned()))
        }
    }
}
