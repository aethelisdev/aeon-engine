// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared Rhai argument decoders, `NativeCallContext::tag()` extraction, and typed host query
//! response unwrappers preventing duplicate conversion boilerplate across API modules.

use crate::bridge::{RhaiCallTag, RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult};
use crate::types::{EntityHandle, RhaiRaycastHit2D, RhaiVec2, RhaiVec3};
use rhai::{Array, Dynamic, EvalAltResult, NativeCallContext, Position};

pub(super) fn runtime_err(msg: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(msg.into()),
        Position::NONE,
    ))
}

pub(super) fn with_tag_ctx<R>(
    ctx: &NativeCallContext<'_>,
    f: impl FnOnce(&RhaiCallTag) -> Result<R, Box<EvalAltResult>>,
) -> Result<R, Box<EvalAltResult>> {
    let dyn_tag = ctx
        .tag()
        .ok_or_else(|| runtime_err("Missing Aeon runtime call tag in Rhai evaluation context"))?;
    let locked = dyn_tag
        .read_lock::<RhaiCallTag>()
        .ok_or_else(|| runtime_err("Unexpected runtime call tag type in Rhai context"))?;
    f(&locked)
}

pub(super) fn push_deferred(
    ctx: &NativeCallContext<'_>,
    op: RhaiDeferredOp,
) -> Result<(), Box<EvalAltResult>> {
    with_tag_ctx(ctx, |tag| {
        tag.push_op(op);
        Ok(())
    })
}

pub(super) fn query_host(
    ctx: &NativeCallContext<'_>,
    req: RhaiHostQuery,
) -> Result<RhaiHostQueryResult, Box<EvalAltResult>> {
    with_tag_ctx(ctx, |tag| tag.execute_query(req).map_err(runtime_err))
}

pub(super) fn dyn_num_raw(value: Dynamic) -> Result<f32, Box<EvalAltResult>> {
    if let Ok(f) = value.as_float() {
        Ok(f as f32)
    } else if let Ok(i) = value.as_int() {
        Ok(i as f32)
    } else {
        Err(runtime_err(format!(
            "Expected numeric value, found {}",
            value.type_name()
        )))
    }
}

pub(super) fn dyn_to_finite_opt(value: Dynamic) -> Result<Option<f32>, Box<EvalAltResult>> {
    let raw = dyn_num_raw(value)?;
    Ok(raw.is_finite().then_some(raw))
}

pub(super) fn dyn_array_to_rgba(values: Array) -> Result<Option<[f32; 4]>, Box<EvalAltResult>> {
    let [r, g, b, a]: [Dynamic; 4] = match values.try_into() {
        Ok(arr) => arr,
        Err(_) => return Ok(None),
    };
    Ok(Some([
        dyn_num_raw(r)?,
        dyn_num_raw(g)?,
        dyn_num_raw(b)?,
        dyn_num_raw(a)?,
    ]))
}

pub(super) fn dyn_to_f32(value: Dynamic) -> Result<f32, Box<EvalAltResult>> {
    let val = if let Ok(f) = value.as_float() {
        f as f32
    } else if let Ok(i) = value.as_int() {
        i as f32
    } else {
        return Err(runtime_err(format!(
            "Expected numeric value, found {}",
            value.type_name()
        )));
    };
    if !val.is_finite() {
        return Err(runtime_err(
            "Non-finite floating-point value rejected by host",
        ));
    }
    Ok(val)
}

pub(super) fn dyn_to_vec2(x: Dynamic, y: Dynamic) -> Result<[f32; 2], Box<EvalAltResult>> {
    Ok([dyn_to_f32(x)?, dyn_to_f32(y)?])
}

pub(super) fn dyn_to_vec3(
    x: Dynamic,
    y: Dynamic,
    z: Dynamic,
) -> Result<[f32; 3], Box<EvalAltResult>> {
    Ok([dyn_to_f32(x)?, dyn_to_f32(y)?, dyn_to_f32(z)?])
}

pub(super) fn dyn_to_vec4(
    a: Dynamic,
    b: Dynamic,
    c: Dynamic,
    d: Dynamic,
) -> Result<[f32; 4], Box<EvalAltResult>> {
    Ok([
        dyn_to_f32(a)?,
        dyn_to_f32(b)?,
        dyn_to_f32(c)?,
        dyn_to_f32(d)?,
    ])
}

pub(super) fn expect_bool(res: RhaiHostQueryResult) -> Result<bool, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Bool(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Bool)",
        )),
    }
}

pub(super) fn expect_i64(res: RhaiHostQueryResult) -> Result<i64, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Int(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Int)",
        )),
    }
}

pub(super) fn expect_opt_bool(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptBool(Some(v)) => Ok(Dynamic::from(v)),
        RhaiHostQueryResult::OptBool(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptBool)",
        )),
    }
}

pub(super) fn expect_f32(res: RhaiHostQueryResult) -> Result<f32, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Float(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Float)",
        )),
    }
}

pub(super) fn expect_f64(res: RhaiHostQueryResult) -> Result<f64, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Float64(v) => Ok(v),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Float64)",
        )),
    }
}

pub(super) fn expect_string(res: RhaiHostQueryResult) -> Result<String, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Text(s) => Ok(s),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Text)",
        )),
    }
}

pub(super) fn expect_opt_f64(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptFloat(Some(v)) => Ok(Dynamic::from(f64::from(v))),
        RhaiHostQueryResult::OptFloat(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptFloat)",
        )),
    }
}

pub(super) fn expect_opt_vec3(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptVec3(Some(v)) => Ok(Dynamic::from(RhaiVec3::from_array(v))),
        RhaiHostQueryResult::OptVec3(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptVec3)",
        )),
    }
}

pub(super) fn expect_opt_vec4_array(
    res: RhaiHostQueryResult,
) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptVec4(Some([x, y, z, w])) => Ok(Dynamic::from(vec![
            Dynamic::from(f64::from(x)),
            Dynamic::from(f64::from(y)),
            Dynamic::from(f64::from(z)),
            Dynamic::from(f64::from(w)),
        ])),
        RhaiHostQueryResult::OptVec4(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptVec4)",
        )),
    }
}

pub(super) fn expect_entity(res: RhaiHostQueryResult) -> Result<EntityHandle, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::EntityBits(bits) => Ok(EntityHandle::new(bits)),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected EntityBits)",
        )),
    }
}

pub(super) fn expect_opt_vec2(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptVec2(Some(v)) => Ok(Dynamic::from(RhaiVec2::from_array(v))),
        RhaiHostQueryResult::OptVec2(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptVec2)",
        )),
    }
}

pub(super) fn expect_raycast_2d(
    res: RhaiHostQueryResult,
) -> Result<RhaiRaycastHit2D, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::Raycast2D(hit) => Ok(hit),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected Raycast2D)",
        )),
    }
}

pub(super) fn expect_entity_array(res: RhaiHostQueryResult) -> Result<Array, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::EntityList(list) => Ok(list
            .into_iter()
            .map(|bits| Dynamic::from(EntityHandle::new(bits)))
            .collect()),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected EntityList)",
        )),
    }
}

pub(super) fn reset_overlap_telemetry(
    ctx: &NativeCallContext<'_>,
) -> Result<(), Box<EvalAltResult>> {
    with_tag_ctx(ctx, |tag| {
        tag.reset_overlap_telemetry();
        Ok(())
    })
}

pub(super) fn expect_overlap_array(
    ctx: &NativeCallContext<'_>,
    res: RhaiHostQueryResult,
) -> Result<Array, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OverlapResult {
            hits,
            total_count,
            truncated,
        } => {
            with_tag_ctx(ctx, |tag| {
                tag.set_overlap_telemetry(total_count, truncated);
                Ok(())
            })?;
            Ok(hits
                .into_iter()
                .map(|bits| Dynamic::from(EntityHandle::new(bits)))
                .collect())
        }
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OverlapResult)",
        )),
    }
}
